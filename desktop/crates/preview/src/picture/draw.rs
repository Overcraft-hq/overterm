//! A picture drawn for exactly the pixels of its view. The graphics card
//! would take one point of many when it is small, and blur it when it is
//! large.

use std::sync::Arc;

use rayon::prelude::*;

use super::pixels::Pixels;
use super::place::Place;
use crate::bitmap::Bitmap;
use crate::surface::{Draws, Step};
use crate::threads::on_threads;

#[derive(Debug, Clone)]
pub(crate) struct Shown {
    pub pixels: Arc<Pixels>,
    pub place: Place,
    /// Around it, and the two of the board behind what is transparent.
    pub ground: [u8; 3],
    pub board: [[u8; 3]; 2],
    /// Pixels for each of the interface's.
    pub factor: f32,
}

impl PartialEq for Shown {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.pixels, &other.pixels)
            && (self.place, self.ground, self.board, self.factor)
                == (other.place, other.ground, other.board, other.factor)
    }
}

/// A square of the board, in the interface's pixels.
const SQUARE: f64 = 8.0;

/// Where along one side a pixel of the view lies in the picture.
#[derive(Clone, Copy)]
struct Spot {
    /// The two of the picture's it is between, and how far to the second, of
    /// 256.
    at: [u32; 2],
    share: u32,
    /// Whether it is on an odd square.
    is_odd: bool,
}

/// The view's pixels the picture covers, from the first of them on.
fn spots(
    count: usize,
    pixel: f64,
    corner: f64,
    scale: f64,
    size: f64,
    kept: usize,
) -> (usize, Vec<Spot>) {
    // One of the view's pixels in those that are kept.
    let step = pixel / scale * kept as f64 / size;
    let mut first = count;
    let mut spots = Vec::new();
    for number in 0..count {
        let off = (number as f64 + 0.5) * pixel - corner;
        let at = off / scale;
        if at < 0.0 || at >= size {
            continue;
        }
        first = first.min(number);
        let place = at * kept as f64 / size - 0.5;
        let lower = place.floor();
        let mut share = place - lower;
        if step < 1.0 {
            // Larger than it is: its pixels are squares with sharp sides, and
            // only what a side goes through is mixed.
            share = ((share - 0.5) / step + 0.5).clamp(0.0, 1.0);
        }
        let most = kept as i64 - 1;
        let clamp = |at: i64| at.clamp(0, most) as u32;
        spots.push(Spot {
            at: [clamp(lower as i64), clamp(lower as i64 + 1)],
            share: (share * 256.0).round() as u32,
            is_odd: (off / SQUARE) as i64 % 2 != 0,
        });
    }
    (first, spots)
}

fn draw(shown: &Shown, (width, height): (usize, usize), share: f32) -> Bitmap {
    let pixel = 1.0 / f64::from(shown.factor * share);
    let (scale, corner, size) = (shown.place.scale(), shown.place.corner(), shown.place.size());
    let levels = &shown.pixels.levels;
    // The one that has a little more than is needed.
    let level = levels.partition_point(|level| level.width as f64 * pixel >= size[0] * scale);
    let level = &levels[level.saturating_sub(1)];
    let (left, columns) = spots(width, pixel, corner[0], scale, size[0], level.width);
    let (top, rows) = spots(height, pixel, corner[1], scale, size[1], level.height);
    let opaque = |[r, g, b]: [u8; 3]| [b, g, r, 255];
    let ground = opaque(shown.ground);
    let mut bgra = vec![0; width * height * 4];
    bgra.par_chunks_exact_mut(width * 4).enumerate().for_each(|(number, line)| {
        let line = line.as_chunks_mut::<4>().0;
        line.fill(ground);
        let Some(row) = number.checked_sub(top).and_then(|number| rows.get(number)) else { return };
        let lines = row.at.map(|at| {
            let first = at as usize * level.width;
            &level.rgba[first..first + level.width]
        });
        for (to, column) in line[left..].iter_mut().zip(&columns) {
            let [a, b] = lines.map(|line| {
                let [a, b] = column.at.map(|at| line[at as usize]);
                mix(a.map(u32::from), b.map(u32::from), column.share)
            });
            // Rounded once, at the end.
            let color = mix(a, b, row.share);
            let color: [u8; 4] = color.map(|part| ((part + (1 << 15)) >> 16) as u8);
            let color = if color[3] == 255 {
                color
            } else {
                let under = shown.board[usize::from(row.is_odd != column.is_odd)];
                let left = 255 - u32::from(color[3]);
                let over = |part: usize| {
                    let under = (u32::from(under[part]) * left + 127) / 255;
                    (u32::from(color[part]) + under).min(255) as u8
                };
                [over(0), over(1), over(2), 255]
            };
            *to = [color[2], color[1], color[0], 255];
        }
    });
    Bitmap { width, height, bgra }
}

