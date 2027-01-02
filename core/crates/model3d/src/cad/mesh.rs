//! Exact shapes as triangles.
//!
//! Every edge is made a line of points once, and both faces beside it take
//! those points, so they meet. A face is laid out in its surface's own two
//! parameters, cut into triangles there (a constrained Delaunay
//! triangulation, `spade`'s), and cut finer where the surface leaves them.
//! A face that can't be laid out is left out and counted: a viewer shows the
//! rest.

use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::TAU;
use std::panic::AssertUnwindSafe;

use spade::handles::FixedVertexHandle;
use spade::{ConstrainedDelaunayTriangulation, HasPosition, Point2, Triangulation};

use super::geom::{Curve, Pole, Surface, V3, cross, distance, dot, length, mix, sub, unit};
use crate::error::Result;
use crate::limits::Job;
use crate::model::{Color, Mesh};

/// The most a curve or a surface turns between two points of it: 18 sides a
/// circle. Under the outline's crease, so a cylinder shows no lines.
const ANGLE: f64 = 0.35;
/// How far a triangle may be from its surface, of the body's size.
const DEFLECTION: f64 = 0.001;
/// The most points of one edge, and inside one face.
const EDGE_POINTS: usize = 4_000;
const FACE_POINTS: usize = 20_000;

#[derive(Debug, Clone)]
pub(super) struct Edge {
    pub curve: Curve,
    /// Its parameters where it starts and ends.
    pub range: [f64; 2],
    /// Its two corners, where the file says them beside the curve.
    pub ends: Option<[V3; 2]>,
}

impl Edge {
    /// `curve` from `start` to `end`, along it or against it.
    pub fn between(curve: Curve, start: V3, end: V3, along: bool) -> Self {
        let from = curve.nearest(start);
        let mut to = curve.nearest(end);
        let mut from = from;
        let close = 1e-9 * (1.0 + length(start));
        let [low, high] = curve.domain();
        let is_whole = |curve: &Curve| {
            (high - low).is_finite()
                && distance(curve.point(low), curve.point(high))
                    <= 1e-3 * distance(curve.point(low), curve.point((low + high) / 2.0))
        };
        if curve.period().is_none() && distance(start, end) <= close && is_whole(&curve) {
            // Closed, near enough: the whole of it.
            (from, to) = if along { (low, high) } else { (high, low) };
        } else if let Some(period) = curve.period() {
            let turn = if along { period } else { -period };
            if distance(start, end) <= close {
                to = from + turn;
            } else {
                to = from + (to - from).rem_euclid(period);
                if !along {
                    to -= period;
                }
                // Too near to tell apart on the curve: a sliver, not a round.
                if (to - from).abs() > period * (1.0 - 1e-9) && distance(start, end) < 1e-6 {
                    to = from;
                }
            }
        }
        Self { curve, range: [from, to], ends: Some([start, end]) }
    }
}

#[derive(Debug, Clone)]
pub(super) enum Loop {
    /// Edges by number, each along itself or against.
    Edges(Vec<(usize, bool)>),
    Points(Vec<V3>),
}

#[derive(Debug, Clone)]
pub(super) struct Face {
    pub surface: Surface,
    /// Whether its outside is the surface's u × v side.
    pub same: bool,
    pub loops: Vec<Loop>,
    /// The part of its parameters it is, where the file says that and no
    /// outline.
    pub window: Option<[[f64; 2]; 2]>,
    pub color: Option<Color>,
}

#[derive(Debug, Clone, Default)]
pub(super) struct Body {
    pub edges: Vec<Edge>,
    pub faces: Vec<Face>,
}

/// A body as triangles, and how many of its faces are missing. `before` are
/// the triangles other bodies already have.
pub(super) fn mesh(body: &Body, job: &Job, before: usize) -> Result<(Mesh, usize)> {
    let size = size(body);
    let fine = (size * DEFLECTION).max(1e-12);
    let mut lines = Vec::with_capacity(body.edges.len());
    for edge in &body.edges {
        job.check()?;
        lines.push(line(edge, fine));
    }
    let mut out = Mesh::default();
    let mut colors = Vec::new();
    let mut missing = 0;
    for face in &body.faces {
        job.check()?;
        let loops: Vec<Vec<V3>> =
            face.loops.iter().map(|edges| joined(edges, &lines, size)).collect();
        // Its edges say which skin of the surface it is.
        let inside = (face.surface.with_skin_at(loops.iter().flatten().copied()))
            .map(|surface| Face { surface, ..face.clone() });
        let face = inside.as_ref().unwrap_or(face);
        let piece = Layout { face, fine, size, job }.triangles(loops)?;
        let Some(piece) = piece.filter(|piece| !piece.triangles.is_empty()) else {
            missing += 1;
            continue;
        };
        let start = out.positions.len() as u32;
        for (point, normal) in piece.points {
            out.positions.push(point.map(|value| value as f32));
            out.normals.push(normal.map(|value| value as f32));
        }
        colors.resize(out.triangles(), None);
        colors.extend(piece.triangles.iter().map(|_| face.color));
        out.indices.extend(piece.triangles.iter().flatten().map(|corner| start + corner));
        job.limits.check_triangles(before + out.triangles())?;
        job.limits.check_vertices(out.positions.len())?;
    }
    if colors.iter().any(Option::is_some) {
        out.triangle_colors =
            colors.into_iter().map(|color| color.unwrap_or(Color::NONE)).collect();
    }
    Ok((out, missing))
}

