//! IGES 5.3: lines of 80 columns, a directory of entities and their
//! parameters. Trimmed and bounded surfaces, solids, and surfaces that stand
//! alone.

use std::collections::{HashMap, HashSet};
use std::f64::consts::{PI, TAU};
use std::rc::Rc;

use super::Drawing;
use super::geom::{Curve, Frame, Place, Surface, V3, cross, dot, mul, sub};
use super::mesh::{Body, Edge, Face, Loop};
use super::nurbs::{Nurbs1, Nurbs2, weighted};
use crate::error::{Error, Result};
use crate::format::Format;
use crate::limits::Job;
use crate::model::{Color, Model, Unit, Up};

/// How far one entity leads to another.
const CHAIN: usize = 16;

/// Whether the first line has its section's letter in column 73.
fn looks_right(bytes: &[u8]) -> bool {
    lines(bytes).next().is_some_and(|line| matches!(line.get(72), Some(b'S' | b'C' | b'B')))
}

fn lines(bytes: &[u8]) -> impl Iterator<Item = &[u8]> {
    bytes.split(|byte| matches!(byte, b'\n' | b'\r')).filter(|line| !line.is_empty())
}

pub(super) fn read(bytes: &[u8], job: &Job) -> Result<Model> {
    if !looks_right(bytes) {
        return Err(Error::damaged("This isn't an IGES file, whatever its name says."));
    }
    if matches!(lines(bytes).next().and_then(|line| line.get(72)), Some(b'C' | b'B')) {
        return Err(Error::unsupported(
            "This IGES file is a compressed or a binary one, which can't be read here.",
        ));
    }
    let file = File::new(bytes, job)?;
    let (unit, scale) = file.unit();
    let mut drawing = Drawing::new(Model::new(Format::Iges, Some(unit), Up::Z), job);
    let roots = file.roots();
    let mut iges = Iges { file: &file, job, body: Body::default(), missing: 0 };
    let scaled =
        Place { columns: Place::NONE.columns.map(|column| mul(column, scale)), o: [0.0; 3] };
    // Solids apart; what stands alone together, as one body.
    let mut count = 0;
    for id in &roots {
        iges.solids(*id, &scaled, None, &mut drawing, &mut count, 0)?;
    }
    for id in &roots {
        iges.loose(*id, 0)?;
    }
    let loose = std::mem::take(&mut iges.body);
    drawing.missing += iges.missing;
    if let Some(mesh) = drawing.body(&loose)? {
        drawing.place(mesh, "", "", &scaled, None);
    }
    drawing.finish()
}

/// An entity's own line of the directory.
#[derive(Debug, Clone, Copy, Default)]
struct Entry {
    kind: u32,
    form: i32,
    /// Its parameters' first line and how many.
    line: usize,
    lines: usize,
    /// A transformation matrix, by its entry's number.
    matrix: u32,
    color: i32,
    /// Whether another entity owns it.
    is_dependent: bool,
}

struct File<'a> {
    entries: HashMap<u32, Entry>,
    /// In the file's order.
    order: Vec<u32>,
    parameters: Vec<&'a [u8]>,
    delimiter: u8,
    end: u8,
    global: Vec<Vec<u8>>,
}

impl<'a> File<'a> {
    fn new(bytes: &'a [u8], job: &Job) -> Result<Self> {
        let mut global = Vec::new();
        let mut directory: Vec<&[u8]> = Vec::new();
        let mut parameters: Vec<&[u8]> = Vec::new();
        for (number, line) in lines(bytes).enumerate() {
            job.every(number)?;
            match line.get(72) {
                Some(b'G') => global.extend(&line[..72]),
                Some(b'D') => directory.push(line),
                Some(b'P') => parameters.push(&line[..64]),
                _ => {}
            }
        }
        let mut file = File {
            entries: HashMap::with_capacity(directory.len() / 2),
            order: Vec::with_capacity(directory.len() / 2),
            parameters,
            delimiter: b',',
            end: b';',
            global: Vec::new(),
        };
        // The first two say what parts the rest: "1H,,1H;,".
        if let Some(&delimiter) = global.get(2).filter(|_| global.starts_with(b"1H")) {
            file.delimiter = delimiter;
            if let Some(&end) = global.get(6).filter(|_| global.get(4..6) == Some(b"1H")) {
                file.end = end;
            }
        }
        file.global = file.fields(&global);
        for (number, pair) in directory.as_chunks::<2>().0.iter().enumerate() {
            job.every(number)?;
            let field = |line: usize, at: usize| {
                let text = pair[line].get(at * 8..at * 8 + 8)?;
                crate::text::integer(text.trim_ascii())
            };
            let id = number as u32 * 2 + 1;
            let status = pair[0].get(64..72).unwrap_or(b"");
            file.order.push(id);
            file.entries.insert(
                id,
                Entry {
                    kind: field(0, 0).and_then(|kind| u32::try_from(kind).ok()).unwrap_or(0),
                    form: field(1, 4).unwrap_or(0) as i32,
                    line: field(0, 1).and_then(|line| usize::try_from(line).ok()).unwrap_or(0),
                    lines: field(1, 3).and_then(|lines| usize::try_from(lines).ok()).unwrap_or(1),
                    matrix: field(0, 6).and_then(|id| u32::try_from(id).ok()).unwrap_or(0),
                    color: field(1, 2).unwrap_or(0) as i32,
                    is_dependent: matches!(status.get(3), Some(b'1' | b'3')),
                },
            );
        }
        if file.entries.is_empty() {
            return Err(Error::damaged("This IGES file is damaged: it has no entities."));
        }
        Ok(file)
    }

