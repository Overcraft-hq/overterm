//! A picture's file made into pixels. The file comes from anywhere: what it
//! says of its size is held against limits before anything is made of it.
//! Only the process that reads calls this, which ends with it if a decoder
//! has a mistake that a damaged file finds.

use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits, imageops};

use crate::bitmap::Bitmap;
use crate::coding::Coding;
use crate::fonts::Fonts;
use crate::{moving, svg};

/// A file may have so many bytes: as today's app.
pub const FILE: u64 = 100 << 20;

/// A picture has at most so many pixels, whatever is kept of it.
pub(crate) const PIXELS: u64 = 150_000_000;

/// What reading one may take at once.
const MEMORY: u64 = 1 << 30;

/// The longer side of what is kept: more than a screen has.
pub const SIDE: u32 = 4096;

/// One that moves has at most so many pixels: a few moments of it are held.
pub(crate) const MOVING: u64 = 16_000_000;

/// What is read of a file.
#[derive(Debug)]
pub(crate) struct Picture {
    /// The first of it, if it moves.
    pub bitmap: Bitmap,
    /// As the file says, turned the way it is shown.
    pub size: (u32, u32),
    /// And may be played.
    pub does_move: bool,
    pub note: Option<&'static str>,
}

/// A sentence for the person, always.
pub(crate) type Result<T> = std::result::Result<T, String>;

pub(crate) const DAMAGED: &str = "This image can't be shown.";

pub(crate) fn decode(bytes: &[u8], coding: Coding, fonts: &dyn Fonts) -> Result<Picture> {
    match coding {
        Coding::Svg => svg::read(bytes, fonts),
        #[cfg(target_os = "macos")]
        Coding::Heic => crate::heic::read(bytes),
        _ => raster(bytes, coding),
    }
}

/// Before anything is made of it.
pub(crate) fn check_size(width: u32, height: u32) -> Result<u64> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 {
        return Err(DAMAGED.to_owned());
    }
    if pixels > PIXELS {
        return Err(format!("Too large to preview here ({width} × {height} px)."));
    }
    Ok(pixels)
}

fn format(coding: Coding) -> Option<ImageFormat> {
    Some(match coding {
        Coding::Png => ImageFormat::Png,
        Coding::Jpeg => ImageFormat::Jpeg,
        Coding::Gif => ImageFormat::Gif,
        Coding::Webp => ImageFormat::WebP,
        Coding::Tiff => ImageFormat::Tiff,
        Coding::Bmp => ImageFormat::Bmp,
        Coding::Ico => ImageFormat::Ico,
        Coding::Heic | Coding::Svg => return None,
    })
}

pub(crate) fn limits() -> Limits {
    let mut limits = Limits::default();
    limits.max_alloc = Some(MEMORY);
    limits
}

fn failed(error: ImageError) -> String {
    match error {
        ImageError::Limits(_) => "Too large to preview here.".to_owned(),
        ImageError::Unsupported(_) => {
            "This image is written in a way that can't be shown here.".to_owned()
        }
        _ => DAMAGED.to_owned(),
    }
}

fn raster(bytes: &[u8], coding: Coding) -> Result<Picture> {
    let format = format(coding).ok_or(DAMAGED)?;
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits());
    let mut decoder = reader.into_decoder().map_err(failed)?;
    let (width, height) = decoder.dimensions();
    let pixels = check_size(width, height)?;
    let orientation = decoder.orientation().ok();
    let profile = decoder.icc_profile().ok().flatten();
    let mut image = DynamicImage::from_decoder(decoder).map_err(failed)?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let size = (image.width(), image.height());
    let bitmap = ready(image, profile.as_deref());
    let does_move = moving::does_move(bytes, coding);
    let is_small = pixels <= MOVING;
    Ok(Picture {
        bitmap,
        size,
        does_move: does_move && is_small,
        note: (does_move && !is_small)
            .then_some("Too large to be played: this is its first picture."),
    })
}

/// In the screen's colours, and no larger than what is kept.
fn ready(image: DynamicImage, profile: Option<&[u8]>) -> Bitmap {
    let image = if image.width().max(image.height()) > SIDE {
        let by = f64::from(SIDE) / f64::from(image.width().max(image.height()));
        let side = |side: u32| ((f64::from(side) * by).round() as u32).max(1);
        // Of a large picture: the mean of what falls together.
        imageops::thumbnail(&image.to_rgba8(), side(image.width()), side(image.height()))
    } else {
        image.into_rgba8()
    };
    finished(image, profile)
}