/// How large a body is, from its corners and its curves' middles.
fn size(body: &Body) -> f64 {
    let (mut low, mut high) = ([f64::INFINITY; 3], [f64::NEG_INFINITY; 3]);
    let mut see = |point: V3| {
        for axis in 0..3 {
            if point[axis].is_finite() {
                low[axis] = low[axis].min(point[axis]);
                high[axis] = high[axis].max(point[axis]);
            }
        }
    };
    for edge in &body.edges {
        let [a, b] = edge.range;
        for step in 0..=4 {
            see(edge.curve.point(a + (b - a) * f64::from(step) / 4.0));
        }
    }
    for face in &body.faces {
        for edges in &face.loops {
            if let Loop::Points(points) = edges {
                points.iter().for_each(|point| see(*point));
            }
        }
        let [[u0, u1], [v0, v1]] = face.window.unwrap_or_else(|| face.surface.domain());
        if face.loops.is_empty() && [u0, u1, v0, v1].iter().all(|value| value.is_finite()) {
            for step in 0..=4 {
                let part = f64::from(step) / 4.0;
                see(face.surface.point(u0 + (u1 - u0) * part, (v0 + v1) / 2.0));
                see(face.surface.point((u0 + u1) / 2.0, v0 + (v1 - v0) * part));
            }
        }
    }
    let mean = (0..3).map(|axis| (high[axis] - low[axis]).max(0.0)).sum::<f64>() / 3.0;
    if mean.is_finite() && mean > 0.0 { mean } else { 1.0 }
}

/// An edge's points, both ends with them.
fn line(edge: &Edge, fine: f64) -> Vec<V3> {
    let [from, to] = edge.range;
    let mut points = match &edge.curve {
        curve if curve.is_straight() || from == to => vec![curve.point(from), curve.point(to)],
        Curve::Circle { r, .. } => {
            let step = (2.0 * (1.0 - fine / r.max(fine)).acos()).clamp(0.02, ANGLE);
            let steps = ((to - from).abs() / step - 1e-6).ceil().clamp(2.0, 400.0) as usize;
            (0..=steps)
                .map(|at| edge.curve.point(from + (to - from) * at as f64 / steps as f64))
                .collect()
        }
        curve => bent(curve, from, to, fine),
    };
    if let Some([start, end]) = edge.ends {
        let last = points.len() - 1;
        points[0] = start;
        points[last] = end;
    }
    points
}

/// Any curve's points: at its breaks, and between them where it turns.
fn bent(curve: &Curve, from: f64, to: f64, fine: f64) -> Vec<V3> {
    let (low, high) = (from.min(to), from.max(to));
    let round = curve.period().unwrap_or(0.0);
    let breaks = curve.breaks();
    let mut stops: Vec<f64> = vec![low, high];
    let turns = if round > 0.0 { -2..=2 } else { 0..=0 };
    for turn in turns {
        let inside = |t: &f64| *t > low + 1e-9 * (high - low) && *t < high - 1e-9 * (high - low);
        stops.extend(breaks.iter().map(|t| t + f64::from(turn) * round).filter(inside));
    }
    let mut stops = super::geom::in_order(stops);
    if stops.len() < 3 {
        stops.insert(1, (low + high) / 2.0);
    }
    let mut out = vec![curve.at(low).0];
    for pair in stops.windows(2) {
        let (a, b) = (curve.at(pair[0]), curve.at(pair[1]));
        between(curve, (pair[0], a), (pair[1], b), fine, 0, &mut out);
    }
    if from > to {
        out.reverse();
    }
    out
}

type At = (f64, (V3, V3));

fn between(curve: &Curve, a: At, b: At, fine: f64, depth: usize, out: &mut Vec<V3>) {
    if depth < 10 && out.len() < EDGE_POINTS {
        let middle = (a.0 + b.0) / 2.0;
        let at = curve.at(middle);
        let chord = distance(a.1.0, b.1.0);
        let off = distance(at.0, mix(a.1.0, b.1.0, 0.5));
        let turn = match (unit(a.1.1), unit(b.1.1)) {
            (Some(a), Some(b)) => dot(a, b).clamp(-1.0, 1.0).acos(),
            _ => 0.0,
        };
        // A turn of nothing much is only a corner's roundness.
        if off > fine || turn > ANGLE && chord > fine * 0.2 {
            between(curve, a, (middle, at), fine, depth + 1, out);
            between(curve, (middle, at), b, fine, depth + 1, out);
            return;
        }
    }
    out.push(b.1.0);
}

/// A loop's edges end to end, its first point not said twice.
fn joined(edges: &Loop, lines: &[Vec<V3>], size: f64) -> Vec<V3> {
    let mut out: Vec<V3> = Vec::new();
    match edges {
        Loop::Points(points) => out.clone_from(points),
        Loop::Edges(edges) => {
            let near = size * 1e-4;
            let count = edges.len();
            for (number, (edge, along)) in edges.iter().enumerate() {
                let Some(line) = lines.get(*edge) else { continue };
                let (first, last) = (line[0], line[line.len() - 1]);
                let mut along = *along;
                // A file that has an edge the wrong way round.
                if let Some(end) = out.last().filter(|_| count > 1) {
                    let (start, stop) = if along { (first, last) } else { (last, first) };
                    if distance(*end, start) > near && distance(*end, stop) <= near {
                        along = !along;
                    }
                } else if count > 1 {
                    // The first: right where the second goes on from it.
                    let next = lines.get(edges[1].0).filter(|next| next.len() > 1);
                    if let Some(next) = next {
                        let ends = [next[0], next[next.len() - 1]];
                        let meets = |p: V3| ends.iter().any(|end| distance(*end, p) <= near);
                        let (start, stop) = if along { (first, last) } else { (last, first) };
                        if !meets(stop) && meets(start) && number == 0 {
                            along = !along;
                        }
                    }
                }
                let mut add = |point: &V3| {
                    if out.last() != Some(point) {
                        out.push(*point);
                    }
                };
                if along { line.iter().for_each(&mut add) } else { line.iter().rev().for_each(add) }
            }
        }
    }
    while out.len() > 1 && out.first() == out.last() {
        out.pop();
    }
    out
}