    /// Text parted by the file's delimiter, to its end. `5Hab,cd` is a word
    /// of five letters, whatever is in it.
    fn fields(&self, text: &[u8]) -> Vec<Vec<u8>> {
        let mut out = Vec::new();
        let mut at = 0;
        loop {
            while text.get(at).is_some_and(u8::is_ascii_whitespace) {
                at += 1;
            }
            let start = at;
            while text.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            let length = std::str::from_utf8(&text[start..at]).ok().and_then(|n| n.parse().ok());
            let mut field = Vec::new();
            if let (Some(b'H'), Some(length)) = (text.get(at), length)
                && let Some(word) = text.get(at + 1..).and_then(|rest| rest.get(..length))
            {
                field.extend_from_slice(word);
                at += 1 + length;
            } else {
                at = start;
            }
            let rest = &text[at..];
            let end = rest
                .iter()
                .position(|byte| *byte == self.delimiter || *byte == self.end)
                .unwrap_or(rest.len());
            if field.is_empty() {
                field.extend(rest[..end].iter().filter(|byte| !byte.is_ascii_whitespace()));
            }
            out.push(field);
            if rest.get(end) != Some(&self.delimiter) {
                return out;
            }
            at += end + 1;
        }
    }

    /// An entity's parameters, after its kind.
    fn parameters(&self, id: u32) -> Option<(Entry, Parameters)> {
        let entry = *self.entries.get(&id)?;
        let first = entry.line.checked_sub(1)?;
        let last = first.checked_add(entry.lines.max(1))?.min(self.parameters.len());
        let text = self.parameters.get(first..last)?.concat();
        let mut fields = self.fields(&text);
        if fields.is_empty() || crate::text::integer(&fields[0]) != Some(i64::from(entry.kind)) {
            return None;
        }
        fields.remove(0);
        Some((entry, Parameters(fields)))
    }

    /// What the file's numbers are in, and how many of that one of them is.
    fn unit(&self) -> (Unit, f64) {
        let flag = self.global.get(13).and_then(|field| crate::text::integer(field));
        let name = self.global.get(14).map(|name| name.to_ascii_uppercase()).unwrap_or_default();
        let unit = match (flag, &*name) {
            (Some(1), _) | (Some(3), b"IN" | b"INCH") => Unit::Inch,
            (Some(4), _) | (Some(3), b"FT") => Unit::Foot,
            (Some(6), _) | (Some(3), b"M") => Unit::Meter,
            (Some(7), _) | (Some(3), b"KM") => Unit::Kilometer,
            (Some(9), _) | (Some(3), b"UM") => Unit::Micron,
            (Some(10), _) | (Some(3), b"CM") => Unit::Centimeter,
            // A mile, a thousandth of an inch, a millionth: said in inches.
            (Some(5), _) => return (Unit::Meter, 1609.344),
            (Some(8), _) => return (Unit::Inch, 1e-3),
            (Some(11), _) => return (Unit::Inch, 1e-6),
            _ => Unit::Millimeter,
        };
        (unit, 1.0)
    }

    /// Entities no other one is made of.
    fn roots(&self) -> Vec<u32> {
        let mut used = HashSet::new();
        for id in &self.order {
            let Some((entry, said)) = self.parameters(*id) else { continue };
            match entry.kind {
                144 => used.extend(said.id(0)),
                141..=143 => used.extend(said.id(1)),
                140 => used.extend(said.id(4)),
                510 | 186 => used.extend(said.id(0)),
                514 | 308 => {
                    let (from, step) = if entry.kind == 514 { (1, 2) } else { (3, 1) };
                    used.extend((from..said.0.len()).step_by(step).filter_map(|at| said.id(at)));
                }
                _ => {}
            }
        }
        self.order.iter().filter(|id| !used.contains(id)).copied().collect()
    }
}

struct Parameters(Vec<Vec<u8>>);

impl Parameters {
    /// One left out is 0, as the standard has it.
    fn number(&self, at: usize) -> Option<f64> {
        let field = self.0.get(at)?;
        if field.is_empty() { Some(0.0) } else { crate::text::number(field) }
    }

    fn count(&self, at: usize) -> Option<usize> {
        usize::try_from(crate::text::integer(self.0.get(at)?)?).ok()
    }

    /// Another entity. A negative one's direction is turned: its own number.
    fn id(&self, at: usize) -> Option<u32> {
        let id = crate::text::integer(self.0.get(at)?)?.unsigned_abs();
        u32::try_from(id).ok().filter(|id| *id > 0)
    }

