//! OpenCASCADE's own text (`BRepTools::Write`): tables of places, curves and
//! surfaces, then shapes made of the shapes written before them.

use std::collections::HashMap;
use std::rc::Rc;

use super::Drawing;
use super::geom::{Curve, Frame, Place, Surface, V3, distance, unit};
use super::mesh::{Body, Edge, Face, Loop};
use super::nurbs::{Nurbs1, Nurbs2, weighted};
use crate::error::{Error, Result};
use crate::format::Format;
use crate::limits::Job;
use crate::model::{Mesh, Model, Up};
use crate::text::Text;

pub(super) fn read(bytes: &[u8], job: &Job) -> Result<Model> {
    if !super::looks_like_brep(bytes) {
        return Err(Error::damaged("This isn't a BREP file, whatever its name says."));
    }
    let file = File::new(bytes, job)?.ok_or_else(|| {
        Error::damaged("This BREP file is damaged: it is cut short, or isn't one we can read.")
    })?;
    let mut drawing = Drawing::new(Model::new(Format::Brep, None, Up::Z), job);
    let mut brep = Brep { file: &file, job, made: HashMap::new(), steps: 0 };
    brep.shape(&file.root, &Place::NONE, true, &mut drawing, 0)?;
    drawing.finish()
}

/// One shape's use in another: which, turned or not, and where.
#[derive(Debug, Clone, Copy, Default)]
struct Use {
    shape: usize,
    is_turned: bool,
    /// Neither one side nor the other: an edge inside a face.
    is_loose: bool,
    place: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Kind {
    #[default]
    Vertex,
    Edge,
    Wire,
    Face,
    Shell,
    Solid,
    /// A compound of solids, or of anything.
    Group,
}

#[derive(Debug, Clone, Default)]
struct Shape {
    kind: Kind,
    point: V3,
    /// An edge's curve in space: which, its place, and from where to where.
    curve: Option<(usize, usize, f64, f64)>,
    /// One on a surface: which of the flat ones, the surface, its place.
    flat: Option<(usize, usize, usize, f64, f64)>,
    is_degenerate: bool,
    surface: (usize, usize),
    /// A face's triangles, where the file has some.
    triangles: usize,
    parts: Vec<Use>,
}

/// Tables are counted from 1, as the file does; 0 is none.
struct File {
    places: Vec<Place>,
    flats: Vec<Option<Curve>>,
    curves: Vec<Option<Curve>>,
    surfaces: Vec<Option<Surface>>,
    triangulations: Vec<Mesh>,
    /// The last written is the first.
    shapes: Vec<Shape>,
    root: Use,
}

struct Reader<'a, 'b> {
    text: Text<'a>,
    job: &'a Job<'b>,
    steps: usize,
}

impl File {
    /// None for one that stops being what it should.
    fn new(bytes: &[u8], job: &Job) -> Result<Option<Self>> {
        let mut reader = Reader { text: Text::new(bytes), job, steps: 0 };
        let file = reader.file();
        job.check()?;
        Ok(file)
    }
}

impl<'a> Reader<'a, '_> {
    /// The next word, on whatever line.
    fn word(&mut self) -> Option<&'a [u8]> {
        self.text.skip_whitespace();
        self.text.word()
    }

    /// None once asked to stop, too: what waits looks.
    fn go_on(&mut self) -> Option<()> {
        self.steps += 1;
        if self.steps & 0xFFF == 0 { self.job.check().ok() } else { Some(()) }
    }

    fn count(&mut self) -> Option<usize> {
        let count = usize::try_from(crate::text::integer(self.word()?)?).ok()?;
        // Each of whatever is counted takes a byte at least.
        (count <= self.text.bytes.len()).then_some(count)
    }

    fn number(&mut self) -> Option<f64> {
        self.go_on()?;
        crate::text::number(self.word()?)
    }

    fn point(&mut self) -> Option<V3> {
        Some([self.number()?, self.number()?, self.number()?])
    }

    /// On to the table called `name`, and how many it has.
    fn table(&mut self, name: &[u8]) -> Option<usize> {
        loop {
            self.go_on()?;
            if self.word()? == name {
                return self.count();
            }
        }
    }

    fn file(&mut self) -> Option<File> {
        // "CASCADE Topology V3, …": what is written beside a pcurve and a
        // triangulation changed.
        while self.word()? != b"Topology" {}
        let version = match self.word()? {
            b"V1" | b"V1," => 1,
            b"V2" | b"V2," => 2,
            b"V3" | b"V3," => 3,
            _ => return None,
        };
        let mut places = vec![Place::NONE];
        for _ in 0..self.table(b"Locations")? {
            let place = self.place(&places)?;
            places.push(place);
        }
        let mut flats = vec![None];
        for _ in 0..self.table(b"Curve2ds")? {
            flats.push(self.curve(true, 0)?);
        }
        let mut curves = vec![None];
        for _ in 0..self.table(b"Curves")? {
            curves.push(self.curve(false, 0)?);
        }
        let count = self.table(b"Polygon3D")?;
        for _ in 0..count {
            let (points, has_parameters) = (self.count()?, self.count()? == 1);
            self.skip(1 + points * 3 + if has_parameters { points } else { 0 })?;
        }
        let count = self.table(b"PolygonOnTriangulations")?;
        for _ in 0..count {
            let points = self.count()?;
            self.skip(points)?;
            // "p", how fine, and whether each has a parameter.
            self.word()?;
            self.number()?;
            if self.count()? == 1 {
                self.skip(points)?;
            }
        }
        let mut surfaces = vec![None];
        for _ in 0..self.table(b"Surfaces")? {
            surfaces.push(self.surface(0)?);
        }
        let mut triangulations = vec![Mesh::default()];
        for _ in 0..self.table(b"Triangulations")? {
            triangulations.push(self.triangulation(version)?);
        }
        let count = self.table(b"TShapes")?;
        let mut shapes = Vec::with_capacity(count);
        for _ in 0..count {
            let shape = self.shape(version, count)?;
            shapes.push(shape);
        }
        // Numbered from the last.
        shapes.reverse();
        let root = self.part(count)??;
        Some(File { places, flats, curves, surfaces, triangulations, shapes, root })
    }

    fn skip(&mut self, words: usize) -> Option<()> {
        for _ in 0..words {
            self.go_on()?;
            self.word()?;
        }
        Some(())
    }

    fn place(&mut self, known: &[Place]) -> Option<Place> {
        if self.count()? == 1 {
            let mut rows = [[0.0; 4]; 3];
            for value in rows.iter_mut().flatten() {
                *value = self.number()?;
            }
            let column = |at: usize| [rows[0][at], rows[1][at], rows[2][at]];
            return Some(Place { columns: [column(0), column(1), column(2)], o: column(3) });
        }
        // Others one after another, each some times over, to a 0.
        let mut out = Place::NONE;
        loop {
            let at = self.count()?;
            if at == 0 {
                return Some(out);
            }
            let times = crate::text::integer(self.word()?)?;
            let own = *known.get(at)?;
            let own = if times < 0 { own.inverse()? } else { own };
            for _ in 0..times.unsigned_abs().min(1000) {
                out = own.after(&out);
            }
        }
    }

    /// A place, or a direction: two numbers where it is flat.
    fn at(&mut self, is_flat: bool) -> Option<V3> {
        if is_flat { Some([self.number()?, self.number()?, 0.0]) } else { self.point() }
    }

    /// A round's axes: the flat ones say x and y, the others what is up first.
    fn frame(&mut self, is_flat: bool) -> Option<Frame> {
        let o = self.at(is_flat)?;
        let z = if is_flat { [0.0, 0.0, 1.0] } else { self.point()? };
        let (x, y) = (unit(self.at(is_flat)?)?, unit(self.at(is_flat)?)?);
        Some(Frame { o, x, y, z: unit(z)? })
    }

    /// `Some(None)` for one that is whole and that nothing can be made of.
    fn curve(&mut self, is_flat: bool, depth: usize) -> Option<Option<Curve>> {
        if depth > 16 {
            return None;
        }
        Some(match self.count()? {
            1 => Some(Curve::Line { o: self.at(is_flat)?, d: self.at(is_flat)? }),
            2 => Some(Curve::Circle { f: self.frame(is_flat)?, r: self.number()? }),
            3 => Some(Curve::Ellipse {
                f: self.frame(is_flat)?,
                a: self.number()?,
                b: self.number()?,
            }),
            4 => {
                // Its parameter is the length along its own y.
                let (f, focal) = (self.frame(is_flat)?, self.number()?);
                (focal > 0.0).then(|| {
                    let of = Rc::new(Curve::Parabola { f, focal });
                    Curve::Piece { of, a: 0.0, b: 0.5 / focal }
                })
            }
            5 => Some(Curve::Hyperbola {
                f: self.frame(is_flat)?,
                a: self.number()?,
                b: self.number()?,
            }),
            6 => {
                let (is_rational, degree) = (self.count()? == 1, self.count()?);
                let points = self.poles(degree.checked_add(1)?, is_rational, is_flat)?;
                let knots = [vec![0.0; degree + 1], vec![1.0; degree + 1]].concat();
                Nurbs1::new(degree, knots, points).map(Curve::Nurbs)
            }
            7 => {
                let (is_rational, is_periodic) = (self.count()? == 1, self.count()? == 1);
                let (degree, points, knots) = (self.count()?, self.count()?, self.count()?);
                let points = self.poles(points, is_rational, is_flat)?;
                let (knots, points) = opened(self.knots(knots)?, points, degree, is_periodic)?;
                Nurbs1::new(degree, knots, points).map(Curve::Nurbs)
            }
            8 => {
                // A part of another, by that one's own parameter: an edge
                // says from where to where itself.
                self.skip(2)?;
                self.curve(is_flat, depth + 1)?
            }
            9 => {
                let by = self.number()?;
                let about = if is_flat { [0.0, 0.0, 1.0] } else { self.point()? };
                self.curve(is_flat, depth + 1)?.map(|of| Curve::Offset {
                    of: Rc::new(of),
                    by,
                    about,
                })
            }
            _ => return None,
        })
    }

    fn poles(&mut self, count: usize, is_rational: bool, is_flat: bool) -> Option<Vec<[f64; 4]>> {
        if count > self.text.bytes.len() {
            return None;
        }
        (0..count)
            .map(|_| {
                let point = self.at(is_flat)?;
                Some(weighted(point, if is_rational { self.number()? } else { 1.0 }))
            })
            .collect()
    }

    /// Each with how often it counts.
    fn knots(&mut self, count: usize) -> Option<Vec<(f64, usize)>> {
        (0..count).map(|_| Some((self.number()?, self.count()?.min(100)))).collect()
    }

    fn surface(&mut self, depth: usize) -> Option<Option<Surface>> {
        if depth > 16 {
            return None;
        }
        Some(match self.count()? {
            1 => Some(Surface::Plane(self.frame(false)?)),
            2 => Some(Surface::Cylinder { f: self.frame(false)?, r: self.number()? }),
            3 => {
                let (f, r, angle) = (self.frame(false)?, self.number()?, self.number()?);
                Some(Surface::Cone { f, r, slope: angle.tan() })
            }
            4 => Some(Surface::Sphere { f: self.frame(false)?, r: self.number()? }),
            5 => Some(Surface::Torus {
                f: self.frame(false)?,
                r: self.number()?,
                tube: self.number()?,
                inner: false,
            }),
            6 => {
                let d = self.point()?;
                self.curve(false, 0)?.map(|of| Surface::Extrusion { of: Rc::new(of), d })
            }
            7 => {
                let (o, z) = (self.point()?, self.point()?);
                let f = Frame::new(o, z, None);
                self.curve(false, 0)?.map(|of| Surface::Revolution { of: Rc::new(of), f })
            }
            8 => {
                let is_rational = [self.count()? == 1, self.count()? == 1].contains(&true);
                let degrees = [self.count()?, self.count()?];
                let counts = [degrees[0].checked_add(1)?, degrees[1].checked_add(1)?];
                let points = self.poles(counts[0].checked_mul(counts[1])?, is_rational, false)?;
                let knots = counts.map(|count| [vec![0.0; count], vec![1.0; count]].concat());
                Nurbs2::new(degrees, knots, points, counts[1]).map(Surface::Nurbs)
            }
            9 => {
                let is_rational = [self.count()? == 1, self.count()? == 1].contains(&true);
                let is_periodic = [self.count()? == 1, self.count()? == 1];
                let degrees = [self.count()?, self.count()?];
                let counts = [self.count()?, self.count()?];
                let knots = [self.count()?, self.count()?];
                let points = self.poles(counts[0].checked_mul(counts[1])?, is_rational, false)?;
                let (u, v) = (self.knots(knots[0])?, self.knots(knots[1])?);
                opened_surface([u, v], points, counts, degrees, is_periodic).map(Surface::Nurbs)
            }
            10 => {
                self.skip(4)?;
                self.surface(depth + 1)?
            }
            11 => {
                let by = self.number()?;
                self.surface(depth + 1)?.map(|of| Surface::Offset { of: Rc::new(of), by })
            }
            _ => return None,
        })
    }

    fn triangulation(&mut self, version: usize) -> Option<Mesh> {
        let (points, triangles) = (self.count()?, self.count()?);
        let has_uvs = self.count()? == 1;
        let has_normals = version >= 3 && self.count()? == 1;
        self.number()?;
        let mut mesh = Mesh::default();
        for _ in 0..points {
            mesh.positions.push(self.point()?.map(|value| value as f32));
        }
        if has_uvs {
            self.skip(points * 2)?;
        }
        for _ in 0..triangles * 3 {
            self.go_on()?;
            mesh.indices.push(u32::try_from(self.count()?.checked_sub(1)?).ok()?);
        }
        if has_normals {
            self.skip(points * 3)?;
        }
        Some(mesh)
    }

    fn shape(&mut self, version: usize, count: usize) -> Option<Shape> {
        self.go_on()?;
        let mut shape = Shape::default();
        shape.kind = match self.word()? {
            b"Ve" => {
                self.number()?;
                shape.point = self.point()?;
                // Where it is on curves and surfaces: to a "0 0".
                loop {
                    self.number()?;
                    match self.count()? {
                        0 => break,
                        1 => self.skip(2)?,
                        2 | 3 => self.skip(3)?,
                        _ => return None,
                    }
                }
                Kind::Vertex
            }
            b"Ed" => {
                self.skip(3)?;
                shape.is_degenerate = self.count()? == 1;
                self.edge(&mut shape, version)?;
                Kind::Edge
            }
            b"Fa" => {
                self.skip(2)?;
                shape.surface = (self.count()?, self.count()?);
                // A "2" and a number: its triangles.
                let start = self.text.at;
                if self.word()? == b"2" {
                    shape.triangles = self.count()?;
                } else {
                    self.text.at = start;
                }
                Kind::Face
            }
            b"Wi" => Kind::Wire,
            b"Sh" => Kind::Shell,
            b"So" => Kind::Solid,
            b"CS" | b"Co" => Kind::Group,
            _ => return None,
        };
        // Seven flags in one word.
        self.word()?;
        while let Some(part) = self.part(count)? {
            self.go_on()?;
            shape.parts.push(part);
        }
        Some(shape)
    }

    fn edge(&mut self, shape: &mut Shape, version: usize) -> Option<()> {
        loop {
            let kind = self.count()?;
            match kind {
                0 => return Some(()),
                1 => {
                    let (curve, place) = (self.count()?, self.count()?);
                    let (from, to) = (self.number()?, self.number()?);
                    if curve > 0 {
                        shape.curve = Some((curve, place, from, to));
                    }
                }
                2 | 3 => {
                    let flat = self.count()?;
                    if kind == 3 {
                        // The seam's other side and how smooth it is, as
                        // one word: "2CN".
                        self.skip(1)?;
                    }
                    let (surface, place) = (self.count()?, self.count()?);
                    let (from, to) = (self.number()?, self.number()?);
                    if version >= 2 && self.is_next_of_four(version) {
                        // Their ends' parameters too.
                        self.skip(4)?;
                    }
                    shape.flat = Some((flat, surface, place, from, to));
                }
                4 => self.skip(5)?,
                5 => self.skip(2)?,
                6 => self.skip(3)?,
                7 => self.skip(4)?,
                _ => return None,
            }
        }
    }

    /// Whether the next line has four words, and isn't a polygon's: the
    /// second version writes such a line after every pcurve, the third never
    /// or always, by who wrote it.
    fn is_next_of_four(&mut self, version: usize) -> bool {
        let start = self.text.at;
        self.text.skip_whitespace();
        let line = self.text.line();
        self.text.at = start;
        let mut words = line.split_ascii_whitespace();
        let first = words.next();
        words.count() == 3 && (version == 2 || first != Some("6"))
    }

    /// "+12 0": a shape, which way, and where. `Some(None)` at a "*".
    fn part(&mut self, count: usize) -> Option<Option<Use>> {
        let word = self.word()?;
        let (&sign, number) = word.split_first()?;
        if sign == b'*' {
            return Some(None);
        }
        let shape = usize::try_from(crate::text::integer(number)?).ok()?.checked_sub(1)?;
        let place = self.count()?;
        let is_known = shape < count && matches!(sign, b'+' | b'-' | b'i' | b'e');
        is_known.then_some(Some(Use {
            shape,
            is_turned: sign == b'-',
            is_loose: matches!(sign, b'i' | b'e'),
            place,
        }))
    }
}