pub(crate) fn finished(mut image: image::RgbaImage, profile: Option<&[u8]>) -> Bitmap {
    if let Some(profile) = profile {
        in_screen_colors(&mut image, profile);
    }
    Bitmap::multiplied(image.width() as usize, image.height() as usize, image.as_raw())
}

/// Left as it is where the profile can't be read, or is of ink.
fn in_screen_colors(image: &mut image::RgbaImage, profile: &[u8]) {
    use moxcms::{ColorProfile, DataColorSpace, Layout, TransformOptions};
    let Ok(profile) = ColorProfile::new_from_slice(profile) else { return };
    if profile.color_space != DataColorSpace::Rgb {
        return;
    }
    let screen = ColorProfile::new_srgb();
    let options = TransformOptions::default();
    let transform = profile.create_transform_8bit(Layout::Rgba, &screen, Layout::Rgba, options);
    let Ok(transform) = transform else { return };
    let row = image.width() as usize * 4;
    let mut from = vec![0; row];
    for to in image.chunks_exact_mut(row) {
        from.copy_from_slice(to);
        if transform.transform(&from, to).is_err() {
            to.copy_from_slice(&from);
        }
    }
}

#[cfg(test)]
mod tests {
    use image::{Rgba, RgbaImage};

    use super::*;
    use crate::fonts::NoFonts;

    fn read(bytes: &[u8], coding: Coding) -> Result<Picture> {
        decode(bytes, coding, &NoFonts)
    }

    fn written(image: &RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        let image = DynamicImage::ImageRgba8(image.clone());
        let image = if format == ImageFormat::Jpeg { image.to_rgb8().into() } else { image };
        image.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    /// A few bytes that say they are a picture of 60,000 × 60,000.
    #[test]
    fn a_picture_that_would_fill_the_memory_is_refused_before() {
        let mut bytes = written(&RgbaImage::new(1, 1), ImageFormat::Bmp);
        bytes[18..22].copy_from_slice(&60_000u32.to_le_bytes());
        bytes[22..26].copy_from_slice(&60_000u32.to_le_bytes());
        let started = std::time::Instant::now();
        let why = read(&bytes, Coding::Bmp).unwrap_err();
        assert!(why.starts_with("Too large to preview here"), "{why}");
        assert!(started.elapsed() < std::time::Duration::from_secs(1));
        assert_eq!(
            check_size(20_000, 10_000).unwrap_err(),
            "Too large to preview here (20000 × 10000 px)."
        );
    }

    #[test]
    fn a_large_one_is_kept_smaller_and_says_its_own_size() {
        let image = RgbaImage::from_pixel(5000, 100, Rgba([9, 9, 9, 255]));
        let read = read(&written(&image, ImageFormat::Png), Coding::Png).unwrap();
        assert_eq!(read.size, (5000, 100));
        assert_eq!((read.bitmap.width, read.bitmap.height), (4096, 82));
    }

    /// Bytes of an Exif block that says: turned by a quarter.
    #[test]
    fn a_photo_stands_as_it_was_taken() {
        let half_red = RgbaImage::from_fn(40, 30, |x, _| {
            if x < 20 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) }
        });
        let jpeg = written(&half_red, ImageFormat::Jpeg);
        let mut exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        let length = (exif.len() - 2) as u16;
        exif[2..4].copy_from_slice(&length.to_be_bytes());
        let turned = [&jpeg[..2], &exif, &jpeg[2..]].concat();
        let read = read(&turned, Coding::Jpeg).unwrap();
        assert_eq!(read.size, (30, 40));
        let top = read.bitmap.rgba[30 * 5 + 15];
        assert!(top[0] > 200 && top[2] < 50, "the left is above: {top:?}");
    }

    /// A profile whose red is the screen's green, and the other way round.
    #[test]
    fn a_picture_with_colours_of_its_own_is_shown_in_the_screens() {
        let mut profile = moxcms::ColorProfile::new_srgb();
        std::mem::swap(&mut profile.red_colorant, &mut profile.green_colorant);
        let profile = profile.encode().unwrap();
        let red = RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255]));
        let shown = finished(red.clone(), Some(&profile)).rgba[0];
        assert!(shown[0] < 30 && shown[1] > 225, "{shown:?}");
        assert_eq!(finished(red, Some(b"none")).rgba[0], [255, 0, 0, 255]);
    }
}
