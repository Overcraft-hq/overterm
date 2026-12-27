//! Which triangle each pixel shows: every processor writes into one buffer
//! what is nearer than what is there, so nothing is sorted and nothing waits.

use std::ops::Range;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};

use rayon::prelude::*;

/// A corner on the picture. `near` is one through its distance, or anything
/// else that grows towards the eye and is even across the picture; above 0.
#[derive(Clone, Copy, Default, Debug)]
pub struct Corner {
    pub x: f32,
    pub y: f32,
    pub near: f32,
}

/// Corners lie on a grid this fine, so that two triangles with a side in
/// common leave no pixel between them.
const STEPS: f32 = 256.0;
const HALF: i32 = 128;

/// Wider or higher than this, a triangle is shared out by rows: 64 pixels,
/// so that a small one's products fit 32 bits.
const LARGE: i32 = 64 * 256;

/// Rows one processor takes at a time.
pub const ROWS: usize = 16;

pub struct Seen {
    pub width: usize,
    pub height: usize,
    /// How near, its bits above; the triangle's number below. 0 for nothing.
    cells: Vec<AtomicU64>,
}

pub struct Large {
    corners: [Corner; 3],
    number: u32,
}

impl Seen {
    pub fn new() -> Self {
        Self { width: 0, height: 0, cells: Vec::new() }
    }

    /// Of another size, and empty. Of the same size it is left as it is: who
    /// read it emptied it.
    pub fn resize(&mut self, width: usize, height: usize) {
        if (self.width, self.height) != (width, height) {
            self.cells.clear();
            self.cells.shrink_to(width * height);
            self.cells.resize_with(width * height, AtomicU64::default);
            (self.width, self.height) = (width, height);
        }
    }

    pub fn row(&self, y: usize) -> &[AtomicU64] {
        &self.cells[y * self.width..(y + 1) * self.width]
    }

    #[inline(always)]
    pub fn put(cell: &AtomicU64, near: f32, number: u32) {
        let new = u64::from(near.to_bits()) << 32 | u64::from(number);
        // Most are behind something already: reading is much cheaper.
        if new > cell.load(Relaxed) {
            cell.fetch_max(new, Relaxed);
        }
    }

    /// A small triangle at once, a large one for later.
    #[inline(always)]
    pub fn triangle(&self, corners: [Corner; 3], number: u32, large: &mut Vec<Large>) {
        let x = corners.map(|corner| fixed(corner.x));
        let y = corners.map(|corner| fixed(corner.y));
        let Some((columns, rows)) = self.pixels(&x, &y) else { return };
        let extent = |at: &[i32; 3]| at[0].max(at[1]).max(at[2]) - at[0].min(at[1]).min(at[2]);
        if extent(&x) >= LARGE || extent(&y) >= LARGE {
            large.push(Large { corners, number });
            return;
        }
        let origin = (columns.0 * 256 + HALF, rows.0 * 256 + HALF);
        let (x, y) = (x.map(|x| x - origin.0), y.map(|y| y - origin.1));
        let area = (x[1] - x[0]) * (y[2] - y[0]) - (x[2] - x[0]) * (y[1] - y[0]);
        if area == 0 {
            return;
        }
        // Both sides are drawn: seen from behind, it goes the other way round.
        let sign = area.signum();
        let side = |a: usize, b: usize| {
            let (dx, dy) = ((x[b] - x[a]) * sign, (y[b] - y[a]) * sign);
            (dy * x[a] - dx * y[a], -dy * 256, dx * 256)
        };
        let (mut w0, x0, y0) = side(1, 2);
        let (mut w1, x1, y1) = side(2, 0);
        let (mut w2, x2, y2) = side(0, 1);
        let by = 1.0 / (area * sign) as f32;
        let [a, b, c] = corners.map(|corner| corner.near);
        let (ab, ac) = ((b - a) * by, (c - a) * by);
        let near_x = x1 as f32 * ab + x2 as f32 * ac;
        let (least, most) = (a.min(b).min(c), a.max(b).max(c));
        for row in rows.0..=rows.1 {
            let first = row as usize * self.width;
            let cells = &self.cells[first + columns.0 as usize..=first + columns.1 as usize];
            let (mut e0, mut e1, mut e2) = (w0, w1, w2);
            let mut near = a + e1 as f32 * ab + e2 as f32 * ac;
            for cell in cells {
                if (e0 | e1 | e2) >= 0 {
                    Self::put(cell, near.clamp(least, most), number);
                }
                e0 += x0;
                e1 += x1;
                e2 += x2;
                near += near_x;
            }
            w0 += y0;
            w1 += y1;
            w2 += y2;
        }
    }

    /// The pixels whose middles it may cover, first and last of the columns
    /// and rows; none for most triangles of a large model.
    #[inline(always)]
    fn pixels(&self, x: &[i32; 3], y: &[i32; 3]) -> Option<((i32, i32), (i32, i32))> {
        let ends = |at: &[i32; 3], size: usize| {
            let least = at[0].min(at[1]).min(at[2]);
            let most = at[0].max(at[1]).max(at[2]);
            ((least + HALF - 1) >> 8).max(0)..((most - HALF) >> 8).min(size as i32 - 1) + 1
        };
        let (columns, rows) = (ends(x, self.width), ends(y, self.height));
        (columns.start < columns.end && rows.start < rows.end)
            .then_some(((columns.start, columns.end - 1), (rows.start, rows.end - 1)))
    }