/// A spline that comes round again, said without what is said twice, as one
/// that says all of it.
type Opened = (Vec<f64>, Vec<[f64; 4]>);

fn opened(
    knots: Vec<(f64, usize)>,
    points: Vec<[f64; 4]>,
    degree: usize,
    is_periodic: bool,
) -> Option<Opened> {
    let flat: Vec<f64> =
        knots.iter().flat_map(|(knot, times)| std::iter::repeat_n(*knot, *times)).collect();
    if !is_periodic {
        return Some((flat, points));
    }
    let (first, last) = (knots.first()?, knots.last()?);
    let period = last.0 - first.0;
    let count = points.len();
    if count == 0 || degree == 0 || degree > 100 || period <= 0.0 || flat.len() != count + first.1 {
        return None;
    }
    // One round's knots, without the last's; then as far either way as the
    // degree needs.
    let round = &flat[..count];
    let at = |index: isize| {
        let turn = index.div_euclid(count as isize);
        round[index.rem_euclid(count as isize) as usize] + turn as f64 * period
    };
    // The curve starts at the last knot of the first value.
    let start = first.1 as isize - 1 - degree as isize;
    let total = count + degree;
    let knots = (0..total + degree + 1).map(|index| at(start + index as isize)).collect();
    let points = (0..total).map(|index| points[index % count]).collect();
    Some((knots, points))
}

