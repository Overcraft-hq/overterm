//! A simulator's picture masked by what is read in it (Swift's
//! `ScreenshotOCR`): there is no page behind the screen to ask where the
//! text is, so the text is recognized on the Mac — the desktop's reader,
//! handed in — and every recognized string holding a token shape or one of
//! the tab's secret values (`overterm_browser::screenshot::text_ranges`) is
//! boxed with the browser's opaque boxes: the match's own rectangle where
//! the reader gives one for the range, else its line's.
//!
//! Best effort, and said so: text misread or not seen passes, and every
//! picture says "read by OCR, may miss some". When reading fails, no
//! picture leaves.

use overterm_browser::screenshot::{self, Rect};

/// How many readings of a line are tried: a token's `_` or `0` read
/// otherwise in the first may be right in the next.
pub const CANDIDATES: usize = 3;

/// One reading of a line of text: its string, and where a range of it is.
pub struct Candidate<'a> {
    pub text: String,
    /// The line's rectangle, the reader's normalized coordinates (0…1,
    /// origin bottom-left): x, y, width, height.
    pub line: Rect,
    /// A range's rectangle — UTF-16 units of `text`, start and end — in the
    /// same coordinates; none where the reader can't say.
    pub boxed: Box<dyn Fn(usize, usize) -> Option<Rect> + 'a>,
}

impl<'a> Candidate<'a> {
    /// A reading whose ranges the reader can't place: its line is boxed.
    pub fn blind(text: impl Into<String>, line: Rect) -> Self {
        Self { text: text.into(), line, boxed: Box::new(|_, _| None) }
    }
}

/// The regions of one line — each match one rectangle, normalized — from the
/// first of its readings that holds any.
pub fn regions(readings: &[Candidate<'_>], values: &[String]) -> Vec<Rect> {
    for reading in readings {
        let ranges = screenshot::text_ranges(&reading.text, values);
        if ranges.is_empty() {
            continue;
        }
        return ranges
            .into_iter()
            .map(|(start, end)| {
                (reading.boxed)(start, end)
                    .filter(|it| it[2] > 0.0 && it[3] > 0.0 && it.iter().all(|it| it.is_finite()))
                    .unwrap_or(reading.line)
            })
            .collect();
    }
    Vec::new()
}

/// `rect` (normalized, origin bottom-left) in the picture's pixels, origin
/// top-left, padded by a fifth of its height (the reader's boxes hug the
/// glyphs), made whole and clipped to the picture.
pub fn pixel_rect(rect: Rect, image: (f64, f64)) -> Option<Rect> {
    let (width, height) = image;
    let x = rect[0] * width;
    let y = (1.0 - (rect[1] + rect[3])) * height;
    let (w, h) = (rect[2] * width, rect[3] * height);
    let pad = (h * 0.2).max(2.0);
    let (x0, y0) = ((x - pad).floor(), (y - pad).floor());
    let (x1, y1) = ((x + w + pad).ceil(), (y + h + pad).ceil());
    let (x0, y0, x1, y1) = (x0.max(0.0), y0.max(0.0), x1.min(width), y1.min(height));
    (x1 > x0 && y1 > y0 && [x0, y0, x1, y1].iter().all(|it| it.is_finite())).then_some([
        x0,
        y0,
        x1 - x0,
        y1 - y0,
    ])
}

/// The caption: how many, and that OCR read them.
pub fn caption(hidden: usize, masked: bool) -> String {
    if !masked {
        return "Not masked".to_owned();
    }
    let count =
        if hidden == 1 { "1 region hidden".to_owned() } else { format!("{hidden} regions hidden") };
    count + " · read by OCR, may miss some"
}

/// Why no picture left.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    Unreadable,
    Recognition(String),
    Drawing,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Failure::Unreadable => {
                f.write_str("The screenshot could not be read as an image, so it was not masked.")
            }
            Failure::Recognition(why) => {
                write!(f, "The screenshot's text could not be read to mask it: {why}")
            }
            Failure::Drawing => f.write_str("The boxes could not be drawn over the screenshot."),
        }
    }
}

/// A picture masked by what was read in its pixels.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Masked {
    pub png: Vec<u8>,
    /// Regions boxed out: lines with something secret in them.
    pub hidden: usize,
    pub masked: bool,
}

impl Masked {
    pub fn caption(&self) -> String {
        caption(self.hidden, self.masked)
    }
}

/// `png` with what looks secret boxed, its text read by `recognize` — every
/// line, each its readings, best first. `values` none: the picture as it is,
/// not read.
pub fn mask<'a>(
    png: Vec<u8>,
    values: Option<&[String]>,
    recognize: impl FnOnce(&[u8]) -> Result<Vec<Vec<Candidate<'a>>>, Failure>,
) -> Result<Masked, Failure> {
    let Some(values) = values else { return Ok(Masked { png, hidden: 0, masked: false }) };
    let Some((width, height)) = screenshot::size(&png) else { return Err(Failure::Unreadable) };
    let size = (f64::from(width), f64::from(height));
    let lines = recognize(&png)?;
    let regions: Vec<Vec<Rect>> = lines
        .iter()
        .map(|readings| {
            regions(readings, values).into_iter().filter_map(|it| pixel_rect(it, size)).collect()
        })
        .collect();
    let kept = screenshot::distinct(&regions);
    let boxes: Vec<Rect> = kept.iter().flatten().copied().collect();
    let png = screenshot::draw(&png, &boxes).map_err(|_| Failure::Drawing)?;
    Ok(Masked { png, hidden: kept.len(), masked: true })
}

