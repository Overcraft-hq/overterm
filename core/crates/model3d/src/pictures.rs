//! The pictures a model lays over its surfaces, as pixels.

use std::collections::HashMap;
use std::io::Cursor;

use crate::limits::Limits;
use crate::model::Texture;

/// A picture's most pixels as it is written: 16,384 square.
const PIXELS: u64 = 1 << 28;

/// Each picture read once.
pub(crate) struct Shelf<'a> {
    limits: &'a Limits,
    pub textures: Vec<Texture>,
    known: HashMap<String, Option<usize>>,
    bytes: usize,
}

impl<'a> Shelf<'a> {
    pub fn new(limits: &'a Limits) -> Self {
        Self { limits, textures: Vec::new(), known: HashMap::new(), bytes: 0 }
    }

    /// The picture's number in `textures`; none when it can't be had.
    pub fn add(&mut self, key: &str, read: impl FnOnce() -> Option<Vec<u8>>) -> Option<usize> {
        if let Some(found) = self.known.get(key) {
            return *found;
        }
        let index = (self.textures.len() < self.limits.textures)
            .then(read)
            .flatten()
            .and_then(|bytes| decode(&bytes, self.limits.texture_pixels))
            .filter(|texture| self.bytes + texture.rgba.len() <= self.limits.texture_bytes)
            .map(|texture| {
                self.bytes += texture.rgba.len();
                self.textures.push(texture);
                self.textures.len() - 1
            });
        self.known.insert(key.to_string(), index);
        index
    }
}

fn decode(bytes: &[u8], longest: u32) -> Option<Texture> {
    // A TGA has no sign of its own: it is what nothing else is.
    let format = image::guess_format(bytes).unwrap_or(image::ImageFormat::Tga);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(PIXELS * 4);
    let mut size = image::ImageReader::with_format(Cursor::new(bytes), format);
    size.limits(limits.clone());
    let (width, height) = size.into_dimensions().ok()?;
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > PIXELS {
        return None;
    }
    let mut reader = image::ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    let picture =
        if width.max(height) > longest { picture.thumbnail(longest, longest) } else { picture }
            .into_rgba8();
    let (width, height) = picture.dimensions();
    Some(Texture { width, height, rgba: picture.into_raw() })
}
