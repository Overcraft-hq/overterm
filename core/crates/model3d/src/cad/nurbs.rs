//! B-splines, rational and not.

use super::geom::{OnCurve, OnSurface, Surface, V3, distance, dot, in_order, length, sub};

/// The highest degree read: past it a file is asking for time, not a shape.
const DEGREE: usize = 25;

/// A place times its weight, and the weight.
type Weighted = [f64; 4];

pub(super) fn weighted(point: V3, weight: f64) -> Weighted {
    [point[0] * weight, point[1] * weight, point[2] * weight, weight]
}

/// Knots each written as often as they count, checked against the points.
fn knots_fit(knots: &[f64], degree: usize, points: usize) -> bool {
    (1..=DEGREE).contains(&degree)
        && points > degree
        && knots.len() == points + degree + 1
        && knots.iter().all(|knot| knot.is_finite())
        && knots.windows(2).all(|pair| pair[0] <= pair[1])
        && knots[degree] < knots[points]
}

/// The span `t` is in, and the values of the `degree + 1` splines that aren't
/// 0 there, with their slopes.
fn splines(knots: &[f64], degree: usize, t: f64) -> (usize, [f64; DEGREE + 1], [f64; DEGREE + 1]) {
    let last = knots.len() - degree - 2;
    let above = knots[degree + 1..=last].partition_point(|knot| *knot <= t);
    let mut span = degree + above;
    // Never one with no width.
    while span > degree && knots[span] >= knots[span + 1] {
        span -= 1;
    }
    let mut values = [0.0; DEGREE + 1];
    let mut slopes = [0.0; DEGREE + 1];
    values[0] = 1.0;
    for order in 1..=degree {
        if order == degree {
            for (at, slope) in slopes.iter_mut().enumerate().take(degree + 1) {
                let part = |spline: usize, at: usize| {
                    let width = knots[spline + degree] - knots[spline];
                    if width > 0.0 { values[at] / width } else { 0.0 }
                };
                let first = span - degree + at;
                let left = if at > 0 { part(first, at - 1) } else { 0.0 };
                let right = if at < degree { part(first + 1, at) } else { 0.0 };
                *slope = degree as f64 * (left - right);
            }
        }
        let mut saved = 0.0;
        for at in 0..order {
            let (low, high) = (knots[span + 1 + at - order], knots[span + 1 + at]);
            let part = if high > low { values[at] / (high - low) } else { 0.0 };
            values[at] = saved + (high - t) * part;
            saved = (t - low) * part;
        }
        values[order] = saved;
    }
    (span, values, slopes)
}

fn wrapped(t: f64, [low, high]: [f64; 2], is_round: bool) -> f64 {
    if is_round && (t < low || t > high) {
        low + (t - low).rem_euclid(high - low)
    } else {
        t.clamp(low, high)
    }
}

#[derive(Debug, Clone)]
pub(super) struct Nurbs1 {
    pub degree: usize,
    knots: Vec<f64>,
    pub points: Vec<Weighted>,
    is_round: bool,
}

impl Nurbs1 {
    pub fn new(degree: usize, knots: Vec<f64>, points: Vec<Weighted>) -> Option<Self> {
        if !knots_fit(&knots, degree, points.len()) || points.iter().any(|point| point[3] <= 0.0) {
            return None;
        }
        let mut curve = Self { degree, knots, points, is_round: false };
        let [a, b] = curve.domain();
        let size = curve
            .points
            .iter()
            .map(|p| distance(place(p), place(&curve.points[0])))
            .fold(0.0, f64::max);
        curve.is_round = distance(curve.at(a).0, curve.at(b).0) <= 1e-7 * size;
        Some(curve)
    }

    pub fn domain(&self) -> [f64; 2] {
        [self.knots[self.degree], self.knots[self.points.len()]]
    }

    pub fn period(&self) -> Option<f64> {
        let [a, b] = self.domain();
        self.is_round.then_some(b - a)
    }

    pub fn breaks(&self) -> Vec<f64> {
        thin(in_order(self.knots[self.degree..=self.points.len()].to_vec()))
    }

    pub fn at(&self, t: f64) -> OnCurve {
        let t = wrapped(t, self.domain(), self.is_round);
        let (span, values, slopes) = splines(&self.knots, self.degree, t);
        let (mut sum, mut slope) = ([0.0; 4], [0.0; 4]);
        for (at, point) in self.points[span - self.degree..=span].iter().enumerate() {
            for axis in 0..4 {
                sum[axis] += values[at] * point[axis];
                slope[axis] += slopes[at] * point[axis];
            }
        }
        let point = place(&sum);
        (point, along(&slope, &point, sum[3]))
    }
}