/// A face's triangles, its points with the surface's own normals.
struct Piece {
    points: Vec<(V3, V3)>,
    triangles: Vec<[u32; 3]>,
}

/// A point of a loop laid out: its parameters, and the point itself.
#[derive(Debug, Clone, Copy)]
struct Laid {
    uv: [f64; 2],
    point: V3,
}

impl Laid {
    fn moved(mut self, axis: usize, by: f64) -> Self {
        self.uv[axis] += by;
        self
    }
}

struct Layout<'a> {
    face: &'a Face,
    fine: f64,
    size: f64,
    job: &'a Job<'a>,
}

fn area(points: &[Laid]) -> f64 {
    let mut sum = 0.0;
    for (at, a) in points.iter().enumerate() {
        let b = points[(at + 1) % points.len()];
        sum += a.uv[0] * b.uv[1] - b.uv[0] * a.uv[1];
    }
    sum / 2.0
}

/// Whether a ray from `at` crosses the loop an odd number of times.
fn is_in(points: &[Laid], [x, y]: [f64; 2]) -> bool {
    let mut inside = false;
    let mut last = points[points.len() - 1].uv;
    for point in points {
        let here = point.uv;
        if (here[1] > y) != (last[1] > y)
            && x < (last[0] - here[0]) * (y - here[1]) / (last[1] - here[1]) + here[0]
        {
            inside = !inside;
        }
        last = here;
    }
    inside
}

fn extent(points: &[Laid], axis: usize) -> [f64; 2] {
    points.iter().fold([f64::INFINITY, f64::NEG_INFINITY], |[low, high], point| {
        [low.min(point.uv[axis]), high.max(point.uv[axis])]
    })
}

fn mean(points: &[Laid], axis: usize) -> f64 {
    points.iter().map(|point| point.uv[axis]).sum::<f64>() / points.len().max(1) as f64
}