    /// The large ones, each processor its own rows of all of them.
    pub fn large(&self, all: &[Large]) {
        if all.is_empty() {
            return;
        }
        let all: Vec<_> = all.par_iter().filter_map(|one| self.prepared(one)).collect();
        (0..self.height.div_ceil(ROWS)).into_par_iter().for_each(|band| {
            let rows = band * ROWS..((band + 1) * ROWS).min(self.height);
            for one in &all {
                for y in rows.start.max(one.rows.start)..rows.end.min(one.rows.end) {
                    self.row_of(one, y);
                }
            }
        });
    }

    fn prepared(&self, one: &Large) -> Option<Prepared> {
        let x = one.corners.map(|corner| i64::from(fixed(corner.x)));
        let y = one.corners.map(|corner| i64::from(fixed(corner.y)));
        let area = (x[1] - x[0]) * (y[2] - y[0]) - (x[2] - x[0]) * (y[1] - y[0]);
        if area == 0 {
            return None;
        }
        let (columns, rows) = self.pixels(&x.map(|x| x as i32), &y.map(|y| y as i32))?;
        let sign = area.signum();
        let sides = [(1, 2), (2, 0), (0, 1)].map(|(a, b)| {
            let (dx, dy) = ((x[b] - x[a]) * sign, (y[b] - y[a]) * sign);
            let half = i64::from(HALF);
            [dy * (x[a] - half) - dx * (y[a] - half), -dy * 256, dx * 256]
        });
        let [a, b, c] = one.corners.map(|corner| f64::from(corner.near));
        let by = 1.0 / (area * sign) as f64;
        let (ab, ac) = ((b - a) * by, (c - a) * by);
        let near = [0, 1, 2].map(|at| sides[1][at] as f64 * ab + sides[2][at] as f64 * ac);
        Some(Prepared {
            sides,
            near: [a + near[0], near[1], near[2]],
            ends: (a.min(b).min(c) as f32, a.max(b).max(c) as f32),
            columns: columns.0 as usize..columns.1 as usize + 1,
            rows: rows.0 as usize..rows.1 as usize + 1,
            number: one.number,
        })
    }

    fn row_of(&self, one: &Prepared, y: usize) {
        let (mut first, mut last) = (one.columns.start as i64, one.columns.end as i64 - 1);
        for [origin, by_x, by_y] in one.sides {
            let at = origin + by_y * y as i64;
            // at + by_x · x ≥ 0, solved for x.
            match by_x.signum() {
                0 if at < 0 => return,
                0 => {}
                1 => first = first.max((-at + by_x - 1).div_euclid(by_x)),
                _ => last = last.min(at.div_euclid(-by_x)),
            }
        }
        if first > last {
            return;
        }
        let cells = &self.row(y)[first as usize..=last as usize];
        let (least, most) = one.ends;
        let start = one.near[0] + one.near[2] * y as f64 + one.near[1] * first as f64;
        for (at, cell) in cells.iter().enumerate() {
            let near = (start + one.near[1] * at as f64) as f32;
            Self::put(cell, near.clamp(least, most), one.number);
        }
    }
}

struct Prepared {
    /// Each side at the first pixel, and what a pixel right and down adds.
    sides: [[i64; 3]; 3],
    near: [f64; 3],
    ends: (f32, f32),
    columns: Range<usize>,
    rows: Range<usize>,
    number: u32,
}

#[inline(always)]
fn fixed(value: f32) -> i32 {
    (value * STEPS).round_ties_even() as i32
}

/// What a line covers of the pixels it goes by, 0 to 1, with how near it is
/// there.
pub fn line(
    [a, b]: [Corner; 2],
    width: f32,
    size: (usize, usize),
    mut put: impl FnMut(usize, usize, f32, f32),
) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let span = (dx * dx + dy * dy).sqrt();
    if span < 1.0 {
        // Of a fine mesh every line is one of these: as much of the pixel it
        // is in as it is long.
        let (x, y) = ((a.x + b.x) * 0.5, (a.y + b.y) * 0.5);
        if x >= 0.0 && y >= 0.0 && x < size.0 as f32 && y < size.1 as f32 {
            put(x as usize, y as usize, span * width.min(1.0), (a.near + b.near) * 0.5);
        }
        return;
    }
    let reach = width * 0.5 + 0.5;
    let along = (dx / span, dy / span);
    let is_steep = dy.abs() > dx.abs();
    // Along the longer way pixel by pixel, a few across at each.
    let (from, to, slope) = if is_steep { (a.y, b.y, dx / dy) } else { (a.x, b.x, dy / dx) };
    let across = reach * (slope * slope + 1.0).sqrt();
    let (long, wide) = if is_steep { (size.1, size.0) } else { size };
    let first = (from.min(to) - 0.5).ceil().max(0.0) as usize;
    let last = (from.max(to) - 0.5).floor().min(long as f32 - 1.0);
    if last < first as f32 {
        return;
    }
    let start = if is_steep { a.x } else { a.y };
    for step in first..=last as usize {
        let middle = start + (step as f32 + 0.5 - from) * slope;
        let least = (middle - across - 0.5).ceil().max(0.0);
        let most = (middle + across - 0.5).floor().min(wide as f32 - 1.0);
        if most < least {
            continue;
        }
        for side in least as usize..=most as usize {
            let (x, y) = if is_steep { (side, step) } else { (step, side) };
            let (px, py) = (x as f32 + 0.5 - a.x, y as f32 + 0.5 - a.y);
            let off = (px * along.1 - py * along.0).abs();
            let cover = (reach - off).min(1.0);
            if cover > 0.0 {
                let part = ((px * along.0 + py * along.1) / span).clamp(0.0, 1.0);
                put(x, y, cover, a.near + (b.near - a.near) * part);
            }
        }
    }
}
