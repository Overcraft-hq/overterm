//! The exact shapes a CAD file is made of: curves and surfaces, a place and a
//! direction on each at a parameter, and the parameter nearest a place.

use std::f64::consts::TAU;
use std::rc::Rc;

use super::nurbs::{Nurbs1, Nurbs2};

pub(super) type V3 = [f64; 3];

pub(super) fn add(a: V3, b: V3) -> V3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

pub(super) fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub(super) fn mul(a: V3, by: f64) -> V3 {
    [a[0] * by, a[1] * by, a[2] * by]
}

pub(super) fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub(super) fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

pub(super) fn length(a: V3) -> f64 {
    dot(a, a).sqrt()
}

pub(super) fn distance(a: V3, b: V3) -> f64 {
    length(sub(a, b))
}

pub(super) fn unit(a: V3) -> Option<V3> {
    let length = length(a);
    (length > 1e-300 && length.is_finite()).then(|| mul(a, 1.0 / length))
}

/// `a` and `b` mixed: `a` at 0, `b` at 1.
pub(super) fn mix(a: V3, b: V3, at: f64) -> V3 {
    add(mul(a, 1.0 - at), mul(b, at))
}

/// A place and three directions square to one another.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Frame {
    pub o: V3,
    pub x: V3,
    pub y: V3,
    pub z: V3,
}

impl Frame {
    pub const WORLD: Self =
        Self { o: [0.0; 3], x: [1.0, 0.0, 0.0], y: [0.0, 1.0, 0.0], z: [0.0, 0.0, 1.0] };

    /// About `z`, turned so that x points as near `x` as it can.
    pub fn new(o: V3, z: V3, x: Option<V3>) -> Self {
        let z = unit(z).unwrap_or([0.0, 0.0, 1.0]);
        let square = |x: V3| {
            unit(sub(x, mul(z, dot(x, z)))).filter(|_| length(cross(x, z)) > 1e-9 * length(x))
        };
        let x = x
            .and_then(square)
            .or_else(|| square([1.0, 0.0, 0.0]))
            .or_else(|| square([0.0, 1.0, 0.0]))
            .unwrap_or([0.0, 0.0, 1.0]);
        Self { o, x, y: cross(z, x), z }
    }

    pub fn point(&self, x: f64, y: f64, z: f64) -> V3 {
        add(self.o, self.direction(x, y, z))
    }

    pub fn direction(&self, x: f64, y: f64, z: f64) -> V3 {
        add(add(mul(self.x, x), mul(self.y, y)), mul(self.z, z))
    }

    /// `p` as this frame sees it.
    pub fn local(&self, p: V3) -> V3 {
        let p = sub(p, self.o);
        [dot(p, self.x), dot(p, self.y), dot(p, self.z)]
    }
}

/// A place on a curve and its derivative there.
pub(super) type OnCurve = (V3, V3);

#[derive(Debug, Clone)]
pub(super) enum Curve {
    Line {
        o: V3,
        d: V3,
    },
    Circle {
        f: Frame,
        r: f64,
    },
    Ellipse {
        f: Frame,
        a: f64,
        b: f64,
    },
    Hyperbola {
        f: Frame,
        a: f64,
        b: f64,
    },
    Parabola {
        f: Frame,
        focal: f64,
    },
    /// One unit of the parameter a side.
    Polyline(Vec<V3>),
    Nurbs(Nurbs1),
    /// A piece of another, from `a` at 0 to `b` at 1.
    Piece {
        of: Rc<Curve>,
        a: f64,
        b: f64,
    },
    /// Pieces one after another, a unit of the parameter each.
    Chain(Vec<Curve>),
    /// Beside another, `by` to the side `about` × its direction.
    Offset {
        of: Rc<Curve>,
        by: f64,
        about: V3,
    },
    /// Moved: the frame's own axes, which may be scaled or mirrored.
    Placed {
        of: Rc<Curve>,
        place: Place,
    },
    /// A curve of parameters, x for u and y for v, on their surface.
    Drawn {
        of: Rc<Curve>,
        on: Rc<Surface>,
    },
}

/// Any straight-line-keeping move: rows of three and the move's own.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Place {
    pub columns: [V3; 3],
    pub o: V3,
}

