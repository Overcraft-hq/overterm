//! A picture in memory, and its halves: what is drawn small is drawn from a
//! small one, or it would glitter.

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
    /// From bytes whose colours aren't multiplied: red, green, blue, alpha.
    pub fn new(width: usize, height: usize, bytes: &[u8]) -> Self {
        let mut has_alpha = false;
        let rgba = bytes.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| {
            if a == 255 {
                return [r, g, b, a];
            }
            has_alpha = true;
            let by = |value: u8| ((u32::from(value) * u32::from(a) + 127) / 255) as u8;
            [by(r), by(g), by(b), a]
        });
        let rgba = rgba.collect();
        Self::halved(Level { width, height, rgba }, has_alpha)
    }

    /// From colours that are multiplied already.
    pub fn of_multiplied(width: usize, height: usize, bytes: &[u8]) -> Self {
        let rgba = bytes.as_chunks::<4>().0.to_vec();
        let has_alpha = rgba.iter().any(|pixel| pixel[3] != 255);
        Self::halved(Level { width, height, rgba }, has_alpha)
    }

    fn halved(whole: Level, has_alpha: bool) -> Self {
        debug_assert_eq!(whole.rgba.len(), whole.width * whole.height);
        let mut levels = vec![whole];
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
        let bytes: Vec<u8> =
            (0..64 * 48).flat_map(|at| [(at % 2 * 200) as u8, 0, 0, 255]).collect();
        let pixels = Pixels::new(64, 48, &bytes);
        assert!(!pixels.has_alpha);
        assert_eq!(pixels.levels.len(), 2);
        let half = &pixels.levels[1];
        assert_eq!((half.width, half.height), (32, 24));
        assert!(half.rgba.iter().all(|pixel| *pixel == [100, 0, 0, 255]));
    }

    #[test]
    fn colours_are_multiplied_by_how_much_there_is() {
        let pixels = Pixels::new(2, 1, &[200, 100, 0, 128, 255, 255, 255, 0]);
        assert!(pixels.has_alpha);
        assert_eq!(pixels.levels[0].rgba, [[100, 50, 0, 128], [0, 0, 0, 0]]);
    }
}