impl Layout<'_> {
    fn triangles(&self, loops: Vec<Vec<V3>>) -> Result<Option<Piece>> {
        let loops: Vec<Vec<V3>> = loops.into_iter().filter(|points| !points.is_empty()).collect();
        let laid = match self.face.window {
            Some(_) => {
                let (periods, poles) = (self.face.surface.periods(), self.face.surface.poles());
                let holes = loops.iter().filter_map(|points| {
                    let (laid, turns) = self.unrolled(points, periods, &poles, 1.0)?;
                    (turns == [0, 0] && laid.len() > 2).then_some(laid)
                });
                self.all_but(holes.collect(), periods, &poles)
            }
            None => self.lay_out(&loops),
        };
        let piece = match laid {
            Some(outline) if !outline.is_empty() => {
                // An outline beside its surface: no finer than it is far.
                let miss = outline.iter().flatten().map(|laid| {
                    distance(self.face.surface.point(laid.uv[0], laid.uv[1]), laid.point)
                });
                let miss = miss.fold(0.0, f64::max);
                Self { fine: self.fine.max(miss * 1.5), ..*self }.cut(outline)?
            }
            _ => None,
        };
        if piece.as_ref().is_some_and(|piece| !piece.triangles.is_empty()) {
            return Ok(piece);
        }
        self.as_plane(&loops)
    }

    /// A face that can't be laid out on its surface and is nearly flat all
    /// the same.
    fn as_plane(&self, loops: &[Vec<V3>]) -> Result<Option<Piece>> {
        let Some(outer) = loops.iter().max_by_key(|points| points.len()) else { return Ok(None) };
        let mut normal = [0.0; 3];
        for (at, a) in outer.iter().enumerate() {
            let turn = cross(sub(*a, outer[0]), sub(outer[(at + 1) % outer.len()], outer[0]));
            normal = super::geom::add(normal, turn);
        }
        let Some(normal) = unit(normal) else { return Ok(None) };
        let flat = |point: &V3| dot(sub(*point, outer[0]), normal).abs() <= self.fine * 5.0;
        if !loops.iter().flatten().all(flat) {
            return Ok(None);
        }
        let surface = Surface::Plane(super::geom::Frame::new(outer[0], normal, None));
        let face = Face { surface, same: true, loops: Vec::new(), window: None, color: None };
        let layout = Layout { face: &face, ..*self };
        let outline: Vec<Vec<Laid>> = loops.iter().map(|points| layout.flat(points)).collect();
        layout.cut(outline)
    }

    fn flat(&self, points: &[V3]) -> Vec<Laid> {
        points
            .iter()
            .map(|point| Laid { uv: self.face.surface.nearest(*point, None, 0.0).0, point: *point })
            .collect()
    }

    /// The loops as polygons in the surface's parameters: what an odd number
    /// of them hold is the face.
    fn lay_out(&self, loops: &[Vec<V3>]) -> Option<Vec<Vec<Laid>>> {
        let surface = &self.face.surface;
        if matches!(surface, Surface::Plane(_)) {
            return Some(loops.iter().map(|points| self.flat(points)).collect());
        }
        let periods = surface.periods();
        let poles = surface.poles();
        let sense = if self.face.same { 1.0 } else { -1.0 };
        let mut whole: Vec<Vec<Laid>> = Vec::new();
        let mut wound: Vec<(usize, i32, Vec<Laid>)> = Vec::new();
        for points in loops {
            let Some((laid, turns)) = self.unrolled(points, periods, &poles, sense) else {
                continue;
            };
            match turns {
                [0, 0] => whole.push(laid),
                [turn, 0] => wound.push((0, turn, laid)),
                [0, turn] => wound.push((1, turn, laid)),
                _ => return None,
            }
        }
        if !wound.is_empty() {
            return self.bands(wound, whole, periods, &poles, sense);
        }
        whole.retain(|points| points.len() > 2);
        let largest = whole
            .iter()
            .enumerate()
            .max_by(|a, b| area(a.1).abs().total_cmp(&area(b.1).abs()))
            .map(|(at, _)| at);
        let closed = self.is_closed(periods, &poles);
        // A loop with the whole of a seam in it is no hole, whichever way
        // round a file has it.
        let has_seam = |points: &[Laid]| {
            (0..2).any(|axis| {
                let [low, high] = extent(points, axis);
                periods[axis].is_some_and(|period| high - low > period * (1.0 - 1e-6))
            })
        };
        match largest {
            Some(largest)
                if !closed || area(&whole[largest]) * sense > 0.0 || has_seam(&whole[largest]) =>
            {
                let outer = whole.swap_remove(largest);
                let mut out: Vec<Vec<Laid>> =
                    whole.into_iter().map(|points| brought_into(points, &outer, periods)).collect();
                out.push(outer);
                Some(out)
            }
            // What is left of a ball or a ring with holes in it; or all of it.
            _ if closed || largest.is_none() => self.all_but(whole, periods, &poles),
            _ => None,
        }
    }

    /// Whether the surface has no side to go over.
    fn is_closed(&self, periods: [Option<f64>; 2], poles: &[Pole]) -> bool {
        // A ring thicker than it is wide goes through itself: nobody means
        // all of it but a hole.
        !self.face.surface.goes_through_itself()
            && (0..2).all(|axis| {
                periods[axis].is_some()
                    || poles.iter().filter(|pole| pole.free != axis).count() == 2
            })
    }

    /// A loop's points in parameters that go on from one another, past where
    /// they start again, and how many rounds the loop makes.
    fn unrolled(
        &self,
        points: &[V3],
        periods: [Option<f64>; 2],
        poles: &[Pole],
        sense: f64,
    ) -> Option<(Vec<Laid>, [i32; 2])> {
        let near = (self.fine * 0.01).max(1e-9);
        let pole_at = |point: V3| poles.iter().find(|pole| distance(pole.point, point) <= near);
        let start = points.iter().position(|point| pole_at(*point).is_none())?;
        let mut hint = None;
        // Each point's own, and the pole it is at.
        let laid: Vec<(Laid, Option<&Pole>)> = (0..points.len())
            .map(|at| {
                let point = points[(start + at) % points.len()];
                if let Some(pole) = pole_at(point) {
                    return (Laid { uv: [0.0; 2], point }, Some(pole));
                }
                let (uv, _) = self.face.surface.nearest(point, hint, self.fine * 0.1);
                hint = Some(uv);
                (Laid { uv, point }, None)
            })
            .collect();
        let passes = laid.iter().filter(|(_, pole)| pole.is_some()).count().min(4) as u32;
        // Past a pole the short way or either way round may be meant: the
        // one that has the face on its left.
        let mut best: Option<(Vec<Laid>, [i32; 2])> = None;
        for ways in 0..3u32.pow(passes) {
            self.job.check().ok()?;
            let (out, turns) = unroll(&laid, periods, ways);
            if passes == 0 {
                return Some((out, turns));
            }
            let size = area(&out) * sense;
            // There and back along one line holds nothing.
            let wide = (0..2).map(|axis| extent(&out, axis)).map(|[low, high]| high - low);
            let least = wide.fold(0.0, f64::max).powi(2) * 1e-9;
            let good = turns == [0, 0] && size > least;
            let better = match &best {
                None => true,
                Some((known, known_turns)) => {
                    let known_size = area(known) * sense;
                    let known_good = *known_turns == [0, 0] && known_size > least;
                    good && (!known_good || size < known_size)
                }
            };
            if better {
                best = Some((out, turns));
            }
        }
        best
    }

    /// Faces that go round their surface: a cylinder's side, between two
    /// loops that each go round it. Each pair is cut open along a line.
    fn bands(
        &self,
        wound: Vec<(usize, i32, Vec<Laid>)>,
        whole: Vec<Vec<Laid>>,
        periods: [Option<f64>; 2],
        poles: &[Pole],
        sense: f64,
    ) -> Option<Vec<Vec<Laid>>> {
        let axis = wound[0].0;
        let other = 1 - axis;
        let period = periods[axis]?;
        if wound.iter().any(|(own, turn, _)| *own != axis || turn.abs() != 1) {
            return None;
        }
        // Whether the face is on the side the other parameter grows to.
        let side = if axis == 0 { sense } else { -sense };
        let mut rims: Vec<(bool, Vec<Laid>)> = wound
            .into_iter()
            .map(|(_, turn, mut points)| {
                if turn < 0 {
                    points.reverse();
                }
                (f64::from(turn) * side > 0.0, points)
            })
            .collect();
        rims.sort_by(|a, b| mean(&a.1, other).total_cmp(&mean(&b.1, other)));
        let mut pairs: Vec<(Vec<Laid>, Vec<Laid>)> = Vec::new();
        if rims.len() == 1 {
            let (is_below, rim) = rims.pop()?;
            let level = mean(&rim, other);
            let ends: Vec<&Pole> = poles.iter().filter(|pole| pole.free == axis).collect();
            let beyond = |pole: &&&Pole| (pole.at > level) == is_below;
            let pole = ends.iter().find(beyond).or(ends.first())?;
            let start = rim[0].uv[axis];
            let tip = Laid { uv: pair(axis, start, pole.at), point: pole.point };
            pairs.push(if pole.at > level { (rim, vec![tip]) } else { (vec![tip], rim) });
        } else {
            if periods[other].is_some() && rims.len() == 2 && !rims[0].0 && rims[1].0 {
                // On a ring: from the upper one on, round to the lower.
                let round = periods[other].unwrap_or_default();
                let lower = rims.remove(0);
                let lifted = lower.1.into_iter().map(|point| point.moved(other, round)).collect();
                rims.push((lower.0, lifted));
            }
            let mut rims = rims.into_iter().map(|(_, points)| points);
            while let (Some(below), Some(above)) = (rims.next(), rims.next()) {
                pairs.push((below, above));
            }
        }
        let mut out = Vec::new();
        for (below, above) in pairs {
            out.push(self.opened(below, above, &whole, axis, period));
        }
        for points in whole {
            // A hole where the cut is stands on both sides of it.
            for turn in -2..=2 {
                let moved: Vec<Laid> = points
                    .iter()
                    .map(|point| point.moved(axis, f64::from(turn) * period))
                    .collect();
                let [low, high] = extent(&moved, axis);
                let [from, to] = extent(&out[0], axis);
                if high > from + 1e-9 * period && low < to - 1e-9 * period {
                    out.push(brought_level(moved, &out[0], other, periods[other]));
                }
            }
        }
        Some(out)
    }

    /// The band between two rims, both along `axis`, as one polygon.
    fn opened(
        &self,
        mut below: Vec<Laid>,
        mut above: Vec<Laid>,
        holes: &[Vec<Laid>],
        axis: usize,
        period: f64,
    ) -> Vec<Laid> {
        // Cut where no hole is.
        let clear = |point: &Laid| {
            !holes.iter().any(|hole| {
                let [low, high] = extent(hole, axis);
                (point.uv[axis] - low).rem_euclid(period) <= high - low
            })
        };
        let turned = |points: &mut Vec<Laid>, first: usize| {
            for point in &mut points[..first] {
                point.uv[axis] += period;
            }
            points.rotate_left(first);
        };
        if below.len() > 1 {
            let first = below.iter().position(clear).unwrap_or(0);
            turned(&mut below, first);
            if above.len() == 1 {
                above[0].uv[axis] = below[0].uv[axis];
            }
        } else if above.len() > 1 {
            let first = above.iter().position(clear).unwrap_or(0);
            turned(&mut above, first);
            below[0].uv[axis] = above[0].uv[axis];
        }
        let from = below[0].uv[axis];
        if above.len() > 1 {
            let off = |point: &Laid| {
                let away = (point.uv[axis] - from).rem_euclid(period);
                away.min(period - away)
            };
            let first = (0..above.len())
                .min_by(|a, b| off(&above[*a]).total_cmp(&off(&above[*b])))
                .unwrap_or(0);
            turned(&mut above, first);
            let by = ((from - above[0].uv[axis]) / period).round() * period;
            above.iter_mut().for_each(|point| point.uv[axis] += by);
        }
        let seam = self.seam(below[0], above[0]);
        let mut out = below.clone();
        out.push(below[0].moved(axis, period));
        out.extend(seam.iter().map(|point| point.moved(axis, period)));
        out.push(above[0].moved(axis, period));
        out.extend(above.iter().rev());
        out.extend(seam.iter().rev());
        out.dedup_by(|a, b| a.uv == b.uv);
        out
    }

    /// The points between two others along the straight line of their
    /// parameters.
    fn seam(&self, a: Laid, b: Laid) -> Vec<Laid> {
        let place = |part: f64| {
            let uv = [0, 1].map(|axis| a.uv[axis] + (b.uv[axis] - a.uv[axis]) * part);
            Laid { uv, point: self.face.surface.point(uv[0], uv[1]) }
        };
        let mut steps = 1;
        while steps < 64 {
            let off = (0..steps).any(|at| {
                let [from, middle, to] =
                    [0.0, 0.5, 1.0].map(|part| place((at as f64 + part) / steps as f64).point);
                let chord = distance(from, to);
                let away = distance(middle, mix(from, to, 0.5));
                away > self.fine || away > chord * ANGLE / 8.0 && chord > self.fine * 0.2
            });
            if !off {
                break;
            }
            steps *= 2;
        }
        (1..steps).map(|at| place(at as f64 / steps as f64)).collect()
    }

    /// The whole surface, but for `holes`.
    fn all_but(
        &self,
        holes: Vec<Vec<Laid>>,
        periods: [Option<f64>; 2],
        poles: &[Pole],
    ) -> Option<Vec<Vec<Laid>>> {
        let surface = &self.face.surface;
        let mut domain = self.face.window.unwrap_or_else(|| surface.domain());
        if domain.iter().flatten().any(|end| !end.is_finite()) {
            return None;
        }
        for axis in 0..2 {
            // Begun where it is farthest from the first hole's middle.
            if self.face.window.is_none()
                && let (Some(period), Some(hole)) = (periods[axis], holes.first())
            {
                let [low, high] = extent(hole, axis);
                let start = (low + high) / 2.0 - period / 2.0;
                domain[axis] = [start, start + period];
            }
        }
        let [[u0, u1], [v0, v1]] = domain;
        let corner = |u: f64, v: f64| {
            let pole = poles.iter().find(|pole| {
                let own = if pole.free == 0 { v } else { u };
                own == pole.at
            });
            let point = pole.map_or_else(|| surface.point(u, v), |pole| pole.point);
            Laid { uv: [u, v], point }
        };
        let corners = [corner(u0, v0), corner(u1, v0), corner(u1, v1), corner(u0, v1)];
        let mut rim = Vec::new();
        for at in 0..4 {
            rim.push(corners[at]);
            let mut side = self.seam(corners[at], corners[(at + 1) % 4]);
            // Both sides of a seam have its very points.
            let across = 1 - at % 2;
            let width = domain[across][1] - domain[across][0];
            let is_seam =
                periods[across].is_some_and(|period| (width - period).abs() < 1e-9 * period);
            if at >= 2 && is_seam {
                let twin = self.seam(corners[at - 2], corners[at - 1]);
                for (own, twin) in side.iter_mut().rev().zip(&twin) {
                    own.point = twin.point;
                }
            }
            rim.extend(side);
        }
        let mut out: Vec<Vec<Laid>> =
            holes.into_iter().map(|points| brought_into(points, &rim, periods)).collect();
        out.push(rim);
        Some(out)
    }

    /// The polygons' inside as triangles.
    fn cut(&self, outline: Vec<Vec<Laid>>) -> Result<Option<Piece>> {
        // Where loops cross, a rounded crossing can break what spade asserts
        // of its triangles, in a release build too. One face is missing then,
        // not the model.
        let triangulated = AssertUnwindSafe(|| self.triangulated(outline));
        std::panic::catch_unwind(triangulated).unwrap_or(Ok(None))
    }

    fn triangulated(&self, mut outline: Vec<Vec<Laid>>) -> Result<Option<Piece>> {
        let surface = &self.face.surface;
        evened(&mut outline);
        let outline = &outline[..];
        let scale = self.scale(outline);
        let mut net = Net {
            cut: ConstrainedDelaunayTriangulation::new(),
            points: Vec::new(),
            scale,
            outline,
        };
        for points in outline {
            let handles: Option<Vec<FixedVertexHandle>> =
                self.with_pole_rows(points).iter().map(|point| net.add(*point)).collect();
            let Some(handles) = handles else { return Ok(None) };
            for (at, from) in handles.iter().enumerate() {
                self.job.every(at)?;
                let to = handles[(at + 1) % handles.len()];
                net.join(*from, to, surface);
            }
        }
        if net.cut.num_inner_faces() == 0 {
            return Ok(None);
        }
        if !surface.is_flat() {
            self.seed(&mut net);
            for _ in 0..12 {
                self.job.check()?;
                if !self.refine(&mut net)? {
                    break;
                }
            }
        }
        let inside = net.inside();
        let mut points = Vec::with_capacity(net.points.len());
        for laid in &net.points {
            let normal = surface.normal(laid.uv[0], laid.uv[1]).unwrap_or_default();
            points.push((
                laid.point,
                if self.face.same { normal } else { normal.map(|value| -value) },
            ));
        }
        let mut triangles = Vec::new();
        for (triangle, is_inside) in net.cut.inner_faces().zip(&inside) {
            if !is_inside {
                continue;
            }
            let mut corners = triangle.vertices().map(|vertex| vertex.data().number);
            let places = corners.map(|corner| points[corner as usize].0);
            // A pole's row is one point: its triangles there are none.
            if places[0] == places[1] || places[1] == places[2] || places[2] == places[0] {
                continue;
            }
            if !self.face.same {
                corners.swap(1, 2);
            }
            triangles.push(corners);
        }
        Ok(Some(Piece { points, triangles }))
    }

    /// How long a step of each parameter is in space, about: the triangles
    /// are to be even there.
    fn scale(&self, outline: &[Vec<Laid>]) -> [f64; 2] {
        let mut sums = [0.0f64; 2];
        let all: usize = outline.iter().map(Vec::len).sum();
        let skip = all / 40 + 1;
        for laid in outline.iter().flatten().step_by(skip) {
            let (_, du, dv) = self.face.surface.at(laid.uv[0], laid.uv[1]);
            sums[0] += length(du);
            sums[1] += length(dv);
        }
        let scale = sums.map(|sum| sum / (all.div_ceil(skip)) as f64);
        // One that never moves says nothing: as the other, then.
        let largest = scale[0].max(scale[1]);
        let mut scale =
            scale.map(|own| if own.is_finite() && own > largest * 1e-9 { own } else { 1.0 });
        if self.face.surface.is_straight_along_v() {
            // A line along v is free, however long: all of v is no more than
            // a step of u, so lines go that way.
            let far = [0, 1].map(|axis| {
                let ends = outline.iter().map(|points| extent(points, axis));
                let low = ends.clone().fold(f64::INFINITY, |low, own| low.min(own[0]));
                ends.fold(f64::NEG_INFINITY, |high, own| high.max(own[1])) - low
            });
            let step = far[0] * scale[0] / all as f64;
            if step > 0.0 && far[1] > 0.0 {
                scale[1] = scale[1].min(step / far[1]);
            }
        }
        scale
    }

    /// Points along a pole's side of the polygon, where the triangles beside
    /// it fan out.
    fn with_pole_rows(&self, points: &[Laid]) -> Vec<Laid> {
        let mut out = Vec::with_capacity(points.len());
        for (at, a) in points.iter().enumerate() {
            let b = points[(at + 1) % points.len()];
            out.push(*a);
            for axis in 0..2 {
                let far = (b.uv[axis] - a.uv[axis]).abs();
                if a.point == b.point && a.uv[1 - axis] == b.uv[1 - axis] && far > 0.0 {
                    let round = match self.face.surface.periods()[axis] {
                        Some(period) => far / period * TAU,
                        None => 1.0,
                    };
                    let steps = (round / ANGLE).ceil().clamp(1.0, 64.0);
                    out.extend((1..steps as usize).map(|step| {
                        a.moved(axis, (b.uv[axis] - a.uv[axis]) * step as f64 / steps)
                    }));
                }
            }
        }
        out
    }

    /// A first grid of points inside, where the surface bends both ways.
    fn seed(&self, net: &mut Net) {
        let surface = &self.face.surface;
        let periods = surface.periods();
        let mut lines = surface.grid(ANGLE, self.fine);
        for axis in 0..2 {
            let [low, high] = net
                .outline
                .iter()
                .map(|points| extent(points, axis))
                .fold([f64::INFINITY, f64::NEG_INFINITY], |all, own| {
                    [all[0].min(own[0]), all[1].max(own[1])]
                });
            if let Some(period) = periods[axis] {
                let own = std::mem::take(&mut lines[axis]);
                for turn in -3..=3 {
                    lines[axis].extend(own.iter().map(|value| value + f64::from(turn) * period));
                }
                lines[axis] = super::geom::in_order(std::mem::take(&mut lines[axis]));
            }
            let margin = (high - low) * 0.02;
            lines[axis].retain(|value| *value > low + margin && *value < high - margin);
            let skip = lines[axis].len().div_ceil(128).max(1);
            lines[axis] = lines[axis].iter().copied().step_by(skip).collect();
        }
        for u in &lines[0] {
            for v in &lines[1] {
                if net.is_inside([*u, *v]) {
                    net.add(Laid { uv: [*u, *v], point: surface.point(*u, *v) });
                }
            }
        }
    }

    /// How far `flat` is off the surface, which is at `uv` there. Along the
    /// surface is no error: near an axis, equal steps of the parameters are
    /// far from equal in space.
    fn off(&self, uv: [f64; 2], flat: V3) -> f64 {
        let surface = &self.face.surface;
        let apart = sub(surface.point(uv[0], uv[1]), flat);
        let all = length(apart);
        if all <= self.fine {
            return all;
        }
        surface.normal(uv[0], uv[1]).map_or(all, |normal| dot(apart, normal).abs())
    }

    /// One round: a point in the middle of every line the surface leaves.
    /// False when there was none.
    fn refine(&self, net: &mut Net) -> Result<bool> {
        let surface = &self.face.surface;
        let inside = net.inside();
        let mut new: Vec<[f64; 2]> = Vec::new();
        let mut normals: HashMap<u32, Option<V3>> = HashMap::new();
        for (number, (triangle, is_inside)) in net.cut.inner_faces().zip(&inside).enumerate() {
            self.job.every(number)?;
            if !is_inside {
                continue;
            }
            for edge in triangle.adjacent_edges() {
                // Each line once: from its larger end.
                let ends = [edge.from(), edge.to()].map(|end| end.data().number);
                if edge.is_constraint_edge() || ends[0] < ends[1] {
                    continue;
                }
                let [a, b] = ends.map(|end| net.points[end as usize]);
                let middle = [0, 1].map(|axis| (a.uv[axis] + b.uv[axis]) / 2.0);
                let chord = distance(a.point, b.point);
                if chord < self.fine * 0.2 && chord < self.size * 1e-5 {
                    continue;
                }
                let away = self.off(middle, mix(a.point, b.point, 0.5));
                let mut turn = || {
                    let [a, b] = ends.map(|end| {
                        *normals.entry(end).or_insert_with(|| {
                            let uv = net.points[end as usize].uv;
                            surface.normal(uv[0], uv[1])
                        })
                    });
                    a.zip(b).map_or(0.0, |(a, b)| dot(a, b).clamp(-1.0, 1.0).acos())
                };
                if away > self.fine || chord > self.fine * 2.0 && turn() > ANGLE * 1.2 {
                    new.push(middle);
                }
            }
            // A bulge between lines that are straight.
            let corners =
                triangle.vertices().map(|corner| net.points[corner.data().number as usize]);
            let middle =
                [0, 1].map(|axis| corners.iter().map(|corner| corner.uv[axis]).sum::<f64>() / 3.0);
            let flat = [0, 1, 2]
                .map(|axis| corners.iter().map(|corner| corner.point[axis]).sum::<f64>() / 3.0);
            if self.off(middle, flat) > self.fine * 1.5 {
                new.push(middle);
            }
        }
        let room = FACE_POINTS.saturating_sub(net.points.len());
        new.truncate(room);
        let mut any = false;
        for uv in new {
            let before = net.points.len();
            net.add(Laid { uv, point: surface.point(uv[0], uv[1]) });
            any |= net.points.len() > before;
        }
        Ok(any)
    }
}