    fn point(&self, at: usize) -> Option<V3> {
        Some([self.number(at)?, self.number(at + 1)?, self.number(at + 2)?])
    }

    fn numbers(&self, at: usize, count: usize) -> Option<Vec<f64>> {
        if at.checked_add(count)? > self.0.len() {
            return None;
        }
        (at..at + count).map(|at| self.number(at)).collect()
    }
}

struct Iges<'a> {
    file: &'a File<'a>,
    job: &'a Job<'a>,
    body: Body,
    missing: usize,
}

impl Iges<'_> {
    fn matrix(&self, id: u32, depth: usize) -> Option<Place> {
        if id == 0 {
            return Some(Place::NONE);
        }
        let (entry, said) = self.file.parameters(id).filter(|_| depth < CHAIN)?;
        if entry.kind != 124 {
            return None;
        }
        let n: Vec<f64> = said.numbers(0, 12)?;
        let own = Place {
            columns: [[n[0], n[4], n[8]], [n[1], n[5], n[9]], [n[2], n[6], n[10]]],
            o: [n[3], n[7], n[11]],
        };
        Some(self.matrix(entry.matrix, depth + 1)?.after(&own))
    }

    fn color(&self, entry: &Entry) -> Option<Color> {
        let rgb = match entry.color {
            2 => [1.0, 0.0, 0.0],
            3 => [0.0, 1.0, 0.0],
            4 => [0.0, 0.0, 1.0],
            5 => [1.0, 1.0, 0.0],
            6 => [1.0, 0.0, 1.0],
            7 => [0.0, 1.0, 1.0],
            8 => [1.0; 3],
            1 => [0.0; 3],
            custom if custom < 0 => {
                let (entry, said) = self.file.parameters(custom.unsigned_abs())?;
                let own = said.point(0).filter(|_| entry.kind == 314)?;
                own.map(|part| part / 100.0)
            }
            _ => return None,
        };
        Some(Color::srgb([rgb[0], rgb[1], rgb[2], 1.0]))
    }

    /// Bodies: 186, and what a group of a drawing's parts (308) places.
    fn solids(
        &mut self,
        id: u32,
        place: &Place,
        color: Option<Color>,
        drawing: &mut Drawing,
        count: &mut usize,
        depth: usize,
    ) -> Result<()> {
        *count += 1;
        self.job.every(*count)?;
        self.job.limits.check_instances(*count / 100)?;
        let Some((entry, said)) = self.file.parameters(id).filter(|_| depth < CHAIN) else {
            return Ok(());
        };
        let own = color.or_else(|| self.color(&entry));
        match entry.kind {
            186 => {
                let Some(stands) = self.matrix(entry.matrix, 0) else { return Ok(()) };
                let mut shells = vec![(said.id(0), said.number(1) != Some(0.0))];
                let voids = said.count(2).unwrap_or(0).min(said.0.len());
                shells.extend(
                    (0..voids)
                        .map(|at| (said.id(3 + at * 2), said.number(4 + at * 2) != Some(0.0))),
                );
                let outside = std::mem::take(&mut self.body);
                for (shell, same) in shells {
                    match shell {
                        Some(shell) => self.shell(shell, same)?,
                        None => self.missing += 1,
                    }
                }
                let body = std::mem::replace(&mut self.body, outside);
                if let Some(mesh) = drawing.body(&body)? {
                    drawing.place(mesh, "", "", &place.after(&stands), own);
                }
            }
            408 => {
                let (Some(of), Some(o)) = (said.id(0), said.point(1)) else { return Ok(()) };
                let scale = said.number(4).filter(|scale| *scale > 0.0).unwrap_or(1.0);
                let moved = Place { columns: Place::NONE.columns.map(|c| mul(c, scale)), o };
                let Some(stands) = self.matrix(entry.matrix, 0) else { return Ok(()) };
                let place = place.after(&stands.after(&moved));
                let Some((_, group)) = self.file.parameters(of).filter(|(own, _)| own.kind == 308)
                else {
                    return Ok(());
                };
                let members = 3..3 + group.count(2).unwrap_or(0).min(group.0.len());
                let outside = std::mem::take(&mut self.body);
                for member in members.filter_map(|at| group.id(at)) {
                    self.solids(member, &place, own, drawing, count, depth + 1)?;
                    self.loose(member, depth + 1)?;
                }
                let body = std::mem::replace(&mut self.body, outside);
                if let Some(mesh) = drawing.body(&body)? {
                    let name =
                        group.0.get(1).map(|name| String::from_utf8_lossy(name).into_owned());
                    drawing.place(mesh, &name.unwrap_or_default(), "", &place, own);
                }
            }
            _ => {}
        }
        Ok(())
    }

    /// Surfaces that are no solid's.
    fn loose(&mut self, id: u32, depth: usize) -> Result<()> {
        self.job.check()?;
        let Some(entry) = self.file.entries.get(&id).copied().filter(|_| depth < CHAIN) else {
            return Ok(());
        };
        match entry.kind {
            // One another entity owns that isn't drawn is no root of its own.
            114 | 118 | 120 | 122 | 128 | 140 | 190 | 192 | 194 | 196 | 198
                if entry.is_dependent => {}
            114 | 118 | 120 | 122 | 128 | 140 | 143 | 144 | 196 | 198 => {
                if self.trimmed(id).is_none() {
                    self.missing += 1;
                }
            }
            // A plane with its outline.
            108 if entry.form == 1 => {
                if self.trimmed(id).is_none() {
                    self.missing += 1;
                }
            }
            514 => self.shell(id, true)?,
            _ => {}
        }
        Ok(())
    }

    fn trimmed(&mut self, id: u32) -> Option<()> {
        let (entry, said) = self.file.parameters(id)?;
        let color = self.color(&entry);
        let place = self.matrix(entry.matrix, 0)?;
        let (surface, window, loops) = match entry.kind {
            144 => {
                let base = said.id(0)?;
                let (surface, window) = self.surface(base, 0)?;
                let mut loops = Vec::new();
                // A plane has no edge of its own, but it may name one.
                let outer = said.id(3).filter(|_| said.number(1) != Some(0.0)).or_else(|| {
                    let (own, plane) = self.file.parameters(base)?;
                    plane.id(4).filter(|_| own.kind == 108)
                });
                let has_outer = outer.is_some();
                let holes = said.count(2)?.min(said.0.len());
                for id in outer.into_iter().chain((0..holes).filter_map(|at| said.id(4 + at))) {
                    loops.push(self.on_surface(id, &surface)?);
                }
                // Without one, all of the surface but its holes.
                let ends = surface.domain();
                let is_finite = ends.iter().flatten().all(|end| end.is_finite());
                let window = window.or(is_finite.then_some(ends)).filter(|_| !has_outer);
                (surface, window, loops)
            }
            143 => {
                let (surface, _) = self.surface(said.id(1)?, 0)?;
                let mut loops = Vec::new();
                for at in 0..said.count(2)?.min(said.0.len()) {
                    loops.push(self.boundary(said.id(3 + at)?, &surface)?);
                }
                (surface, None, loops)
            }
            108 => {
                let (surface, _) = self.surface(id, 0)?;
                let edge = self.whole(self.curve(said.id(4)?, 0)?)?;
                let loops = vec![self.edges(vec![edge])];
                self.body.faces.push(Face { surface, same: true, loops, window: None, color });
                return Some(());
            }
            _ => {
                let (surface, window) = self.surface(id, 0)?;
                // Its matrix is in `surface` already.
                self.body.faces.push(Face {
                    surface,
                    same: true,
                    loops: Vec::new(),
                    window,
                    color,
                });
                return Some(());
            }
        };
        let surface = moved(surface, &place);
        if place != Place::NONE {
            for edge in loops.iter().flat_map(|edges| match edges {
                Loop::Edges(edges) => &edges[..],
                Loop::Points(_) => &[],
            }) {
                let edge = &mut self.body.edges[edge.0];
                edge.curve = edge.curve.clone().placed(&place);
            }
        }
        self.body.faces.push(Face { surface, same: true, loops, window, color });
        Some(())
    }

    fn edges(&mut self, edges: Vec<Edge>) -> Loop {
        let first = self.body.edges.len();
        let count = edges.len();
        self.body.edges.extend(edges);
        Loop::Edges((first..first + count).map(|at| (at, true)).collect())
    }

    /// A curve that ends, from its start to its end.
    fn whole(&self, curve: Curve) -> Option<Edge> {
        let range = curve.domain();
        (range[1] - range[0]).is_finite().then_some(Edge { curve, range, ends: None })
    }

    /// 142: a curve on a surface, said in space, in its parameters or both.
    fn on_surface(&mut self, id: u32, surface: &Surface) -> Option<Loop> {
        let (entry, said) = self.file.parameters(id)?;
        if entry.kind != 142 {
            let edge = self.whole(self.curve(id, 0)?)?;
            return Some(self.edges(vec![edge]));
        }
        let (flat, space) = (said.id(2), said.id(3));
        let prefers_flat = said.count(4) == Some(1);
        let in_space = || self.whole(self.curve(space?, 0)?);
        let in_parameters = || self.whole(self.drawn_on(flat?, surface)?);
        let edge = if prefers_flat {
            in_parameters().or_else(in_space)
        } else {
            in_space().or_else(in_parameters)
        }?;
        Some(self.edges(vec![edge]))
    }

    /// A curve of parameters, on their surface.
    fn drawn_on(&self, id: u32, surface: &Surface) -> Option<Curve> {
        Some(Curve::Drawn { of: Rc::new(self.curve(id, 0)?), on: Rc::new(surface.clone()) })
    }

    /// 141: a loop of curves in space, each with its own in parameters.
    fn boundary(&mut self, id: u32, surface: &Surface) -> Option<Loop> {
        let (entry, said) = self.file.parameters(id)?;
        if entry.kind != 141 {
            return self.on_surface(id, surface);
        }
        let mut at = 4;
        let mut edges = Vec::new();
        for _ in 0..said.count(3)?.min(said.0.len()) {
            let mut edge = self.whole(self.curve(said.id(at)?, 0)?)?;
            if said.count(at + 1) == Some(2) {
                edge.range.reverse();
            }
            edges.push(edge);
            at += 3 + said.count(at + 2)?.min(said.0.len());
        }
        Some(self.edges(edges))
    }

    /// 514: faces, each facing out or in.
    fn shell(&mut self, id: u32, same: bool) -> Result<()> {
        let Some((entry, said)) = self.file.parameters(id) else {
            self.missing += 1;
            return Ok(());
        };
        let mut known = HashMap::new();
        for at in 0..said.count(0).unwrap_or(0).min(said.0.len()) {
            self.job.check()?;
            let out = said.number(2 + at * 2) != Some(0.0);
            let face = said.id(1 + at * 2);
            if face.and_then(|face| self.face(face, same == out, &entry, &mut known)).is_none() {
                self.missing += 1;
            }
        }
        Ok(())
    }

    /// 510: a surface and its loops (508), of edges (504) between corners
    /// (502) or of corners alone.
    fn face(
        &mut self,
        id: u32,
        same: bool,
        shell: &Entry,
        known: &mut HashMap<(u32, usize), usize>,
    ) -> Option<()> {
        let (entry, said) = self.file.parameters(id)?;
        let (surface, _) = self.surface(said.id(0)?, 0)?;
        let mut loops = Vec::new();
        for at in 0..said.count(1)?.min(said.0.len()) {
            let (_, edges) = self.file.parameters(said.id(3 + at)?)?;
            let mut out = Vec::new();
            let mut at = 1;
            for _ in 0..edges.count(0)?.min(edges.0.len()) {
                let (list, number) = (edges.id(at + 1)?, edges.count(at + 2)?.checked_sub(1)?);
                let along = edges.number(at + 3)? != 0.0;
                if edges.count(at)? == 0 {
                    out.push((self.edge(list, number, known)?, along));
                }
                at += 5 + 2 * edges.count(at + 4)?.min(edges.0.len());
            }
            if !out.is_empty() {
                loops.push(Loop::Edges(out));
            }
        }
        let color = self.color(&entry).or_else(|| self.color(shell));
        self.body.faces.push(Face { surface, same, loops, window: None, color });
        Some(())
    }

    fn edge(
        &mut self,
        list: u32,
        number: usize,
        known: &mut HashMap<(u32, usize), usize>,
    ) -> Option<usize> {
        if let Some(edge) = known.get(&(list, number)) {
            return Some(*edge);
        }
        let (_, said) = self.file.parameters(list)?;
        let at = number.checked_mul(5)?.checked_add(1)?;
        let curve = self.curve(said.id(at)?, 0)?;
        let corner = |at: usize| {
            let (_, corners) = self.file.parameters(said.id(at)?)?;
            corners.point(said.count(at + 1)?.checked_sub(1)?.checked_mul(3)? + 1)
        };
        let edge = Edge::between(curve, corner(at + 1)?, corner(at + 3)?, true);
        self.body.edges.push(edge);
        known.insert((list, number), self.body.edges.len() - 1);
        Some(self.body.edges.len() - 1)
    }

    fn curve(&self, id: u32, depth: usize) -> Option<Curve> {
        let (entry, said) = self.file.parameters(id).filter(|_| depth < CHAIN)?;
        let curve = match entry.kind {
            110 => Curve::Polyline(vec![said.point(0)?, said.point(3)?]),
            100 => {
                let n = said.numbers(0, 7)?;
                let (center, start, end) =
                    ([n[1], n[2], n[0]], (n[3] - n[1], n[4] - n[2]), (n[5] - n[1], n[6] - n[2]));
                let r = start.0.hypot(start.1);
                if r == 0.0 {
                    return None;
                }
                let a = start.1.atan2(start.0);
                let far = (end.1.atan2(end.0) - a).rem_euclid(TAU);
                let far = if far < 1e-9 { TAU } else { far };
                let f = Frame { o: center, ..Frame::WORLD };
                Curve::Piece { of: Rc::new(Curve::Circle { f, r }), a, b: a + far }
            }
            104 => conic(&said)?,
            102 => {
                let pieces: Option<Vec<Curve>> = (0..said.count(0)?.min(said.0.len()))
                    .map(|at| {
                        let own = self.curve(said.id(1 + at)?, depth + 1)?;
                        let [a, b] = own.domain();
                        let ends = (b - a).is_finite();
                        ends.then(|| Curve::Piece { of: Rc::new(own), a, b })
                    })
                    .collect();
                Curve::Chain(pieces.filter(|pieces| !pieces.is_empty())?)
            }
            106 => {
                let (kind, count) = (said.count(0)?, said.count(1)?.min(said.0.len()));
                let points: Option<Vec<V3>> = match kind {
                    1 => {
                        let z = said.number(2)?;
                        let point =
                            |at| Some([said.number(3 + at * 2)?, said.number(4 + at * 2)?, z]);
                        (0..count).map(point).collect()
                    }
                    2 | 3 => {
                        let step = kind * 3 - 3;
                        (0..count).map(|at| said.point(2 + at * step)).collect()
                    }
                    _ => None,
                };
                Curve::Polyline(points.filter(|points| points.len() > 1)?)
            }
            112 => powers_curve(&said)?,
            126 => {
                let (last, degree) = (said.count(0)?, said.count(1)?);
                let points = last.checked_add(1).filter(|points| *points <= said.0.len())?;
                let knots = points.checked_add(degree)?.checked_add(1)?;
                let weights = said.numbers(6 + knots, points)?;
                let first = 6 + knots + points;
                let places: Option<Vec<_>> = weights
                    .iter()
                    .enumerate()
                    .map(|(at, weight)| Some(weighted(said.point(first + at * 3)?, *weight)))
                    .collect();
                let spline = Nurbs1::new(degree, said.numbers(6, knots)?, places?)?;
                let [low, high] = spline.domain();
                let range = said.numbers(first + points * 3, 2);
                let (a, b) = range.map_or((low, high), |range| (range[0], range[1]));
                let whole = b <= a || (a - low).abs() + (b - high).abs() < 1e-9 * (high - low);
                let spline = Curve::Nurbs(spline);
                if whole {
                    spline
                } else {
                    Curve::Piece { of: Rc::new(spline), a: a.max(low), b: b.min(high) }
                }
            }
            130 => return None,
            _ => return None,
        };
        Some(curve.placed(&self.matrix(entry.matrix, 0)?))
    }

    /// A surface with its matrix, and the part of it that is meant.
    fn surface(&self, id: u32, depth: usize) -> Option<(Surface, Option<[[f64; 2]; 2]>)> {
        let (entry, said) = self.file.parameters(id).filter(|_| depth < CHAIN)?;
        let mut window = None;
        let place = |at: usize| self.file.parameters(said.id(at)?)?.1.point(0);
        let frame = |axis: usize, across: usize| {
            let across = if entry.form == 1 { place(across) } else { None };
            Some(Frame::new(place(0)?, place(axis)?, across))
        };
        let surface = match entry.kind {
            108 => {
                let n = said.numbers(0, 4)?;
                let normal = [n[0], n[1], n[2]];
                let size = dot(normal, normal);
                if size == 0.0 {
                    return None;
                }
                Surface::Plane(Frame::new(mul(normal, n[3] / size), normal, None))
            }
            114 => powers_surface(&said)?,
            118 => {
                let ends = |id: u32| {
                    let curve = self.curve(id, depth + 1)?;
                    let [a, b] = curve.domain();
                    (b - a).is_finite().then_some((curve, a, b))
                };
                let (a, from, to) = ends(said.id(0)?)?;
                let a = Curve::Piece { of: Rc::new(a), a: from, b: to };
                let (b, from, to) = ends(said.id(1)?)?;
                let turned = said.number(2) == Some(1.0);
                let (from, to) = if turned { (to, from) } else { (from, to) };
                let b = Curve::Piece { of: Rc::new(b), a: from, b: to };
                Surface::Ruled { a: Rc::new(a), b: Rc::new(b) }
            }
            120 => {
                let Curve::Polyline(axis) = self.line(said.id(0)?)? else { return None };
                let of = self.curve(said.id(1)?, depth + 1)?;
                let (from, to) = (said.number(2)?, said.number(3)?);
                let [low, high] = of.domain();
                window = Some([[from, to], [low, high]]);
                let f = Frame::new(axis[0], sub(axis[1], axis[0]), None);
                Surface::Revolution { of: Rc::new(of), f }
            }
            122 => {
                let of = self.curve(said.id(0)?, depth + 1)?;
                let [low, high] = of.domain();
                window = Some([[low, high], [0.0, 1.0]]);
                let d = sub(said.point(1)?, of.point(low));
                Surface::Extrusion { of: Rc::new(of), d }
            }
            128 => {
                let n = [said.count(0)?, said.count(1)?].map(|last| last.saturating_add(1));
                let degrees = [said.count(2)?, said.count(3)?];
                let count = n[0].checked_mul(n[1]).filter(|count| *count <= said.0.len())?;
                let knots = [0, 1].map(|axis| n[axis].saturating_add(degrees[axis] + 1));
                let u = said.numbers(9, knots[0])?;
                let v = said.numbers(9 + knots[0], knots[1])?;
                let first = 9 + knots[0] + knots[1];
                let weights = said.numbers(first, count)?;
                // The file has u's points one after another; here v's are.
                let mut points = Vec::with_capacity(count);
                for row in 0..n[0] {
                    for column in 0..n[1] {
                        let at = column * n[0] + row;
                        points.push(weighted(said.point(first + count + at * 3)?, weights[at]));
                    }
                }
                let spline = Nurbs2::new(degrees, [u, v], points, n[1])?;
                let domain = spline.domain();
                if let Some(range) = said.numbers(first + count * 4, 4) {
                    let own = [[range[0], range[1]], [range[2], range[3]]];
                    let whole = (0..2).all(|axis| {
                        let [low, high] = domain[axis];
                        own[axis][0] <= low + 1e-9 * (high - low)
                            && own[axis][1] >= high - 1e-9 * (high - low)
                    });
                    let is_some = (0..2).all(|axis| {
                        own[axis][0] < own[axis][1]
                            && own[axis][0] >= domain[axis][0]
                            && own[axis][1] <= domain[axis][1]
                    });
                    window = (!whole && is_some).then_some(own);
                }
                Surface::Nurbs(spline)
            }
            140 => {
                let (of, inner) = self.surface(said.id(4)?, depth + 1)?;
                window = inner;
                let towards = said.point(0)?;
                let middle = window.unwrap_or_else(|| of.domain());
                let middle =
                    middle.map(
                        |[low, high]| {
                            if (high - low).is_finite() { (low + high) / 2.0 } else { 0.0 }
                        },
                    );
                let normal = of.normal(middle[0], middle[1])?;
                let by = said.number(3)? * if dot(normal, towards) < 0.0 { -1.0 } else { 1.0 };
                Surface::Offset { of: Rc::new(of), by }
            }
            190 => Surface::Plane(frame(1, 2)?),
            192 => Surface::Cylinder { f: frame(1, 3)?, r: said.number(2)? },
            194 => {
                let slope = (said.number(3)? * PI / 180.0).tan();
                Surface::Cone { f: frame(1, 4)?, r: said.number(2)?, slope }
            }
            196 => {
                let f = match place(2) {
                    Some(axis) => Frame::new(place(0)?, axis, place(3)),
                    None => Frame { o: place(0)?, ..Frame::WORLD },
                };
                Surface::Sphere { f, r: said.number(1)? }
            }
            198 => Surface::Torus {
                f: frame(1, 4)?,
                r: said.number(2)?,
                tube: said.number(3)?,
                inner: false,
            },
            _ => return None,
        };
        Some((moved(surface, &self.matrix(entry.matrix, 0)?), window))
    }

    /// 110, or anything with two ends as the line between them.
    fn line(&self, id: u32) -> Option<Curve> {
        let curve = self.curve(id, 0)?;
        let [a, b] = curve.domain();
        (b - a).is_finite().then(|| Curve::Polyline(vec![curve.point(a), curve.point(b)]))
    }
}