/// No more than a few hundred: a scanned curve has a knot a point.
fn thin(values: Vec<f64>) -> Vec<f64> {
    const MOST: usize = 400;
    if values.len() <= MOST {
        return values;
    }
    let last = values.len() - 1;
    (0..=MOST).map(|at| values[at * last / MOST]).collect()
}

fn place(point: &Weighted) -> V3 {
    [point[0] / point[3], point[1] / point[3], point[2] / point[3]]
}

fn along(slope: &Weighted, point: &V3, weight: f64) -> V3 {
    [0, 1, 2].map(|axis| (slope[axis] - slope[3] * point[axis]) / weight)
}

#[derive(Debug, Clone)]
pub(super) struct Nurbs2 {
    degrees: [usize; 2],
    knots: [Vec<f64>; 2],
    /// Along v first.
    points: Vec<Weighted>,
    /// How many along v.
    across: usize,
    is_round: [bool; 2],
}

impl Nurbs2 {
    /// `points[u * across + v]`.
    pub fn new(
        degrees: [usize; 2],
        knots: [Vec<f64>; 2],
        points: Vec<Weighted>,
        across: usize,
    ) -> Option<Self> {
        if across == 0 || !points.len().is_multiple_of(across) {
            return None;
        }
        let counts = [points.len() / across, across];
        if (0..2).any(|axis| !knots_fit(&knots[axis], degrees[axis], counts[axis]))
            || points.iter().any(|point| point[3] <= 0.0)
        {
            return None;
        }
        let mut surface = Self { degrees, knots, points, across, is_round: [false; 2] };
        let first = place(&surface.points[0]);
        let size =
            surface.points.iter().map(|point| distance(place(point), first)).fold(0.0, f64::max);
        let [us, vs] = surface.domain();
        let round = |axis: usize| {
            let (own, other) = if axis == 0 { (us, vs) } else { (vs, us) };
            let mut spread = 0.0f64;
            let same = (0..=16).all(|step| {
                let other = other[0] + (other[1] - other[0]) * f64::from(step) / 16.0;
                let place = |own: f64| {
                    if axis == 0 { surface.at(own, other).0 } else { surface.at(other, own).0 }
                };
                let (start, end) = (place(own[0]), place(own[1]));
                spread = spread.max(distance(start, place((own[0] + own[1]) / 2.0)));
                distance(start, end) <= 1e-6 * size
            });
            // A side that is one point the whole way is closed, and no round.
            same && spread > 1e-6 * size
        };
        surface.is_round = [round(0), round(1)];
        Some(surface)
    }

    pub fn domain(&self) -> [[f64; 2]; 2] {
        let counts = [self.points.len() / self.across, self.across];
        [0, 1].map(|axis| {
            let knots = &self.knots[axis];
            [knots[self.degrees[axis]], knots[counts[axis]]]
        })
    }

    pub fn periods(&self) -> [Option<f64>; 2] {
        let domain = self.domain();
        [0, 1].map(|axis| self.is_round[axis].then(|| domain[axis][1] - domain[axis][0]))
    }

    pub fn breaks(&self) -> [Vec<f64>; 2] {
        let counts = [self.points.len() / self.across, self.across];
        [0, 1].map(|axis| {
            thin(in_order(self.knots[axis][self.degrees[axis]..=counts[axis]].to_vec()))
        })
    }

    pub fn at(&self, u: f64, v: f64) -> OnSurface {
        let domain = self.domain();
        let u = wrapped(u, domain[0], self.is_round[0]);
        let v = wrapped(v, domain[1], self.is_round[1]);
        let (row, us, slopes_u) = splines(&self.knots[0], self.degrees[0], u);
        let (column, vs, slopes_v) = splines(&self.knots[1], self.degrees[1], v);
        let (mut sum, mut du, mut dv) = ([0.0; 4], [0.0; 4], [0.0; 4]);
        for i in 0..=self.degrees[0] {
            let start = (row - self.degrees[0] + i) * self.across + column - self.degrees[1];
            let (mut own, mut slope) = ([0.0; 4], [0.0; 4]);
            for (j, point) in self.points[start..=start + self.degrees[1]].iter().enumerate() {
                for axis in 0..4 {
                    own[axis] += vs[j] * point[axis];
                    slope[axis] += slopes_v[j] * point[axis];
                }
            }
            for axis in 0..4 {
                sum[axis] += us[i] * own[axis];
                du[axis] += slopes_u[i] * own[axis];
                dv[axis] += us[i] * slope[axis];
            }
        }
        let point = place(&sum);
        (point, along(&du, &point, sum[3]), along(&dv, &point, sum[3]))
    }

    pub fn nearest(&self, p: V3, hint: Option<[f64; 2]>, enough: f64) -> ([f64; 2], f64) {
        nearest(&|u, v| self.at(u, v), self.breaks(), self.domain(), self.is_round, p, hint, enough)
    }
}