impl Place {
    pub const NONE: Self =
        Self { columns: [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]], o: [0.0; 3] };

    pub fn direction(&self, v: V3) -> V3 {
        let [x, y, z] = &self.columns;
        add(add(mul(*x, v[0]), mul(*y, v[1])), mul(*z, v[2]))
    }

    pub fn point(&self, p: V3) -> V3 {
        add(self.o, self.direction(p))
    }

    /// `self` after `inner`.
    pub fn after(&self, inner: &Self) -> Self {
        Self { columns: inner.columns.map(|column| self.direction(column)), o: self.point(inner.o) }
    }

    pub fn of(frame: &Frame) -> Self {
        Self { columns: [frame.x, frame.y, frame.z], o: frame.o }
    }

    pub fn inverse(&self) -> Option<Self> {
        let [x, y, z] = self.columns;
        let size = dot(x, cross(y, z));
        if size.abs() < 1e-300 || !size.is_finite() {
            return None;
        }
        let rows = [cross(y, z), cross(z, x), cross(x, y)].map(|row| mul(row, 1.0 / size));
        let columns = [0, 1, 2].map(|at| [rows[0][at], rows[1][at], rows[2][at]]);
        let turned = Self { columns, o: [0.0; 3] };
        Some(Self { o: mul(turned.direction(self.o), -1.0), ..turned })
    }
}

impl Curve {
    pub fn at(&self, t: f64) -> OnCurve {
        match self {
            Self::Line { o, d } => (add(*o, mul(*d, t)), *d),
            Self::Circle { f, r } => {
                let (sin, cos) = t.sin_cos();
                (f.point(r * cos, r * sin, 0.0), f.direction(-r * sin, r * cos, 0.0))
            }
            Self::Ellipse { f, a, b } => {
                let (sin, cos) = t.sin_cos();
                (f.point(a * cos, b * sin, 0.0), f.direction(-a * sin, b * cos, 0.0))
            }
            Self::Hyperbola { f, a, b } => {
                let (sinh, cosh) = (t.sinh(), t.cosh());
                (f.point(a * cosh, b * sinh, 0.0), f.direction(a * sinh, b * cosh, 0.0))
            }
            Self::Parabola { f, focal } => (
                f.point(focal * t * t, 2.0 * focal * t, 0.0),
                f.direction(2.0 * focal * t, 2.0 * focal, 0.0),
            ),
            Self::Polyline(points) => {
                let last = points.len().saturating_sub(2);
                let side = (t.max(0.0) as usize).min(last);
                let (Some(a), Some(b)) = (points.get(side), points.get(side + 1)) else {
                    return (points.first().copied().unwrap_or_default(), [0.0; 3]);
                };
                (mix(*a, *b, (t - side as f64).clamp(0.0, 1.0)), sub(*b, *a))
            }
            Self::Nurbs(nurbs) => nurbs.at(t),
            Self::Piece { of, a, b } => {
                let (point, along) = of.at(a + (b - a) * t);
                (point, mul(along, b - a))
            }
            Self::Chain(pieces) => {
                let piece = (t.max(0.0) as usize).min(pieces.len().saturating_sub(1));
                pieces.get(piece).map_or_else(Default::default, |curve| {
                    let [a, b] = curve.domain();
                    let (point, along) = curve.at(a + (b - a) * (t - piece as f64).clamp(0.0, 1.0));
                    (point, mul(along, b - a))
                })
            }
            Self::Offset { of, by, about } => {
                let side = |t: f64| {
                    let (point, along) = of.at(t);
                    add(point, mul(unit(cross(along, *about)).unwrap_or_default(), *by))
                };
                let step = 1e-6 * (1.0 + t.abs());
                (side(t), mul(sub(side(t + step), side(t - step)), 0.5 / step))
            }
            Self::Placed { of, place } => {
                let (point, along) = of.at(t);
                (place.point(point), place.direction(along))
            }
            Self::Drawn { of, on } => {
                let ([u, v, _], [along_u, along_v, _]) = of.at(t);
                let (point, du, dv) = on.at(u, v);
                (point, add(mul(du, along_u), mul(dv, along_v)))
            }
        }
    }

    pub fn point(&self, t: f64) -> V3 {
        self.at(t).0
    }

