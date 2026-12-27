//! A picture in memory, and its halves: what is drawn small is drawn from a
//! small one, or it would glitter.

use overterm_pictures::Bitmap;

/// Red, green, blue and alpha a pixel, the colours multiplied by the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub levels: Vec<Level>,
    pub has_alpha: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Level {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<[u8; 4]>,
}

impl Pixels {
    /// All of its halves are made here.
    pub fn of(bitmap: Bitmap) -> Self {
        let Bitmap { width, height, rgba } = bitmap;
        let has_alpha = rgba.iter().any(|pixel| pixel[3] != 255);
        let mut levels = vec![Level { width, height, rgba }];
        while let Some(last) = levels.last()
            && last.width.max(last.height) > 32
        {
            levels.push(last.half());
        }
        Self { levels, has_alpha }
    }

    pub fn size(&self) -> (usize, usize) {
        (self.levels[0].width, self.levels[0].height)
    }
}

impl Level {
    fn half(&self) -> Self {
        let (width, height) = (self.width.div_ceil(2), self.height.div_ceil(2));
        let mut rgba = Vec::with_capacity(width * height);
        for y in 0..height {
            let row = |y: usize| {
                let first = y.min(self.height - 1) * self.width;
                &self.rgba[first..first + self.width]
            };
            let rows = [row(y * 2), row(y * 2 + 1)];
            for x in 0..width {
                let (left, right) = (x * 2, (x * 2 + 1).min(self.width - 1));
                let four = [rows[0][left], rows[0][right], rows[1][left], rows[1][right]];
                rgba.push(std::array::from_fn(|part| {
                    let sum: u32 = four.iter().map(|pixel| u32::from(pixel[part])).sum();
                    ((sum + 2) / 4) as u8
                }));
            }
        }
        Self { width, height, rgba }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_half_is_the_mean_of_four() {
        let rgba = (0..64 * 48).map(|at| [(at % 2 * 200) as u8, 0, 0, 255]).collect();
        let mut bitmap = Bitmap { width: 64, height: 48, rgba };
        let pixels = Pixels::of(bitmap.clone());
        assert!(!pixels.has_alpha);
        assert_eq!(pixels.levels.len(), 2);
        let half = &pixels.levels[1];
        assert_eq!((half.width, half.height), (32, 24));
        assert!(half.rgba.iter().all(|pixel| *pixel == [100, 0, 0, 255]));
        bitmap.rgba[9] = [100, 50, 0, 128];
        assert!(Pixels::of(bitmap).has_alpha);
    }
}