fn opened_surface(
    knots: [Vec<(f64, usize)>; 2],
    points: Vec<[f64; 4]>,
    counts: [usize; 2],
    degrees: [usize; 2],
    is_periodic: [bool; 2],
) -> Option<Nurbs2> {
    let [u, v] = knots;
    if counts[1] == 0 || points.len() != counts[0].checked_mul(counts[1])? {
        return None;
    }
    // Each row opened along v, then each column along u.
    let rows: Option<Vec<Opened>> = points
        .chunks_exact(counts[1])
        .map(|row| opened(v.clone(), row.to_vec(), degrees[1], is_periodic[1]))
        .collect();
    let rows = rows?;
    let across = rows.first()?.1.len();
    let columns: Option<Vec<Opened>> = (0..across)
        .map(|at| {
            let column = rows.iter().map(|row| row.1[at]).collect();
            opened(u.clone(), column, degrees[0], is_periodic[0])
        })
        .collect();
    let columns = columns?;
    let (u, long) = (columns.first()?.0.clone(), columns.first()?.1.len());
    let points = (0..long).flat_map(|at| columns.iter().map(move |column| column.1[at])).collect();
    Nurbs2::new(degrees, [u, rows.first()?.0.clone()], points, across)
}

struct Brep<'a> {
    file: &'a File,
    job: &'a Job<'a>,
    /// Bodies already made, turned or not.
    made: HashMap<(usize, bool), Option<usize>>,
    steps: usize,
}

