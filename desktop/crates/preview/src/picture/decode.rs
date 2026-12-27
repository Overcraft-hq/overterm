//! A picture's file made into pixels. The file comes from anywhere: what it
//! says of its size is held against limits before anything is made of it, and
//! one is read at a time. Never on the interface's thread.

use std::fs::File;
use std::io::{Cursor, Read as _};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::LoopCount;
use image::{
    AnimationDecoder as _, DynamicImage, ImageDecoder, ImageError, ImageFormat, ImageReader,
    Limits, imageops,
};

use super::coding::Coding;
use super::pixels::Pixels;
use super::svg;

/// A file may have so many bytes: as today's app.
pub const FILE: u64 = 100 << 20;

/// A picture has at most so many pixels, whatever is kept of it.
const PIXELS: u64 = 150_000_000;

/// What reading one may take at once.
const MEMORY: u64 = 1 << 30;

/// The longer side of what is kept: more than a screen has.
pub const SIDE: u32 = 4096;

/// One that moves has at most so many pixels: a few frames of it are held.
const MOVING: u64 = 16_000_000;

#[derive(Debug, Clone)]
pub struct Decoded {
    /// The first of it, if it moves.
    pub pixels: Arc<Pixels>,
    /// As the file says, turned the way it is shown.
    pub size: (u32, u32),
    pub bytes: u64,
    /// Its file again, to be played.
    pub moves: Option<Moves>,
    pub note: Option<&'static str>,
}

#[derive(Debug, Clone)]
pub struct Moves {
    pub(super) file: Arc<Vec<u8>>,
    pub(super) coding: Coding,
    pub(super) profile: Option<Arc<Vec<u8>>>,
}

/// A sentence for the person, always.
pub type Result<T> = std::result::Result<T, String>;

pub(super) const DAMAGED: &str = "This image can't be shown.";

pub fn read(path: &Path, extension: &str, otherwise: Coding) -> Result<Decoded> {
    // Several at once would take as many times the memory.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let unread = |_| "The file can't be read.".to_owned();
    // Asked first: opening a pipe waits for somebody to write in it.
    let about = std::fs::metadata(path).map_err(unread)?;
    if !about.is_file() {
        return Err("Not a regular file.".to_owned());
    }
    let too_large =
        |bytes| format!("Too large to preview here ({}).", overterm_model3d::size(bytes));
    if about.len() > FILE {
        return Err(too_large(about.len()));
    }
    let mut bytes = Vec::with_capacity(about.len() as usize);
    let mut file = File::open(path).map_err(unread)?.take(FILE + 1);
    file.read_to_end(&mut bytes).map_err(unread)?;
    if bytes.len() as u64 > FILE {
        return Err(too_large(bytes.len() as u64));
    }
    let coding = Coding::of(extension, &bytes[..bytes.len().min(4096)]).unwrap_or(otherwise);
    decode(bytes, coding)
}