/// Turned and moved in its own frame where that is all the place does.
fn moved(surface: Surface, place: &Place) -> Surface {
    if *place == Place::NONE {
        return surface;
    }
    Surface::Placed { of: Rc::new(surface), place: *place }
}

/// 104: `Ax² + Bxy + Cy² + Dx + Ey + F = 0` in a plane, from one point of it
/// to another.
fn conic(said: &Parameters) -> Option<Curve> {
    let n = said.numbers(0, 11)?;
    let (a, b, c, d, e, f, z) = (n[0], n[1], n[2], n[3], n[4], n[5], n[6]);
    let (start, end) = ([n[7], n[8], z], [n[9], n[10], z]);
    let split = 4.0 * a * c - b * b;
    // Turned so that `xy` is gone.
    let turn = if b == 0.0 { 0.0 } else { b.atan2(a - c) / 2.0 };
    let (sin, cos) = turn.sin_cos();
    let (big_a, big_c) = (
        a * cos * cos + b * cos * sin + c * sin * sin,
        a * sin * sin - b * cos * sin + c * cos * cos,
    );
    let (big_d, big_e) = (d * cos + e * sin, e * cos - d * sin);
    let frame = |x: f64, y: f64, turn: f64| {
        let (sin, cos) = turn.sin_cos();
        let axis = [cos, sin, 0.0];
        let own = turn_of(x, y, sin, cos);
        Frame { o: [own.0, own.1, z], x: axis, y: [-sin, cos, 0.0], z: [0.0, 0.0, 1.0] }
    };
    let scale = a.abs().max(b.abs()).max(c.abs()).max(1e-300);
    let curve = if split.abs() > 1e-10 * scale * scale {
        let (x, y) = (-big_d / (2.0 * big_a), -big_e / (2.0 * big_c));
        let k = big_a * x * x + big_c * y * y - f;
        let (across, up) = (k / big_a, k / big_c);
        if across > 0.0 && up > 0.0 {
            Curve::Ellipse { f: frame(x, y, turn), a: across.sqrt(), b: up.sqrt() }
        } else {
            let (own, a, b) = if across > 0.0 {
                (turn, across.sqrt(), (-up).sqrt())
            } else {
                (turn + PI / 2.0, up.sqrt(), (-across).sqrt())
            };
            // Its other branch where the start is on that one.
            let center = turn_of(x, y, sin, cos);
            let mut f = Frame { o: [center.0, center.1, z], ..frame(0.0, 0.0, own) };
            if dot(sub(start, f.o), f.x) < 0.0 {
                (f.x, f.y) = (mul(f.x, -1.0), mul(f.y, -1.0));
            }
            Curve::Hyperbola { f, a, b }
        }
    } else {
        // A parabola: one of the two squares is gone.
        let (square, line, other, along_x) = if big_a.abs() > big_c.abs() {
            (big_a, big_d, big_e, false)
        } else {
            (big_c, big_e, big_d, true)
        };
        if square == 0.0 || other == 0.0 {
            return None;
        }
        let middle = -line / (2.0 * square);
        let tip = (square * middle * middle - f) / other;
        let focal = -other / (4.0 * square);
        let (x, y) = if along_x { (tip, middle) } else { (middle, tip) };
        let center = turn_of(x, y, sin, cos);
        let axis = if along_x { [cos, sin, 0.0] } else { [-sin, cos, 0.0] };
        let axis = mul(axis, focal.signum());
        let up = [0.0, 0.0, 1.0];
        let f = Frame { o: [center.0, center.1, z], x: axis, y: cross(up, axis), z: up };
        Curve::Parabola { f, focal: focal.abs() }
    };
    let (from, mut to) = (curve.nearest(start), curve.nearest(end));
    if let Some(period) = curve.period()
        && to <= from + 1e-9
    {
        to += period;
    }
    Some(Curve::Piece { of: Rc::new(curve), a: from, b: to })
}

