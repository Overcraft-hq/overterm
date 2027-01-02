/// Red, green, blue and alpha a pixel, the colours multiplied by the last; the
/// first is above on the left.
#[derive(Clone, PartialEq, Eq)]
pub struct Bitmap {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<[u8; 4]>,
}

impl Bitmap {
    /// From bytes whose colours aren't multiplied: red, green, blue, alpha.
    pub(crate) fn multiplied(width: usize, height: usize, bytes: &[u8]) -> Self {
        let rgba = bytes.as_chunks::<4>().0.iter().map(|&[r, g, b, a]| {
            if a == 255 {
                return [r, g, b, a];
            }
            let by = |value: u8| ((u32::from(value) * u32::from(a) + 127) / 255) as u8;
            [by(r), by(g), by(b), a]
        });
        Self::new(width, height, rgba.collect())
    }

    pub(crate) fn new(width: usize, height: usize, rgba: Vec<[u8; 4]>) -> Self {
        debug_assert_eq!(rgba.len(), width * height);
        Self { width, height, rgba }
    }
}

/// Without the pixels.
impl std::fmt::Debug for Bitmap {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Bitmap({} × {})", self.width, self.height)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_multiplied_by_how_much_there_is() {
        let bitmap = Bitmap::multiplied(2, 1, &[200, 100, 0, 128, 255, 255, 255, 0]);
        assert_eq!(bitmap.rgba, [[100, 50, 0, 128], [0, 0, 0, 0]]);
    }
}