/// Parameters that are one but for a rounding made one: a rim whose points
/// are a hair above and below one another isn't a straight line.
fn evened(outline: &mut [Vec<Laid>]) {
    for axis in 0..2 {
        let mut all: Vec<f64> = outline.iter().flatten().map(|laid| laid.uv[axis]).collect();
        all.sort_by(f64::total_cmp);
        let (Some(first), Some(last)) = (all.first(), all.last()) else { return };
        let near = (last - first) * 1e-9;
        // The first of each group stands for it.
        let mut kept: Vec<f64> = Vec::new();
        let mut before = f64::NEG_INFINITY;
        for value in all {
            if value - before > near {
                kept.push(value);
            }
            before = value;
        }
        for laid in outline.iter_mut().flatten() {
            let above = kept.partition_point(|value| *value <= laid.uv[axis]);
            if let Some(value) = above.checked_sub(1).and_then(|at| kept.get(at)) {
                laid.uv[axis] = *value;
            }
        }
    }
}

fn pair(axis: usize, own: f64, other: f64) -> [f64; 2] {
    if axis == 0 { [own, other] } else { [other, own] }
}

/// `points` moved whole rounds to where `outer` is.
fn brought_into(points: Vec<Laid>, outer: &[Laid], periods: [Option<f64>; 2]) -> Vec<Laid> {
    let mut points = points;
    for axis in 0..2 {
        if let Some(period) = periods[axis] {
            // Any of the rounds that has it inside; else the nearest.
            let [low, high] = extent(outer, axis);
            let own = extent(&points, axis);
            let to_middle = ((low + high - own[0] - own[1]) / 2.0 / period).round();
            let best =
                [0.0, -1.0, 1.0].into_iter().map(|turn| (to_middle + turn) * period).find(|by| {
                    let first = points[0].moved(axis, *by).uv;
                    own[0] + by >= low - 1e-9 * period
                        && own[1] + by <= high + 1e-9 * period
                        && is_in(outer, first)
                });
            let by = best.unwrap_or(to_middle * period);
            points.iter_mut().for_each(|point| point.uv[axis] += by);
        }
    }
    points
}