    /// Where its parameter runs; without end for a line and its like.
    pub fn domain(&self) -> [f64; 2] {
        match self {
            Self::Line { .. } | Self::Hyperbola { .. } | Self::Parabola { .. } => {
                [f64::NEG_INFINITY, f64::INFINITY]
            }
            Self::Circle { .. } | Self::Ellipse { .. } => [0.0, TAU],
            Self::Polyline(points) => [0.0, points.len().saturating_sub(1) as f64],
            Self::Nurbs(nurbs) => nurbs.domain(),
            Self::Piece { .. } => [0.0, 1.0],
            Self::Chain(pieces) => [0.0, pieces.len() as f64],
            Self::Offset { of, .. } | Self::Placed { of, .. } | Self::Drawn { of, .. } => {
                of.domain()
            }
        }
    }

    /// Its parameter's round, where it comes back to where it began.
    pub fn period(&self) -> Option<f64> {
        match self {
            Self::Circle { .. } | Self::Ellipse { .. } => Some(TAU),
            Self::Line { .. } | Self::Hyperbola { .. } | Self::Parabola { .. } => None,
            Self::Nurbs(nurbs) => nurbs.period(),
            Self::Offset { of, .. } | Self::Placed { of, .. } => of.period(),
            Self::Polyline(_) | Self::Piece { .. } | Self::Chain(_) | Self::Drawn { .. } => {
                let [a, b] = self.domain();
                let (start, end) = (self.point(a), self.point(b));
                let middle = distance(self.point((a + b) / 2.0), start);
                (distance(start, end) <= 1e-7 * middle.max(1e-12)).then_some(b - a)
            }
        }
    }

    /// Parameters in its domain where it may bend sharply, both ends with them.
    pub fn breaks(&self) -> Vec<f64> {
        match self {
            Self::Line { .. } | Self::Hyperbola { .. } | Self::Parabola { .. } => Vec::new(),
            Self::Circle { .. } | Self::Ellipse { .. } => {
                (0..=4).map(|quarter| f64::from(quarter) * TAU / 4.0).collect()
            }
            Self::Polyline(points) => (0..points.len()).map(|at| at as f64).collect(),
            Self::Nurbs(nurbs) => nurbs.breaks(),
            Self::Piece { of, a, b } => {
                let mut breaks: Vec<f64> = vec![0.0, 1.0];
                if b != a {
                    let all = of.breaks();
                    let around = of.period().unwrap_or(0.0);
                    let turns: &[f64] = if around > 0.0 { &[-1.0, 0.0, 1.0] } else { &[0.0] };
                    breaks.extend(turns.iter().flat_map(|turn| {
                        all.iter().map(move |t| (t + turn * around - a) / (b - a))
                    }));
                    breaks.retain(|t| (0.0..=1.0).contains(t));
                }
                in_order(breaks)
            }
            Self::Chain(pieces) => {
                let mut breaks = Vec::new();
                for (number, piece) in pieces.iter().enumerate() {
                    let [a, b] = piece.domain();
                    if (b - a).is_finite() && b > a {
                        breaks.extend(
                            piece.breaks().iter().map(|t| number as f64 + (t - a) / (b - a)),
                        );
                    }
                    breaks.extend([number as f64, number as f64 + 1.0]);
                }
                in_order(breaks)
            }
            Self::Offset { of, .. } | Self::Placed { of, .. } => of.breaks(),
            Self::Drawn { of, .. } => {
                // A straight line there may be a round here.
                let [a, b] = of.domain();
                let mut breaks = of.breaks();
                breaks.extend((0..=8).map(|at| a + (b - a) * f64::from(at) / 8.0));
                in_order(breaks)
            }
        }
    }

    pub fn is_straight(&self) -> bool {
        match self {
            Self::Line { .. } => true,
            Self::Nurbs(nurbs) => nurbs.degree == 1 && nurbs.points.len() == 2,
            Self::Polyline(points) => points.len() == 2,
            Self::Piece { of, .. } | Self::Placed { of, .. } | Self::Offset { of, .. } => {
                of.is_straight()
            }
            Self::Chain(pieces) => pieces.len() == 1 && pieces[0].is_straight(),
            _ => false,
        }
    }