impl Brep<'_> {
    fn place(&self, at: usize) -> Place {
        self.file.places.get(at).copied().unwrap_or(Place::NONE)
    }

    /// Solids, and shells and faces outside one, each a body.
    fn shape(
        &mut self,
        this: &Use,
        above: &Place,
        same: bool,
        drawing: &mut Drawing,
        depth: usize,
    ) -> Result<()> {
        self.steps += 1;
        self.job.every(self.steps)?;
        self.job.limits.check_instances(self.steps / 10)?;
        if depth > self.job.limits.depth {
            return Err(Error::too_large("This BREP file is damaged: its shapes are too deep."));
        }
        let Some(shape) = self.file.shapes.get(this.shape) else { return Ok(()) };
        let (place, same) = (above.after(&self.place(this.place)), same != this.is_turned);
        match shape.kind {
            Kind::Group => {
                // Faces that stand alone are one body, not one each.
                let is_face = |part: &&Use| {
                    self.file.shapes.get(part.shape).is_some_and(|own| own.kind == Kind::Face)
                };
                let faces: Vec<Use> = shape.parts.iter().filter(is_face).copied().collect();
                if !faces.is_empty() {
                    let mut making = Making::new(self);
                    for face in &faces {
                        making.shape(face, &Place::NONE, same, 0)?;
                    }
                    let (body, missing) = (making.body, making.missing);
                    drawing.missing += missing;
                    if let Some(mesh) = drawing.body(&body)? {
                        drawing.place(mesh, "", "", &place, None);
                    }
                }
                for part in shape.parts.iter().filter(|part| !is_face(part)) {
                    self.shape(part, &place, same, drawing, depth + 1)?;
                }
            }
            Kind::Solid | Kind::Shell | Kind::Face => {
                let key = (this.shape, same);
                let mesh = match self.made.get(&key) {
                    Some(mesh) => *mesh,
                    None => {
                        let mut making = Making::new(self);
                        let own = Use { shape: this.shape, ..Use::default() };
                        making.shape(&own, &Place::NONE, same, 0)?;
                        let (body, missing, ready) = (making.body, making.missing, making.ready);
                        drawing.missing += missing;
                        let mesh = drawing.body_with(&body, ready)?;
                        self.made.insert(key, mesh);
                        mesh
                    }
                };
                if let Some(mesh) = mesh {
                    drawing.place(mesh, "", "", &place, None);
                }
            }
            Kind::Vertex | Kind::Edge | Kind::Wire => {}
        }
        Ok(())
    }
}