fn brought_level(points: Vec<Laid>, band: &[Laid], axis: usize, period: Option<f64>) -> Vec<Laid> {
    let Some(period) = period else { return points };
    let by = ((mean(band, axis) - mean(&points, axis)) / period).round() * period;
    points.into_iter().map(|point| point.moved(axis, by)).collect()
}

/// The loop's parameters going on from one another. `ways` has a bit for each
/// pole passed: the far way round it.
fn unroll(
    laid: &[(Laid, Option<&Pole>)],
    periods: [Option<f64>; 2],
    ways: u32,
) -> (Vec<Laid>, [i32; 2]) {
    let first = laid[0].0;
    let mut out = vec![first];
    let mut last = first.uv;
    let mut passed = 0u32;
    let mut waiting: Option<(&Pole, V3)> = None;
    let mut turns = [0; 2];
    for step in 1..=laid.len() {
        let closing = step == laid.len();
        let (mut here, pole) = laid[step % laid.len()];
        if let (Some(pole), false) = (pole, closing) {
            // Its free parameter as it was on the way in; on the way out it
            // is said again as the next point has it.
            let mut uv = last;
            uv[1 - pole.free] = pole.at;
            if waiting.is_none() {
                out.push(Laid { uv, point: here.point });
            }
            last = uv;
            waiting = Some((pole, here.point));
            continue;
        }
        for axis in 0..2 {
            if let Some(period) = periods[axis] {
                let mut away = here.uv[axis] - last[axis];
                away -= (away / period).round() * period;
                if let Some((pole, _)) = waiting
                    && pole.free == axis
                {
                    let round = [0.0, period, -period][(ways / 3u32.pow(passed) % 3) as usize];
                    if (away + round).abs() < period * (1.0 + 1e-6) {
                        away += round;
                    }
                    passed += 1;
                }
                here.uv[axis] = last[axis] + away;
            }
        }
        if let Some((pole, point)) = waiting.take() {
            let mut uv = here.uv;
            uv[1 - pole.free] = pole.at;
            out.push(Laid { uv, point });
        }
        if closing {
            for axis in 0..2 {
                if let Some(period) = periods[axis] {
                    turns[axis] = ((here.uv[axis] - first.uv[axis]) / period).round() as i32;
                }
            }
        } else {
            last = here.uv;
            out.push(here);
        }
    }
    (out, turns)
}