    /// The parameter nearest `p`.
    pub fn nearest(&self, p: V3) -> f64 {
        match self {
            Self::Line { o, d } => dot(sub(p, *o), *d) / dot(*d, *d).max(1e-300),
            Self::Circle { f, .. } => {
                let [x, y, _] = f.local(p);
                y.atan2(x).rem_euclid(TAU)
            }
            Self::Ellipse { f, a, b } => {
                let [x, y, _] = f.local(p);
                let start = (y / b.max(1e-300)).atan2(x / a.max(1e-300));
                self.settle(start, &|q| q, p).0.rem_euclid(TAU)
            }
            Self::Hyperbola { f, b, .. } => (f.local(p)[1] / b.max(1e-300)).asinh(),
            Self::Parabola { f, focal } => f.local(p)[1] / (2.0 * focal).max(1e-300),
            Self::Piece { of, a, b } => {
                let mut t = of.nearest(p);
                if let Some(period) = of.period() {
                    let low = a.min(*b) - 1e-9 * period;
                    t = low + (t - low).rem_euclid(period);
                }
                if a == b { 0.0 } else { ((t - a) / (b - a)).clamp(0.0, 1.0) }
            }
            Self::Placed { of, place } => match place.inverse() {
                Some(back) => of.nearest(back.point(p)),
                None => 0.0,
            },
            _ => self.nearest_seen(&|q| q, p, None).0,
        }
    }

    /// Places along it, for a search to start from.
    pub fn samples(&self) -> Vec<f64> {
        let breaks = self.breaks();
        let each = (240 / breaks.len().max(1)).clamp(2, 12);
        let mut out = Vec::with_capacity(breaks.len() * each);
        for pair in breaks.windows(2) {
            out.extend((0..each).map(|at| pair[0] + (pair[1] - pair[0]) * at as f64 / each as f64));
        }
        out.extend(breaks.last());
        out
    }

    /// The parameter where the curve, seen as `seen` sees it, comes nearest
    /// `target`, and how near. From `hint` first, where that is near enough.
    pub fn nearest_seen(
        &self,
        seen: &dyn Fn(V3) -> V3,
        target: V3,
        hint: Option<(f64, f64)>,
    ) -> (f64, f64) {
        if let Some((hint, enough)) = hint {
            let found = self.settle(hint, seen, target);
            if found.1 <= enough {
                return found;
            }
        }
        let mut near: Vec<(f64, f64)> = self
            .samples()
            .into_iter()
            .map(|t| (t, distance(seen(self.point(t)), target)))
            .collect();
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
        near.iter()
            .take(3)
            .map(|(t, _)| self.settle(*t, seen, target))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap_or((0.0, f64::INFINITY))
    }

    fn settle(&self, mut t: f64, seen: &dyn Fn(V3) -> V3, target: V3) -> (f64, f64) {
        let [low, high] = self.domain();
        let period = self.period();
        let away = |t: f64| distance(seen(self.point(t)), target);
        let mut best = (t, away(t));
        let step = 1e-6 * if (high - low).is_finite() { high - low } else { 1.0 };
        for _ in 0..30 {
            let slope =
                mul(sub(seen(self.point(t + step)), seen(self.point(t - step))), 0.5 / step);
            // At an end the curve goes no further: only half the step counts.
            let inside = |t: f64| t >= low && t <= high;
            let slope = if period.is_none() && inside(t + step) != inside(t - step) {
                mul(slope, 2.0)
            } else {
                slope
            };
            let size = dot(slope, slope);
            if size < 1e-300 {
                break;
            }
            let by = dot(sub(target, seen(self.point(t))), slope) / size;
            let mut next = t + by;
            if period.is_none() {
                next = next.clamp(low, high);
            }
            // No further than it helps.
            let mut left = away(next);
            for _ in 0..8 {
                if left <= best.1 {
                    break;
                }
                next = (t + next) / 2.0;
                left = away(next);
            }
            let moved = (next - t).abs();
            t = next;
            if left < best.1 {
                best = (t, left);
            }
            if moved <= 1e-13 * (1.0 + t.abs()) || left > best.1 {
                break;
            }
        }
        best
    }

    /// Moved and turned (and scaled).
    pub fn placed(self, place: &Place) -> Self {
        if *place == Place::NONE { self } else { Self::Placed { of: Rc::new(self), place: *place } }
    }
}

pub(super) fn in_order(mut values: Vec<f64>) -> Vec<f64> {
    values.retain(|value| value.is_finite());
    values.sort_by(f64::total_cmp);
    let span = values.last().copied().unwrap_or(0.0) - values.first().copied().unwrap_or(0.0);
    values.dedup_by(|b, a| *b - *a <= 1e-10 * span);
    values
}

/// A place on a surface and its derivatives along u and v.
pub(super) type OnSurface = (V3, V3, V3);