/// One body's faces in the making.
struct Making<'a> {
    file: &'a File,
    job: &'a Job<'a>,
    body: Body,
    /// Faces the file has as triangles and nothing else.
    ready: Vec<Mesh>,
    edges: HashMap<(usize, Vec<u64>), Option<usize>>,
    missing: usize,
}

impl<'a> Making<'a> {
    fn new(brep: &Brep<'a>) -> Self {
        Self {
            file: brep.file,
            job: brep.job,
            body: Body::default(),
            ready: Vec::new(),
            edges: HashMap::new(),
            missing: 0,
        }
    }

    fn place(&self, at: usize) -> Place {
        self.file.places.get(at).copied().unwrap_or(Place::NONE)
    }

    fn shape(&mut self, this: &Use, above: &Place, same: bool, depth: usize) -> Result<()> {
        self.job.check()?;
        self.job.limits.check_triangles(self.body.faces.len())?;
        let Some(shape) = self.file.shapes.get(this.shape).filter(|_| depth < 8) else {
            return Ok(());
        };
        let (place, same) = (above.after(&self.place(this.place)), same != this.is_turned);
        if shape.kind != Kind::Face {
            for part in &shape.parts {
                self.shape(part, &place, same, depth + 1)?;
            }
            return Ok(());
        }
        if self.face(shape, &place, same).is_none() {
            match self.file.triangulations.get(shape.triangles).filter(|_| shape.triangles > 0) {
                Some(mesh) => self.ready.push(settled(mesh, &place, same)),
                None => self.missing += 1,
            }
        }
        Ok(())
    }