fn turn_of(x: f64, y: f64, sin: f64, cos: f64) -> (f64, f64) {
    (x * cos - y * sin, x * sin + y * cos)
}

/// The four points of a cubic said as powers over a step of `size`.
fn bezier([a, b, c, d]: [f64; 4], size: f64) -> [f64; 4] {
    let (b, c, d) = (b * size, c * size * size, d * size * size * size);
    [a, a + b / 3.0, a + b * 2.0 / 3.0 + c / 3.0, a + b + c + d]
}

/// Each break as often as a cubic's pieces, end to end, want it.
fn pieces_knots(breaks: &[f64]) -> Vec<f64> {
    let last = breaks.len() - 1;
    let times = |at: usize| if at == 0 || at == last { 4 } else { 3 };
    breaks.iter().enumerate().flat_map(|(at, own)| std::iter::repeat_n(*own, times(at))).collect()
}

/// 112: cubics end to end.
fn powers_curve(said: &Parameters) -> Option<Curve> {
    let count = said.count(3)?.min(said.0.len());
    let breaks = said.numbers(4, count + 1).filter(|_| count > 0)?;
    let mut points: Vec<V3> = Vec::with_capacity(count * 3 + 1);
    for piece in 0..count {
        let n = said.numbers(5 + count + piece * 12, 12)?;
        let size = breaks[piece + 1] - breaks[piece];
        let axes = [0, 4, 8].map(|at| bezier([n[at], n[at + 1], n[at + 2], n[at + 3]], size));
        points.extend((usize::from(piece > 0)..4).map(|at| axes.map(|axis| axis[at])));
    }
    let points = points.into_iter().map(|point| weighted(point, 1.0)).collect();
    Nurbs1::new(3, pieces_knots(&breaks), points).map(Curve::Nurbs)
}