#[derive(Debug, Clone)]
pub(super) enum Surface {
    Plane(Frame),
    Cylinder {
        f: Frame,
        r: f64,
    },
    /// `r` at v = 0, wider by `slope` a unit of v.
    Cone {
        f: Frame,
        r: f64,
        slope: f64,
    },
    Sphere {
        f: Frame,
        r: f64,
    },
    Torus {
        f: Frame,
        r: f64,
        tube: f64,
        /// Of one that goes through itself, the skin inside: a lens, or a
        /// screw's round head.
        inner: bool,
    },
    Nurbs(Nurbs2),
    /// A curve (u) drawn along `d` (v).
    Extrusion {
        of: Rc<Curve>,
        d: V3,
    },
    /// A curve (v) turned about an axis (u).
    Revolution {
        of: Rc<Curve>,
        f: Frame,
    },
    /// Lines (v, from 0 to 1) between two curves (u, from 0 to 1).
    Ruled {
        a: Rc<Curve>,
        b: Rc<Curve>,
    },
    Offset {
        of: Rc<Surface>,
        by: f64,
    },
    /// Seen in a mirror or scaled.
    Placed {
        of: Rc<Surface>,
        place: Place,
    },
}

/// A side of the parameters' rectangle that is one point in space.
#[derive(Debug, Clone, Copy)]
pub(super) struct Pole {
    /// The parameter that says nothing there: 0 for u, 1 for v.
    pub free: usize,
    /// The other one's value there.
    pub at: f64,
    pub point: V3,
}

impl Surface {
    pub fn at(&self, u: f64, v: f64) -> OnSurface {
        match self {
            Self::Plane(f) => (f.point(u, v, 0.0), f.x, f.y),
            Self::Cylinder { f, r } => {
                let (sin, cos) = u.sin_cos();
                (f.point(r * cos, r * sin, v), f.direction(-r * sin, r * cos, 0.0), f.z)
            }
            Self::Cone { f, r, slope } => {
                let (sin, cos) = u.sin_cos();
                let here = r + v * slope;
                (
                    f.point(here * cos, here * sin, v),
                    f.direction(-here * sin, here * cos, 0.0),
                    f.direction(slope * cos, slope * sin, 1.0),
                )
            }
            Self::Sphere { f, r } => {
                let ((sin, cos), (up, out)) = (u.sin_cos(), v.sin_cos());
                (
                    f.point(r * out * cos, r * out * sin, r * up),
                    f.direction(-r * out * sin, r * out * cos, 0.0),
                    f.direction(-r * up * cos, -r * up * sin, r * out),
                )
            }
            Self::Torus { f, r, tube, .. } => {
                let ((sin, cos), (up, out)) = (u.sin_cos(), v.sin_cos());
                let here = r + tube * out;
                (
                    f.point(here * cos, here * sin, tube * up),
                    f.direction(-here * sin, here * cos, 0.0),
                    f.direction(-tube * up * cos, -tube * up * sin, tube * out),
                )
            }
            Self::Nurbs(nurbs) => nurbs.at(u, v),
            Self::Extrusion { of, d } => {
                let (point, along) = of.at(u);
                (add(point, mul(*d, v)), along, *d)
            }
            Self::Revolution { of, f } => {
                let (point, along) = of.at(v);
                let (sin, cos) = u.sin_cos();
                let turn = |[x, y, z]: V3| [x * cos - y * sin, x * sin + y * cos, z];
                let [x, y, z] = turn(f.local(point));
                let [dx, dy, dz] = turn([dot(along, f.x), dot(along, f.y), dot(along, f.z)]);
                (f.point(x, y, z), f.direction(-y, x, 0.0), f.direction(dx, dy, dz))
            }
            Self::Ruled { a, b } => {
                let ends = |curve: &Curve| {
                    let [low, high] = curve.domain();
                    let (point, along) = curve.at(low + (high - low) * u);
                    (point, mul(along, high - low))
                };
                let ((p, dp), (q, dq)) = (ends(a), ends(b));
                (mix(p, q, v), mix(dp, dq, v), sub(q, p))
            }
            Self::Offset { of, by } => {
                let place = |u: f64, v: f64| {
                    let point = of.at(u, v).0;
                    add(point, mul(of.normal(u, v).unwrap_or_default(), *by))
                };
                let [[u0, u1], [v0, v1]] = of.domain();
                let step = |low: f64, high: f64| {
                    1e-5 * if (high - low).is_finite() { high - low } else { 1.0 }
                };
                let (du, dv) = (step(u0, u1), step(v0, v1));
                let slope = |a: V3, b: V3, step: f64| mul(sub(b, a), 0.5 / step);
                (
                    place(u, v),
                    slope(place(u - du, v), place(u + du, v), du),
                    slope(place(u, v - dv), place(u, v + dv), dv),
                )
            }
            Self::Placed { of, place } => {
                let (point, du, dv) = of.at(u, v);
                (place.point(point), place.direction(du), place.direction(dv))
            }
        }
    }