    fn face(&mut self, shape: &Shape, place: &Place, same: bool) -> Option<()> {
        let surface = self.file.surfaces.get(shape.surface.0)?.clone()?;
        let stands = place.after(&self.place(shape.surface.1));
        let mut loops = Vec::new();
        for wire in &shape.parts {
            let own = self.file.shapes.get(wire.shape)?;
            if own.kind != Kind::Wire {
                continue;
            }
            let wire_place = place.after(&self.place(wire.place));
            let mut edges = Vec::new();
            for part in own.parts.iter().filter(|part| !part.is_loose) {
                let Some(edge) = self.edge(part, &wire_place) else { continue };
                // The file has them go round the surface's own side, whichever
                // side the face has; ours go round the face's.
                edges.push((edge, (part.is_turned == wire.is_turned) == same));
            }
            if !edges.is_empty() {
                loops.push(Loop::Edges(self.in_order(edges)));
            }
        }
        let surface = if stands == Place::NONE {
            surface
        } else {
            Surface::Placed { of: Rc::new(surface), place: stands }
        };
        self.body.faces.push(Face { surface, same, loops, window: None, color: None });
        Some(())
    }

    /// An edge's number; none for one that is a point.
    fn edge(&mut self, this: &Use, above: &Place) -> Option<usize> {
        let place = above.after(&self.place(this.place));
        let key = place.columns.iter().flatten().chain(&place.o).map(|value| value.to_bits());
        let key = (this.shape, key.collect());
        if let Some(known) = self.edges.get(&key) {
            return *known;
        }
        let edge = self.made(this.shape, &place);
        let number = edge.map(|edge| {
            self.body.edges.push(edge);
            self.body.edges.len() - 1
        });
        self.edges.insert(key, number);
        number
    }