/// 256 times as much.
#[inline(always)]
fn mix(a: [u32; 4], b: [u32; 4], share: u32) -> [u32; 4] {
    std::array::from_fn(|part| a[part] * (256 - share) + b[part] * share)
}

pub(crate) struct Drawer;

impl Draws for Drawer {
    type View = Shown;

    fn frame(&mut self, view: &Shown, size: (usize, usize), share: f32) -> Bitmap {
        on_threads(|| draw(view, size, share))
    }

    fn refine(&mut self, view: &Shown, size: (usize, usize), _: usize, is_whole: bool) -> Step {
        // The same again, unless pixels were spared.
        Step::Last((!is_whole).then(|| on_threads(|| draw(view, size, 1.0))))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUND: [u8; 3] = [1, 2, 3];

    fn shown(size: (u32, u32), pixel: impl Fn(u32, u32) -> [u8; 4]) -> Shown {
        let rgba = (0..size.1)
            .flat_map(|y| (0..size.0).map(move |x| (x, y)))
            .map(|(x, y)| pixel(x, y))
            .collect();
        let (width, height) = (size.0 as usize, size.1 as usize);
        Shown {
            pixels: Arc::new(Pixels::of(overterm_pictures::Bitmap { width, height, rgba })),
            place: Place::new(size),
            ground: GROUND,
            board: [[40; 3], [60; 3]],
            factor: 1.0,
        }
    }

    fn at(picture: &Bitmap, x: usize, y: usize) -> [u8; 3] {
        let pixel = &picture.bgra[(y * picture.width + x) * 4..][..4];
        assert_eq!(pixel[3], 255);
        [pixel[2], pixel[1], pixel[0]]
    }

    fn chess(x: u32, y: u32) -> [u8; 4] {
        if (x + y).is_multiple_of(2) { [255, 255, 255, 255] } else { [0, 0, 0, 255] }
    }

    #[test]
    fn in_its_own_size_each_pixel_is_as_it_was() {
        let mut shown = shown((20, 10), |x, y| [x as u8 * 10, y as u8 * 20, 7, 255]);
        shown.place.set_view([60.0, 50.0]);
        let picture = draw(&shown, (60, 50), 1.0);
        for (x, y) in [(0, 0), (19, 9), (7, 3)] {
            assert_eq!(at(&picture, 20 + x, 20 + y), [x as u8 * 10, y as u8 * 20, 7]);
        }
        for (x, y) in [(19, 20), (40, 20), (20, 19), (20, 30)] {
            assert_eq!(at(&picture, x, y), GROUND, "beside it");
        }
    }

    #[test]
    fn enlarged_its_pixels_are_squares() {
        let mut shown = shown((8, 8), chess);
        shown.place.set_view([80.0, 80.0]);
        shown.place.zoom(10.0, [40.0, 40.0]);
        let picture = draw(&shown, (80, 80), 1.0);
        for y in 0..80 {
            for x in 0..80 {
                let wanted = chess(x as u32 / 10, y as u32 / 10)[0];
                assert_eq!(at(&picture, x, y), [wanted; 3], "{x} {y}");
            }
        }
    }

    #[test]
    fn small_it_is_the_mean_of_what_it_was() {
        // Every other pixel white: any single one of them would be wrong.
        let mut shown = shown((512, 512), chess);
        shown.place.set_view([124.0, 124.0]);
        let picture = draw(&shown, (124, 124), 1.0);
        for (x, y) in [(20, 20), (62, 62), (100, 31)] {
            let [value, ..] = at(&picture, x, y);
            assert!((126..=129).contains(&value), "{value}");
        }
    }

    #[test]
    fn behind_what_is_transparent_there_is_a_board() {
        let mut shown = shown((32, 32), |x, _| if x < 16 { [255, 0, 0, 255] } else { [0; 4] });
        shown.place.set_view([32.0, 32.0]);
        shown.place.actual_size();
        let picture = draw(&shown, (32, 32), 1.0);
        assert_eq!(at(&picture, 4, 4), [255, 0, 0]);
        assert_eq!(at(&picture, 20, 4), [40; 3]);
        assert_eq!(at(&picture, 28, 4), [60; 3]);
        assert_eq!(at(&picture, 20, 12), [60; 3]);
    }

    #[test]
    fn with_two_pixels_for_one_it_covers_twice_as_many() {
        let mut shown = shown((10, 10), |_, _| [200, 0, 0, 255]);
        shown.factor = 2.0;
        shown.place.set_view([40.0, 40.0]);
        let picture = draw(&shown, (80, 80), 1.0);
        assert_eq!((at(&picture, 30, 30), at(&picture, 49, 49)), ([200, 0, 0], [200, 0, 0]));
        assert_eq!((at(&picture, 29, 30), at(&picture, 50, 49)), (GROUND, GROUND));
        // Half the pixels, the same place.
        let coarse = draw(&shown, (40, 40), 0.5);
        assert_eq!((at(&coarse, 15, 15), at(&coarse, 14, 15)), ([200, 0, 0], GROUND));
    }
}