    pub fn point(&self, u: f64, v: f64) -> V3 {
        self.at(u, v).0
    }

    /// Its side: u's direction × v's. Beside a pole where it has none there.
    pub fn normal(&self, u: f64, v: f64) -> Option<V3> {
        let straight = |u: f64, v: f64, thin: f64| {
            let (_, du, dv) = self.at(u, v);
            let normal = cross(du, dv);
            let (size, along) = (length(normal), [length(du), length(dv)]);
            // At a pole one of them is what rounding left, and points either
            // way.
            (size > 1e-9 * along[0] * along[1]
                && along[0].min(along[1]) >= thin * along[0].max(along[1]))
            .then(|| mul(normal, 1.0 / size))
            .filter(|_| size > 1e-300)
        };
        if let Self::Sphere { f, r } = self {
            // Whole at its poles too.
            return unit(mul(sub(self.point(u, v), f.o), r.signum()));
        }
        straight(u, v, 1e-6).or_else(|| {
            let [us, vs] =
                self.domain().map(
                    |[low, high]| {
                        if (high - low).is_finite() { (low, high) } else { (-1.0, 1.0) }
                    },
                );
            let inwards = |at: f64, (low, high): (f64, f64)| {
                at + ((low + high) / 2.0 - at).signum() * (high - low) * 1e-4
            };
            straight(u, inwards(v, vs), 0.0)
                .or_else(|| straight(inwards(u, us), v, 0.0))
                .or_else(|| straight(u, v, 0.0))
        })
    }

    /// Where its parameters run.
    pub fn domain(&self) -> [[f64; 2]; 2] {
        const ALL: [f64; 2] = [f64::NEG_INFINITY, f64::INFINITY];
        match self {
            Self::Plane(_) => [ALL, ALL],
            Self::Cylinder { .. } | Self::Cone { .. } => [[0.0, TAU], ALL],
            Self::Sphere { .. } => [[0.0, TAU], [-TAU / 4.0, TAU / 4.0]],
            Self::Torus { r, tube, inner, .. } if tube > r => {
                let reach = (-r / tube).acos();
                [[0.0, TAU], if *inner { [reach, TAU - reach] } else { [-reach, reach] }]
            }
            Self::Torus { .. } => [[0.0, TAU], [0.0, TAU]],
            Self::Nurbs(nurbs) => nurbs.domain(),
            Self::Extrusion { of, .. } => [of.domain(), ALL],
            Self::Revolution { of, .. } => [[0.0, TAU], of.domain()],
            Self::Ruled { .. } => [[0.0, 1.0], [0.0, 1.0]],
            Self::Offset { of, .. } | Self::Placed { of, .. } => of.domain(),
        }
    }

    pub fn periods(&self) -> [Option<f64>; 2] {
        match self {
            Self::Plane(_) => [None, None],
            Self::Cylinder { .. } | Self::Cone { .. } | Self::Sphere { .. } => [Some(TAU), None],
            Self::Torus { r, tube, .. } => [Some(TAU), (tube <= r).then_some(TAU)],
            Self::Nurbs(nurbs) => nurbs.periods(),
            Self::Extrusion { of, .. } => [of.period(), None],
            Self::Revolution { of, .. } => [Some(TAU), of.period()],
            Self::Ruled { a, b } => [a.period().and(b.period()).map(|_| 1.0), None],
            Self::Offset { of, .. } | Self::Placed { of, .. } => of.periods(),
        }
    }