    fn made(&self, shape: usize, place: &Place) -> Option<Edge> {
        let shape = self.file.shapes.get(shape).filter(|own| own.kind == Kind::Edge)?;
        if shape.is_degenerate {
            return None;
        }
        let (curve, stands, range) = match (shape.curve, shape.flat) {
            (Some((curve, stands, from, to)), _) => {
                (self.file.curves.get(curve)?.clone()?, stands, [from, to])
            }
            (None, Some((flat, surface, stands, from, to))) => {
                let mut of = self.file.flats.get(flat)?.clone()?;
                let on = self.file.surfaces.get(surface)?.clone()?;
                if let Surface::Cone { slope, .. } = &on {
                    // Its v is a length along the side, ours one up the axis.
                    let up = 1.0 / slope.hypot(1.0);
                    let [x, y, z] = Place::NONE.columns;
                    let columns = [x, super::geom::mul(y, up), z];
                    of = of.placed(&Place { columns, o: [0.0; 3] });
                }
                (Curve::Drawn { of: Rc::new(of), on: Rc::new(on) }, stands, [from, to])
            }
            (None, None) => return None,
        };
        // Its corners: the one it goes to is said turned.
        let corner = |is_turned: bool| {
            let part =
                shape.parts.iter().find(|part| !part.is_loose && part.is_turned == is_turned)?;
            let own = self.file.shapes.get(part.shape).filter(|own| own.kind == Kind::Vertex)?;
            Some(place.after(&self.place(part.place)).point(own.point))
        };
        let curve = curve.placed(&place.after(&self.place(stands)));
        let is_finite = range.iter().all(|end| end.is_finite() && end.abs() < 1e50);
        let range = if is_finite {
            range
        } else {
            [corner(false)?, corner(true)?].map(|p| curve.nearest(p))
        };
        Some(Edge { curve, range, ends: corner(false).zip(corner(true)).map(|(a, b)| [a, b]) })
    }

