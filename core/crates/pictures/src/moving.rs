//! A picture that moves: its moments, one after the other, each made when it
//! is asked for.

use std::io::Cursor;
use std::time::Duration;

use image::codecs::gif::GifDecoder;
use image::codecs::png::PngDecoder;
use image::codecs::webp::WebPDecoder;
use image::metadata::LoopCount;
use image::{AnimationDecoder as _, Frames, ImageDecoder, ImageResult};

use crate::bitmap::Bitmap;
use crate::coding::Coding;
use crate::decode::{finished, limits};

pub(crate) struct Moment {
    pub bitmap: Bitmap,
    pub lasts: Duration,
}

/// One round of it.
pub(crate) struct Moments<'a> {
    frames: Frames<'a>,
    profile: Option<Vec<u8>>,
    /// How often the file wants it shown, if it says so.
    pub times: Option<u32>,
}

/// From the first; none for a picture that doesn't move.
pub(crate) fn moments(file: &[u8], coding: Coding) -> Option<Moments<'_>> {
    let bytes = Cursor::new(file);
    let (frames, times, profile) = match coding {
        Coding::Gif => {
            let mut decoder = GifDecoder::new(bytes).ok()?;
            decoder.set_limits(limits()).ok()?;
            let (times, profile) = (decoder.loop_count(), decoder.icc_profile());
            (decoder.into_frames(), times, profile)
        }
        Coding::Png => {
            let mut decoder = PngDecoder::with_limits(bytes, limits()).ok()?;
            if !decoder.is_apng().ok()? {
                return None;
            }
            let profile = decoder.icc_profile();
            let decoder = decoder.apng().ok()?;
            let times = decoder.loop_count();
            (decoder.into_frames(), times, profile)
        }
        Coding::Webp => {
            let mut decoder = WebPDecoder::new(bytes).ok()?;
            if !decoder.has_animation() {
                return None;
            }
            let (times, profile) = (decoder.loop_count(), decoder.icc_profile());
            (decoder.into_frames(), times, profile)
        }
        _ => return None,
    };
    let times = match times {
        LoopCount::Infinite => None,
        LoopCount::Finite(times) => Some(times.get()),
    };
    Some(Moments { frames, times, profile: profile.ok().flatten() })
}

/// More pictures than one.
pub(crate) fn does_move(file: &[u8], coding: Coding) -> bool {
    moments(file, coding)
        .is_some_and(|mut moments| moments.frames.nth(1).is_some_and(|frame| frame.is_ok()))
}

impl Iterator for Moments<'_> {
    type Item = ImageResult<Moment>;

    fn next(&mut self) -> Option<Self::Item> {
        Some(self.frames.next()?.map(|frame| {
            let (over, under) = frame.delay().numer_denom_ms();
            let lasts = lasts(f64::from(over) / f64::from(under.max(1)));
            Moment { bitmap: finished(frame.into_buffer(), self.profile.as_deref()), lasts }
        }))
    }
}

/// The longest one stands.
pub(crate) const LONGEST: Duration = Duration::from_secs(60);

/// As browsers have it: a file that asks for no time at all, or as good as
/// none, was made for programs that took a tenth of a second.
fn lasts(milliseconds: f64) -> Duration {
    if milliseconds <= 10.0 {
        Duration::from_millis(100)
    } else {
        Duration::from_secs_f64(milliseconds / 1000.0).min(LONGEST)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use image::codecs::gif::{GifEncoder, Repeat};
    use image::{Delay, Rgba, RgbaImage};

    use super::*;

    /// Red and green in turn.
    pub(crate) fn blinking(frames: usize, milliseconds: u32, repeat: Repeat) -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = GifEncoder::new(&mut bytes);
        encoder.set_repeat(repeat).unwrap();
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
    fn one_that_moves_is_known_and_gives_its_moments() {
        let file = blinking(3, 50, Repeat::Infinite);
        assert!(does_move(&file, Coding::Gif));
        let read = moments(&file, Coding::Gif).unwrap();
        assert_eq!(read.times, None);
        let read: Vec<Moment> = read.map(|moment| moment.unwrap()).collect();
        assert_eq!(read.len(), 3);
        assert!(read.iter().all(|moment| moment.lasts == Duration::from_millis(50)));
        assert_eq!(read[1].bitmap.rgba[0], [0, 255, 0, 255]);
        let twice = blinking(3, 50, Repeat::Finite(2));
        assert_eq!(moments(&twice, Coding::Gif).unwrap().times, Some(2));
        assert!(!does_move(&blinking(1, 50, Repeat::Infinite), Coding::Gif));
    }

    #[test]
    fn no_time_at_all_is_a_tenth_of_a_second() {
        assert_eq!(lasts(0.0), Duration::from_millis(100));
        assert_eq!(lasts(10.0), Duration::from_millis(100));
        assert_eq!(lasts(20.0), Duration::from_millis(20));
        assert_eq!(lasts(1e12), Duration::from_secs(60));
    }
}
