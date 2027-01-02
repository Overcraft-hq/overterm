use image::imageops::{FilterType, resize};
use image::{ExtendedColorType, ImageEncoder as _, RgbaImage};

/// The sizes macOS asks for, each by its name in the file: as large as they are
/// shown, and twice that for a screen with small points.
const SIZES: [(&[u8; 4], u32); 8] = [
    (b"ic11", 32),
    (b"ic12", 64),
    (b"ic07", 128),
    (b"ic13", 256),
    (b"ic08", 256),
    (b"ic14", 512),
    (b"ic09", 512),
    (b"ic10", 1024),
];

/// The icon file, from the shipped app's drawing.
pub fn of(drawing: &[u8]) -> Result<Vec<u8>, String> {
    let drawing = image::load_from_memory(drawing).map_err(|error| error.to_string())?.into_rgba8();
    if drawing.dimensions() != (1024, 1024) {
        return Err(format!("it is {:?}, and not 1024 by 1024", drawing.dimensions()));
    }
    let light = turned(drawing);
    let mut entries = Vec::new();
    for (name, size) in SIZES {
        let small = resize(&light, size, size, FilterType::Lanczos3);
        let mut picture = Vec::new();
        image::codecs::png::PngEncoder::new(&mut picture)
            .write_image(small.as_raw(), size, size, ExtendedColorType::Rgba8)
            .map_err(|error| error.to_string())?;
        entries.extend_from_slice(name);
        entries.extend_from_slice(&length(picture.len())?);
        entries.extend_from_slice(&picture);
    }
    let whole = length(entries.len())?;
    Ok([b"icns".as_slice(), &whole, &entries].concat())
}

/// Of a part, with its name and this number.
fn length(bytes: usize) -> Result<[u8; 4], String> {
    u32::try_from(bytes + 8).map(u32::to_be_bytes).map_err(|error| error.to_string())
}

/// What is dark is light and the other way round, and what has a colour keeps
/// it: beside the shipped app's in the Dock nobody takes one for the other.
fn turned(mut drawing: RgbaImage) -> RgbaImage {
    for pixel in drawing.pixels_mut() {
        let [r, g, b, _] = pixel.0;
        let is_colored = r.max(g).max(b) - r.min(g).min(b) > 60;
        if !is_colored {
            pixel.0[..3].iter_mut().for_each(|it| *it = 255 - *it);
        }
    }
    drawing
}

#[cfg(test)]
mod tests {
    use super::*;

    const SHIPPED: &[u8] = include_bytes!("../../../../Resources/AppIcon.png");

    #[test]
    fn it_has_every_size_and_is_light() {
        let made = of(SHIPPED).unwrap();
        assert_eq!((&made[..4], made.len()), (&b"icns"[..], number(&made[4..])));
        let (mut rest, mut sizes) = (&made[8..], Vec::new());
        while !rest.is_empty() {
            let (one, more) = rest.split_at(number(&rest[4..]));
            let picture = image::load_from_memory(&one[8..]).unwrap().into_rgba8();
            let size = picture.width();
            // The ground is light, the corner outside of it is nothing.
            let ground = picture.get_pixel(size / 2, size / 16).0;
            assert!(ground[..3].iter().all(|it| *it > 200) && ground[3] == 255, "{ground:?}");
            assert_eq!(picture.get_pixel(0, 0).0[3], 0);
            sizes.push(size);
            rest = more;
        }
        assert_eq!(sizes, SIZES.map(|it| it.1));
        assert!(of(b"no picture").is_err());
    }

    fn number(bytes: &[u8]) -> usize {
        u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize
    }
}