/// For a surface with no rule of its own.
pub(super) fn settle(
    surface: &Surface,
    p: V3,
    hint: Option<[f64; 2]>,
    enough: f64,
) -> ([f64; 2], f64) {
    let domain = surface.domain();
    let steps = domain.map(|[low, high]| {
        (0..=16).map(|at| low + (high - low) * f64::from(at) / 16.0).collect::<Vec<_>>()
    });
    let round = surface.periods().map(|period| period.is_some());
    nearest(&|u, v| surface.at(u, v), steps, domain, round, p, hint, enough)
}

fn nearest(
    at: &dyn Fn(f64, f64) -> OnSurface,
    breaks: [Vec<f64>; 2],
    domain: [[f64; 2]; 2],
    is_round: [bool; 2],
    p: V3,
    hint: Option<[f64; 2]>,
    enough: f64,
) -> ([f64; 2], f64) {
    let walk = |start| walk(at, domain, is_round, p, start);
    let mut best = ([domain[0][0], domain[1][0]], f64::INFINITY);
    if let Some(hint) = hint {
        best = walk(hint);
        if best.1 <= enough {
            return best;
        }
    }
    // A grid over it, three steps a span, no more than 40 a side.
    let steps = breaks.map(|breaks| {
        let each = (40 / breaks.len().max(1)).clamp(1, 4);
        let mut steps: Vec<f64> = breaks
            .windows(2)
            .flat_map(|pair| {
                (0..each).map(move |at| pair[0] + (pair[1] - pair[0]) * at as f64 / each as f64)
            })
            .collect();
        steps.extend(breaks.last());
        let skip = steps.len().div_ceil(60).max(1);
        let last = steps.last().copied();
        let mut steps: Vec<f64> = steps.into_iter().step_by(skip).collect();
        steps.extend(last);
        steps
    });
    let mut near: Vec<([f64; 2], f64)> = Vec::with_capacity(steps[0].len() * steps[1].len());
    for u in &steps[0] {
        near.extend(steps[1].iter().map(|v| ([*u, *v], distance(at(*u, *v).0, p))));
    }
    let few = near.len().min(4);
    if few > 0 {
        near.select_nth_unstable_by(few - 1, |a, b| a.1.total_cmp(&b.1));
        near.truncate(few);
        near.sort_by(|a, b| a.1.total_cmp(&b.1));
    }
    for (start, _) in near {
        let found = walk(start);
        if found.1 < best.1 {
            best = found;
        }
        if best.1 <= enough * 1e-3 {
            break;
        }
    }
    best
}

/// Newton's way to the nearest place, from `start`.
fn walk(
    at: &dyn Fn(f64, f64) -> OnSurface,
    domain: [[f64; 2]; 2],
    is_round: [bool; 2],
    p: V3,
    start: [f64; 2],
) -> ([f64; 2], f64) {
    let kept = |axis: usize, value: f64| {
        if is_round[axis] { value } else { value.clamp(domain[axis][0], domain[axis][1]) }
    };
    let mut uv = [kept(0, start[0]), kept(1, start[1])];
    let (mut point, mut du, mut dv) = at(uv[0], uv[1]);
    let mut left = distance(point, p);
    for _ in 0..40 {
        let away = sub(p, point);
        let (uu, vv, across) = (dot(du, du), dot(dv, dv), dot(du, dv));
        let (along_u, along_v) = (dot(away, du), dot(away, dv));
        let size = uu * vv - across * across;
        // The two steps together; one alone where they are one direction or
        // the other can't go further.
        let mut step = if size > 1e-14 * uu * vv {
            [(along_u * vv - along_v * across) / size, (along_v * uu - along_u * across) / size]
        } else {
            [along_u / uu.max(1e-300), 0.0]
        };
        for axis in 0..2 {
            let other = 1 - axis;
            if kept(axis, uv[axis] + step[axis]) == uv[axis] {
                let (own, size) = if other == 0 { (along_u, uu) } else { (along_v, vv) };
                step[axis] = 0.0;
                step[other] = own / size.max(1e-300);
            }
        }
        let mut next = uv;
        let mut better = false;
        for halving in 0..12 {
            let by = 0.5f64.powi(halving);
            next = [kept(0, uv[0] + step[0] * by), kept(1, uv[1] + step[1] * by)];
            let there = at(next[0], next[1]);
            let far = distance(there.0, p);
            if far < left {
                (point, du, dv) = there;
                left = far;
                better = true;
                break;
            }
        }
        if !better {
            break;
        }
        let moved = (0..2).all(|axis| {
            (next[axis] - uv[axis]).abs() <= 1e-13 * (domain[axis][1] - domain[axis][0])
        });
        uv = next;
        if moved || left < 1e-13 * (1.0 + length(p)) || !left.is_finite() {
            break;
        }
    }
    (uv, left)
}