/// "1206×2622 px", read off the PNG's header.
pub fn size_words(png: &[u8]) -> Option<String> {
    screenshot::size(png).map(|(width, height)| format!("{width}×{height} px"))
}

#[cfg(test)]
mod tests {
    use super::*;

    const TOKEN: &str = "ghp_abcdefghijklmnopqrstuvwxyz0123456789";

    /// A reading whose ranges are boxed by their characters' share of the
    /// line, as a fixed-width font lays them.
    fn reading(text: &str, line: Rect) -> Candidate<'static> {
        let count = text.encode_utf16().count() as f64;
        Candidate {
            text: text.to_owned(),
            line,
            boxed: Box::new(move |start, end| {
                Some([
                    line[0] + line[2] * start as f64 / count,
                    line[1],
                    line[2] * (end - start) as f64 / count,
                    line[3],
                ])
            }),
        }
    }

    const LINE: Rect = [0.1, 0.5, 0.8, 0.05];

    #[test]
    fn tokens_and_values_in_a_recognized_string_are_matched() {
        let line = format!("Token {TOKEN} ok");
        let regions = regions(&[reading(&line, LINE)], &[]);
        assert_eq!(regions.len(), 1);
        // Only the token's part of the line: it starts after "Token ".
        let start = 0.1 + 0.8 * 6.0 / line.len() as f64;
        assert!((regions[0][0] - start).abs() < 0.0001);
        assert!(regions[0][0] + regions[0][2] < 0.9);

        let values = vec!["shot-secret-value-1234".to_owned()];
        assert_eq!(
            super::regions(&[reading("Env shot-secret-value-1234 end", LINE)], &values).len(),
            1
        );
        assert!(super::regions(&[reading("Nothing secret here at all", LINE)], &values).is_empty());
        let twice = format!("{TOKEN} and {TOKEN}");
        assert_eq!(super::regions(&[reading(&twice, LINE)], &[]).len(), 2);
    }

    #[test]
    fn a_later_reading_is_tried_when_the_first_matches_nothing() {
        let lost = reading("ghp abcdefghijklmnopqrstuvwxyz0123456789", LINE);
        assert_eq!(regions(&[lost, reading(TOKEN, LINE)], &[]).len(), 1);
    }

    #[test]
    fn the_line_is_boxed_where_the_reader_gives_no_range_box() {
        let line = [0.2, 0.3, 0.5, 0.04];
        assert_eq!(regions(&[Candidate::blind(format!("key {TOKEN}"), line)], &[]), vec![line]);
    }

    #[test]
    fn pixel_rects_are_top_left_padded_and_clipped() {
        let size = (1000.0, 2000.0);
        // The reader's origin is bottom-left: a box at the top of the picture.
        assert_eq!(
            pixel_rect([0.125, 0.875, 0.25, 0.0625], size),
            Some([100.0, 100.0, 300.0, 175.0])
        );
        let clipped = pixel_rect([0.95, 0.0, 0.2, 0.05], size).unwrap();
        assert_eq!(clipped[0] + clipped[2], 1000.0);
        assert_eq!(pixel_rect([2.0, 2.0, 0.1, 0.1], size), None);
    }

    #[test]
    fn the_caption_says_ocr_may_miss_some() {
        assert_eq!(caption(2, true), "2 regions hidden · read by OCR, may miss some");
        assert_eq!(caption(1, true), "1 region hidden · read by OCR, may miss some");
        assert_eq!(caption(0, false), "Not masked");
    }

    fn white(width: u32, height: u32) -> Vec<u8> {
        let picture = image::RgbaImage::from_pixel(width, height, image::Rgba([255; 4]));
        let mut out = std::io::Cursor::new(Vec::new());
        picture.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn an_unreadable_picture_never_leaves_and_an_unmasked_one_is_not_read() {
        let never = |_: &[u8]| -> Result<Vec<Vec<Candidate<'static>>>, Failure> {
            panic!("read an unreadable picture")
        };
        assert_eq!(mask(b"not a png".to_vec(), Some(&[]), never), Err(Failure::Unreadable));
        let plain = mask(b"as it is".to_vec(), None, never).unwrap();
        assert!(!plain.masked);
        assert_eq!(plain.png, b"as it is");
        let failed = mask(white(10, 10), Some(&[]), |_| Err(Failure::Recognition("no".into())));
        assert_eq!(failed, Err(Failure::Recognition("no".into())));
    }

    #[test]
    fn what_is_read_secret_is_boxed_and_nothing_else() {
        let values = vec!["shot-secret-value-1234".to_owned()];
        let png = white(1000, 1000);
        let shot = mask(png, Some(&values), |_| {
            Ok(vec![
                vec![reading(&format!("Token {TOKEN}"), [0.0, 0.8, 1.0, 0.05])],
                vec![reading("Env shot-secret-value-1234", [0.0, 0.5, 1.0, 0.05])],
                vec![reading("Nothing secret here", [0.0, 0.2, 1.0, 0.05])],
            ])
        })
        .unwrap();
        assert!(shot.masked);
        assert_eq!(shot.hidden, 2, "{}", shot.caption());
        let picture = image::load_from_memory(&shot.png).unwrap().to_rgba8();
        let boxed = |x: u32, y: u32| picture.get_pixel(x, y).0 == screenshot::BOX;
        // The token's line at the top (y 0.15…0.2 down), the token after "Token ".
        assert!(boxed(700, 175));
        assert!(!boxed(30, 175), "the word before the token is not");
        assert!(boxed(700, 475), "the value is boxed");
        assert!(!boxed(500, 775), "the plain line is not");
        assert_eq!(size_words(&shot.png).as_deref(), Some("1000×1000 px"));
    }
}