    /// A wire's edges end to end: the file's own order needn't be.
    fn in_order(&self, mut edges: Vec<(usize, bool)>) -> Vec<(usize, bool)> {
        let ends = |(edge, along): (usize, bool)| {
            let edge = &self.body.edges[edge];
            let [a, b] = edge.ends.unwrap_or_else(|| edge.range.map(|t| edge.curve.point(t)));
            if along { [a, b] } else { [b, a] }
        };
        if edges.len() > 2000 {
            return edges;
        }
        if let Some(order) =
            round_trip(&edges, &edges.iter().map(|edge| ends(*edge)).collect::<Vec<_>>())
        {
            return order.into_iter().map(|at| edges[at]).collect();
        }
        let mut out = vec![edges.remove(0)];
        while !edges.is_empty() {
            let end = ends(out[out.len() - 1])[1];
            let far = |edge: &(usize, bool)| distance(ends(*edge)[0], end);
            let mut next = 0;
            for at in 1..edges.len() {
                if far(&edges[at]) < far(&edges[next]) * (1.0 - 1e-9) - 1e-12 {
                    next = at;
                }
            }
            out.push(edges.remove(next));
        }
        out
    }
}

/// An order in which every edge goes on from the one before it and none turns
/// back along it at once: past a seam that a hole crosses, the nearest edge
/// is not always the next.
fn round_trip(edges: &[(usize, bool)], ends: &[[V3; 2]]) -> Option<Vec<usize>> {
    let size = ends.iter().map(|[a, b]| distance(*a, *b)).fold(0.0, f64::max);
    let meets = |a: V3, b: V3| distance(a, b) <= size * 1e-6 + 1e-12;
    let follows = |last: usize, next: usize| {
        let is_back = edges[last].0 == edges[next].0 && edges[last].1 != edges[next].1;
        meets(ends[last][1], ends[next][0]) && !is_back
    };
    let mut order = vec![0];
    let mut used = vec![false; edges.len()];
    used[0] = true;
    let mut from = 0;
    for _ in 0..20_000 {
        let last = *order.last()?;
        if order.len() == edges.len() && follows(last, 0) {
            return Some(order);
        }
        match (from..edges.len()).find(|next| !used[*next] && follows(last, *next)) {
            Some(next) => {
                used[next] = true;
                order.push(next);
                from = 0;
            }
            None => {
                // Not that one, then: the next that would do.
                used[last] = false;
                order.pop();
                from = last + 1;
            }
        }
    }
    None
}

fn settled(mesh: &Mesh, place: &Place, same: bool) -> Mesh {
    let mut mesh = mesh.clone();
    for point in &mut mesh.positions {
        *point = place.point(point.map(f64::from)).map(|value| value as f32);
    }
    if !same {
        mesh.indices.as_chunks_mut::<3>().0.iter_mut().for_each(|corners| corners.swap(1, 2));
    }
    mesh
}