/// A decoder may have a mistake that a damaged file finds: that is a picture
/// that can't be shown, and no more.
pub fn decode(bytes: Vec<u8>, coding: Coding) -> Result<Decoded> {
    match coding {
        Coding::Svg => svg::read(bytes),
        Coding::Heic => Err("Overterm can't show HEIC pictures here yet.".to_owned()),
        _ => catch_unwind(AssertUnwindSafe(|| raster(bytes, coding)))
            .unwrap_or_else(|_| Err(DAMAGED.to_owned())),
    }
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

pub(super) fn limits() -> Limits {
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

fn raster(bytes: Vec<u8>, coding: Coding) -> Result<Decoded> {
    let format = format(coding).ok_or(DAMAGED)?;
    let length = bytes.len() as u64;
    let mut reader = ImageReader::with_format(Cursor::new(&*bytes), format);
    reader.limits(limits());
    let mut decoder = reader.into_decoder().map_err(failed)?;
    let (width, height) = decoder.dimensions();
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 {
        return Err(DAMAGED.to_owned());
    }
    if pixels > PIXELS {
        return Err(format!("Too large to preview here ({width} × {height} px)."));
    }
    let orientation = decoder.orientation().ok();
    let profile = decoder.icc_profile().ok().flatten();
    let mut image = DynamicImage::from_decoder(decoder).map_err(failed)?;
    if let Some(orientation) = orientation {
        image.apply_orientation(orientation);
    }
    let size = (image.width(), image.height());
    let shown = Arc::new(ready(image, profile.as_deref()));
    let moves = Moves { file: Arc::new(bytes), coding, profile: profile.map(Arc::new) };
    let does_move = moves.does();
    let is_small = pixels <= MOVING;
    Ok(Decoded {
        pixels: shown,
        size,
        bytes: length,
        note: (does_move && !is_small)
            .then_some("Too large to be played: this is its first picture."),
        moves: (does_move && is_small).then_some(moves),
    })
}

/// In the screen's colours, and no larger than what is kept.
fn ready(image: DynamicImage, profile: Option<&[u8]>) -> Pixels {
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

pub(super) fn finished(mut image: image::RgbaImage, profile: Option<&[u8]>) -> Pixels {
    if let Some(profile) = profile {
        in_screen_colors(&mut image, profile);
    }
    Pixels::new(image.width() as usize, image.height() as usize, image.as_raw())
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

/// One of those that move, and for how long.
pub(super) struct Frame {
    pub pixels: Pixels,
    pub lasts: Duration,
}

impl Moves {
    /// More pictures than one.
    fn does(&self) -> bool {
        self.frames()
            .is_some_and(|(mut frames, _)| frames.nth(1).is_some_and(|frame| frame.is_ok()))
    }

    /// From the first, once; and how often the file wants them shown, if it
    /// says so.
    pub(super) fn frames(
        &self,
    ) -> Option<(impl Iterator<Item = image::ImageResult<Frame>> + '_, Option<u32>)> {
        let bytes = Cursor::new(&**self.file);
        let (frames, times) = match self.coding {
            Coding::Gif => {
                let mut decoder = GifDecoder::new(bytes).ok()?;
                decoder.set_limits(limits()).ok()?;
                let times = decoder.loop_count();
                (decoder.into_frames(), times)
            }
            Coding::Png => {
                let decoder = PngDecoder::with_limits(bytes, limits()).ok()?;
                if !decoder.is_apng().ok()? {
                    return None;
                }
                let decoder = decoder.apng().ok()?;
                let times = decoder.loop_count();
                (decoder.into_frames(), times)
            }
            Coding::Webp => {
                let decoder = WebPDecoder::new(bytes).ok()?;
                if !decoder.has_animation() {
                    return None;
                }
                let times = decoder.loop_count();
                (decoder.into_frames(), times)
            }
            _ => return None,
        };
        let times = match times {
            LoopCount::Infinite => None,
            LoopCount::Finite(times) => Some(times.get()),
        };
        let profile = self.profile.as_ref().map(|profile| profile.as_slice());
        let frames = frames.map(move |frame| {
            let frame = frame?;
            let (over, under) = frame.delay().numer_denom_ms();
            let lasts = lasts(f64::from(over) / f64::from(under.max(1)));
            Ok(Frame { pixels: finished(frame.into_buffer(), profile), lasts })
        });
        Some((frames, times))
    }
}

/// As browsers have it: a file that asks for no time at all, or as good as
/// none, was made for programs that took a tenth of a second.
fn lasts(milliseconds: f64) -> Duration {
    if milliseconds <= 10.0 {
        Duration::from_millis(100)
    } else {
        Duration::from_secs_f64(milliseconds.min(60_000.0) / 1000.0)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use image::codecs::gif::GifEncoder;
    use image::{Delay, Rgba, RgbaImage};

    use super::*;

    fn written(image: &RgbaImage, format: ImageFormat) -> Vec<u8> {
        let mut bytes = Cursor::new(Vec::new());
        let image = DynamicImage::ImageRgba8(image.clone());
        let image = if format == ImageFormat::Jpeg { image.to_rgb8().into() } else { image };
        image.write_to(&mut bytes, format).unwrap();
        bytes.into_inner()
    }

    fn half_red() -> RgbaImage {
        RgbaImage::from_fn(40, 30, |x, _| {
            if x < 20 { Rgba([255, 0, 0, 255]) } else { Rgba([0, 0, 255, 255]) }
        })
    }

    #[test]
    fn every_kind_that_is_written_is_read() {
        let folder = tempfile::tempdir().unwrap();
        for (name, format) in [
            ("a.png", ImageFormat::Png),
            ("a.jpg", ImageFormat::Jpeg),
            ("a.gif", ImageFormat::Gif),
            ("a.webp", ImageFormat::WebP),
            ("a.tiff", ImageFormat::Tiff),
            ("a.bmp", ImageFormat::Bmp),
            ("a.ico", ImageFormat::Ico),
        ] {
            let path = folder.path().join(name);
            let bytes = written(&half_red(), format);
            std::fs::write(&path, &bytes).unwrap();
            let extension = name.split_once('.').unwrap().1;
            let read =
                read(&path, extension, Coding::Png).unwrap_or_else(|why| panic!("{name}: {why}"));
            assert_eq!(read.size, (40, 30), "{name}");
            assert_eq!(read.bytes, bytes.len() as u64);
            assert!(read.moves.is_none(), "{name}");
            let pixels = &read.pixels.levels[0].rgba;
            let near = |at: usize, wanted: [u8; 4]| {
                let is_near = pixels[at].iter().zip(wanted).all(|(a, b)| a.abs_diff(b) < 12);
                assert!(is_near, "{name}: {:?} for {wanted:?}", pixels[at]);
            };
            near(40 * 15 + 5, [255, 0, 0, 255]);
            near(40 * 15 + 35, [0, 0, 255, 255]);
        }
    }

    #[test]
    fn what_cannot_be_shown_says_why() {
        let folder = tempfile::tempdir().unwrap();
        let read = |name: &str| read(&folder.path().join(name), "png", Coding::Png).unwrap_err();
        assert_eq!(read("missing.png"), "The file can't be read.");
        assert_eq!(read("."), "Not a regular file.");
        let whole = written(&half_red(), ImageFormat::Png);
        std::fs::write(folder.path().join("cut.png"), &whole[..60]).unwrap();
        assert_eq!(read("cut.png"), DAMAGED);
        // Its size is only said, not there: nothing is made of it.
        File::create(folder.path().join("large.png")).unwrap().set_len(FILE + 1).unwrap();
        assert_eq!(read("large.png"), "Too large to preview here (100 MB).");
        assert!(decode(vec![0; 50], Coding::Heic).unwrap_err().contains("HEIC"));
    }

    /// A few bytes that say they are a picture of 60,000 × 60,000.
    #[test]
    fn a_picture_that_would_fill_the_memory_is_refused_before() {
        let mut bytes = written(&RgbaImage::new(1, 1), ImageFormat::Bmp);
        bytes[18..22].copy_from_slice(&60_000u32.to_le_bytes());
        bytes[22..26].copy_from_slice(&60_000u32.to_le_bytes());
        let started = std::time::Instant::now();
        let why = decode(bytes, Coding::Bmp).unwrap_err();
        assert!(why.starts_with("Too large to preview here"), "{why}");
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn a_large_one_is_kept_smaller_and_says_its_own_size() {
        let image = RgbaImage::from_pixel(5000, 100, Rgba([9, 9, 9, 255]));
        let read = decode(written(&image, ImageFormat::Png), Coding::Png).unwrap();
        assert_eq!(read.size, (5000, 100));
        assert_eq!(read.pixels.size(), (4096, 82));
    }

    /// Bytes of an Exif block that says: turned by a quarter.
    #[test]
    fn a_photo_stands_as_it_was_taken() {
        let jpeg = written(&half_red(), ImageFormat::Jpeg);
        let mut exif = b"\xff\xe1\x00\x22Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0".to_vec();
        let length = (exif.len() - 2) as u16;
        exif[2..4].copy_from_slice(&length.to_be_bytes());
        let turned = [&jpeg[..2], &exif, &jpeg[2..]].concat();
        let read = decode(turned, Coding::Jpeg).unwrap();
        assert_eq!(read.size, (30, 40));
        let top = read.pixels.levels[0].rgba[30 * 5 + 15];
        assert!(top[0] > 200 && top[2] < 50, "the left is above: {top:?}");
    }

    pub(crate) fn blinking(frames: usize, milliseconds: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder.set_repeat(image::codecs::gif::Repeat::Infinite).unwrap();
        for number in 0..frames {
            let color = if number % 2 == 0 { [255, 0, 0, 255] } else { [0, 255, 0, 255] };
            let image = RgbaImage::from_pixel(16, 16, Rgba(color));
            let delay = Delay::from_numer_denom_ms(milliseconds, 1);
            encoder.encode_frame(image::Frame::from_parts(image, 0, 0, delay)).unwrap();
        }
        drop(encoder);
        bytes
    }

    #[test]
    fn one_that_moves_is_known_and_gives_its_frames() {
        let read = decode(blinking(3, 50), Coding::Gif).unwrap();
        let moves = read.moves.expect("it moves");
        let frames: Vec<Frame> = moves.frames().unwrap().0.map(|frame| frame.unwrap()).collect();
        assert_eq!(frames.len(), 3);
        assert!(frames.iter().all(|frame| frame.lasts == Duration::from_millis(50)));
        assert_eq!(frames[1].pixels.levels[0].rgba[0], [0, 255, 0, 255]);
        assert!(decode(blinking(1, 50), Coding::Gif).unwrap().moves.is_none());
    }

    #[test]
    fn no_time_at_all_is_a_tenth_of_a_second() {
        assert_eq!(lasts(0.0), Duration::from_millis(100));
        assert_eq!(lasts(10.0), Duration::from_millis(100));
        assert_eq!(lasts(20.0), Duration::from_millis(20));
        assert_eq!(lasts(1e12), Duration::from_secs(60));
    }

    /// A profile whose red is the screen's green, and the other way round.
    #[test]
    fn a_picture_with_colours_of_its_own_is_shown_in_the_screens() {
        let mut profile = moxcms::ColorProfile::new_srgb();
        std::mem::swap(&mut profile.red_colorant, &mut profile.green_colorant);
        let profile = profile.encode().unwrap();
        let red = RgbaImage::from_pixel(4, 4, Rgba([255, 0, 0, 255]));
        let shown = finished(red.clone(), Some(&profile)).levels[0].rgba[0];
        assert!(shown[0] < 30 && shown[1] > 225, "{shown:?}");
        assert_eq!(finished(red, Some(b"none")).levels[0].rgba[0], [255, 0, 0, 255]);
    }
}