    pub fn poles(&self) -> Vec<Pole> {
        match self {
            Self::Plane(_) | Self::Cylinder { .. } | Self::Extrusion { .. } => Vec::new(),
            Self::Cone { f, r, slope } => {
                if *slope == 0.0 {
                    return Vec::new();
                }
                let at = -r / slope;
                vec![Pole { free: 0, at, point: f.point(0.0, 0.0, at) }]
            }
            Self::Sphere { .. } => self.collapsed(&[(0, -TAU / 4.0), (0, TAU / 4.0)]),
            Self::Torus { r, tube, .. } if tube >= r => {
                let [_, [low, high]] = self.domain();
                self.collapsed(&[(0, low), (0, high)])
            }
            Self::Torus { .. } => Vec::new(),
            Self::Revolution { of, .. } => {
                let ends = of.domain().map(|end| (0, end));
                self.collapsed(
                    &ends.into_iter().filter(|end| end.1.is_finite()).collect::<Vec<_>>(),
                )
            }
            Self::Nurbs(_) | Self::Ruled { .. } => {
                let [us, vs] = self.domain();
                self.collapsed(&[(0, vs[0]), (0, vs[1]), (1, us[0]), (1, us[1])])
            }
            Self::Offset { of, .. } | Self::Placed { of, .. } => of
                .poles()
                .into_iter()
                .map(|pole| {
                    let free = of.domain()[pole.free][0];
                    let free = if free.is_finite() { free } else { 0.0 };
                    let uv = if pole.free == 0 { [free, pole.at] } else { [pole.at, free] };
                    Pole { point: self.point(uv[0], uv[1]), ..pole }
                })
                .collect(),
        }
    }

    /// Those of `sides` that are one point.
    fn collapsed(&self, sides: &[(usize, f64)]) -> Vec<Pole> {
        let domain = self.domain();
        let size = {
            let [[u0, u1], [v0, v1]] = domain;
            distance(self.point(u0, v0), self.point((u0 + u1) / 2.0, (v0 + v1) / 2.0))
                .max(distance(self.point(u0, v0), self.point(u1, v1)))
        };
        sides
            .iter()
            .filter_map(|&(free, at)| {
                let [low, high] = domain[free];
                let points = (0..=8).map(|step| {
                    let other = low + (high - low) * f64::from(step) / 8.0;
                    if free == 0 { self.point(other, at) } else { self.point(at, other) }
                });
                let points: Vec<V3> = points.collect();
                points
                    .iter()
                    .all(|point| distance(*point, points[0]) <= 1e-7 * size)
                    .then(|| Pole { free, at, point: points[0] })
            })
            .collect()
    }

    /// How a triangle may cross it: parameters no triangle should span more
    /// than one of, for a first grid of points: no turn past `angle`, and
    /// where its radii are known no line off by more than `fine`, slanted
    /// ones too.
    pub fn grid(&self, angle: f64, fine: f64) -> [Vec<f64>; 2] {
        let step = |r: f64| (3.6 * fine / r).sqrt().min(angle);
        let round = |low: f64, high: f64, angle: f64| {
            let steps = ((high - low) / angle).ceil().clamp(1.0, 256.0) as usize;
            (0..=steps).map(|at| low + (high - low) * at as f64 / steps as f64).collect::<Vec<_>>()
        };
        let [[u0, u1], [v0, v1]] = self.domain();
        match self {
            Self::Plane(_) | Self::Cylinder { .. } | Self::Cone { .. } => [Vec::new(), Vec::new()],
            Self::Sphere { r, .. } => [round(u0, u1, step(*r)), round(v0, v1, step(*r))],
            Self::Torus { r, tube, inner, .. } => {
                let widest = if *inner { tube - r } else { r + tube };
                [round(u0, u1, step(widest)), round(v0, v1, step(*tube))]
            }
            Self::Nurbs(nurbs) => nurbs.breaks(),
            Self::Extrusion { .. } | Self::Ruled { .. } => [Vec::new(), Vec::new()],
            Self::Revolution { of, .. } => [round(u0, u1, angle), of.breaks()],
            Self::Offset { of, .. } | Self::Placed { of, .. } => of.grid(angle, fine),
        }
    }

    pub fn goes_through_itself(&self) -> bool {
        match self {
            Self::Torus { r, tube, .. } => tube > r,
            Self::Placed { of, .. } => of.goes_through_itself(),
            _ => false,
        }
    }

    /// This surface with the skin that goes through `points`, where it goes
    /// through itself and has two.
    pub fn with_skin_at(&self, points: impl Iterator<Item = V3> + Clone) -> Option<Self> {
        let Self::Torus { f, r, tube, inner } = *self else { return None };
        if tube <= r {
            return None;
        }
        let miss = |side: f64| -> f64 {
            let from = |p: V3| {
                let [x, y, z] = f.local(p);
                ((side * x.hypot(y) - r).hypot(z) - tube).abs()
            };
            points.clone().map(from).sum()
        };
        let is_inner = miss(-1.0) < miss(1.0);
        (is_inner != inner).then_some(Self::Torus { f, r, tube, inner: is_inner })
    }