struct Node {
    at: Point2<f64>,
    number: u32,
}

impl HasPosition for Node {
    type Scalar = f64;

    fn position(&self) -> Point2<f64> {
        self.at
    }
}

/// A face's triangles in the making.
struct Net<'a> {
    cut: ConstrainedDelaunayTriangulation<Node>,
    points: Vec<Laid>,
    scale: [f64; 2],
    outline: &'a [Vec<Laid>],
}

impl Net<'_> {
    fn at(&self, uv: [f64; 2]) -> Point2<f64> {
        // Too small a number is refused by the triangulation.
        let kept = |value: f64| if value.abs() < 1e-40 { 0.0 } else { value };
        Point2::new(kept(uv[0] * self.scale[0]), kept(uv[1] * self.scale[1]))
    }

    /// The point's place in the triangulation: another's, where one is there.
    fn add(&mut self, laid: Laid) -> Option<FixedVertexHandle> {
        let number = self.points.len() as u32;
        let before = self.cut.num_vertices();
        let handle = self.cut.insert(Node { at: self.at(laid.uv), number });
        let handle = handle.ok()?;
        if self.cut.num_vertices() > before {
            self.points.push(laid);
        } else {
            // The one that was there keeps its number.
            let known = self.cut.vertex(handle).data().number;
            if known == number {
                self.cut.vertex_data_mut(handle).number = self.known_at(laid);
            }
        }
        Some(handle)
    }

    /// The number of the point already where `laid` is.
    fn known_at(&self, laid: Laid) -> u32 {
        let at = self.at(laid.uv);
        self.points.iter().position(|known| self.at(known.uv) == at).unwrap_or(0) as u32
    }

    fn join(&mut self, from: FixedVertexHandle, to: FixedVertexHandle, surface: &Surface) {
        if from == to {
            return;
        }
        if self.cut.can_add_constraint(from, to) {
            self.cut.add_constraint(from, to);
            return;
        }
        // Loops that cross: a point where they do.
        let points = RefCell::new(std::mem::take(&mut self.points));
        let scale = self.scale;
        self.cut.add_constraint_and_split(from, to, |at| {
            let mut points = points.borrow_mut();
            let uv = [at.x / scale[0], at.y / scale[1]];
            points.push(Laid { uv, point: surface.point(uv[0], uv[1]) });
            Node { at, number: points.len() as u32 - 1 }
        });
        self.points = points.into_inner();
    }

    fn is_inside(&self, uv: [f64; 2]) -> bool {
        self.outline.iter().filter(|points| is_in(points, uv)).count() % 2 == 1
    }

    /// Which triangles are the face's, in the triangulation's order. What no
    /// line of the outline parts is alike.
    fn inside(&self) -> Vec<bool> {
        let count = self.cut.num_all_faces();
        // 0 not seen, 1 out, 2 in.
        let mut state = vec![0u8; count];
        let mut region = Vec::new();
        for start in self.cut.inner_faces() {
            if state[start.index()] != 0 {
                continue;
            }
            region.clear();
            region.push(start.fix());
            state[start.index()] = 1;
            let mut at = 0;
            let mut largest = (0.0, [0.0; 2]);
            while at < region.len() {
                let triangle = self.cut.face(region[at]);
                at += 1;
                let size = triangle.area();
                if size > largest.0 {
                    let middle = triangle.center();
                    largest = (size, [middle.x / self.scale[0], middle.y / self.scale[1]]);
                }
                for edge in triangle.adjacent_edges() {
                    if edge.is_constraint_edge() {
                        continue;
                    }
                    if let Some(next) = edge.rev().face().as_inner()
                        && state[next.index()] == 0
                    {
                        state[next.index()] = 1;
                        region.push(next.fix());
                    }
                }
            }
            if self.is_inside(largest.1) {
                for triangle in &region {
                    state[triangle.index()] = 2;
                }
            }
        }
        self.cut.inner_faces().map(|triangle| state[triangle.index()] == 2).collect()
    }
}