/// 114: bicubic patches side by side.
fn powers_surface(said: &Parameters) -> Option<Surface> {
    let (m, n) = (said.count(2)?.min(said.0.len()), said.count(3)?.min(said.0.len()));
    let u = said.numbers(4, m + 1).filter(|_| m > 0 && n > 0)?;
    let v = said.numbers(5 + m, n + 1)?;
    let first = 6 + m + n;
    let (rows, across) = (m * 3 + 1, n * 3 + 1);
    if rows.checked_mul(across)? > said.0.len() {
        return None;
    }
    let mut points = vec![[0.0; 3]; rows * across];
    for i in 0..m {
        for j in 0..n {
            // A patch of nothing is written after each row's last.
            let own = said.numbers(first + (i * (n + 1) + j) * 48, 48)?;
            let (du, dv) = (u[i + 1] - u[i], v[j + 1] - v[j]);
            for axis in 0..3 {
                // Powers of s for each power of t, first.
                let n = &own[axis * 16..axis * 16 + 16];
                let along: Vec<[f64; 4]> = (0..4)
                    .map(|t| bezier([n[t * 4], n[t * 4 + 1], n[t * 4 + 2], n[t * 4 + 3]], du))
                    .collect();
                for s in 0..4 {
                    let up = bezier([along[0][s], along[1][s], along[2][s], along[3][s]], dv);
                    for (t, value) in up.into_iter().enumerate() {
                        points[(i * 3 + s) * across + j * 3 + t][axis] = value;
                    }
                }
            }
        }
    }
    let points = points.into_iter().map(|point| weighted(point, 1.0)).collect();
    let knots = [pieces_knots(&u), pieces_knots(&v)];
    Nurbs2::new([3, 3], knots, points, across).map(Surface::Nurbs)
}