    pub fn is_straight_along_v(&self) -> bool {
        match self {
            Self::Cylinder { .. }
            | Self::Cone { .. }
            | Self::Extrusion { .. }
            | Self::Ruled { .. } => true,
            Self::Placed { of, .. } => of.is_straight_along_v(),
            _ => false,
        }
    }

    pub fn is_flat(&self) -> bool {
        match self {
            Self::Plane(_) => true,
            Self::Extrusion { of, .. } => of.is_straight(),
            Self::Offset { of, .. } | Self::Placed { of, .. } => of.is_flat(),
            _ => false,
        }
    }

    /// The parameters nearest `p`, and how far it is from there. From `hint`
    /// first, where the surface is found within `enough` that way.
    pub fn nearest(&self, p: V3, hint: Option<[f64; 2]>, enough: f64) -> ([f64; 2], f64) {
        let uv = match self {
            Self::Plane(f) => {
                let [x, y, _] = f.local(p);
                [x, y]
            }
            Self::Cylinder { f, .. } => {
                let [x, y, z] = f.local(p);
                [y.atan2(x), z]
            }
            Self::Cone { f, r, slope } => {
                let [x, y, z] = f.local(p);
                // The nearest place of the line it is turned from. Past the
                // tip the other side is nearer: v says which.
                let out = x.hypot(y);
                let on = |out: f64| (z + (out - r) * slope) / (1.0 + slope * slope);
                let (near, far) = (on(out), on(-out));
                let miss = |v: f64, out: f64| (r + v * slope - out).hypot(v - z);
                if miss(near, out) <= miss(far, -out) {
                    [y.atan2(x), near]
                } else {
                    [(-y).atan2(-x), far]
                }
            }
            Self::Sphere { f, r } => {
                let [x, y, z] = f.local(p).map(|value| value * r.signum());
                [y.atan2(x), z.atan2(x.hypot(y))]
            }
            Self::Torus { f, r, inner: false, .. } => {
                let [x, y, z] = f.local(p);
                [y.atan2(x), z.atan2(x.hypot(y) - r)]
            }
            Self::Torus { f, r, inner: true, .. } => {
                // Past the axis: what is round the other way is on this side.
                let [x, y, z] = f.local(p);
                [(-y).atan2(-x), z.atan2(-x.hypot(y) - r).rem_euclid(TAU)]
            }
            Self::Nurbs(nurbs) => return nurbs.nearest(p, hint, enough),
            Self::Extrusion { of, d } => {
                let size = dot(*d, *d).max(1e-300);
                let flat = |q: V3| sub(q, mul(*d, dot(q, *d) / size));
                let hint = hint.map(|[u, _]| (u, enough));
                let (u, _) = of.nearest_seen(&flat, flat(p), hint);
                [u, dot(sub(p, of.point(u)), *d) / size]
            }
            Self::Revolution { of, f } => {
                let seen = |q: V3| {
                    let [x, y, z] = f.local(q);
                    [x.hypot(y), z, 0.0]
                };
                let hint = hint.map(|[_, v]| (v, enough));
                let (v, _) = of.nearest_seen(&seen, seen(p), hint);
                let ([x, y, _], [from_x, from_y, _]) = (f.local(p), f.local(of.point(v)));
                [y.atan2(x) - from_y.atan2(from_x), v]
            }
            Self::Ruled { .. } => {
                return super::nurbs::settle(self, p, hint, enough);
            }
            Self::Offset { of, by } => {
                let (mut uv, _) = of.nearest(p, hint, enough + by.abs());
                for _ in 0..4 {
                    let Some(normal) = of.normal(uv[0], uv[1]) else { break };
                    uv = of.nearest(sub(p, mul(normal, *by)), Some(uv), enough).0;
                }
                uv
            }
            Self::Placed { of, place } => {
                let Some(back) = place.inverse() else { return ([0.0; 2], f64::INFINITY) };
                of.nearest(back.point(p), hint, enough).0
            }
        };
        (uv, distance(self.point(uv[0], uv[1]), p))
    }
}
