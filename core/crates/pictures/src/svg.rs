//! SVG: drawn once, large enough to be looked at closely. GPUI has a reader
//! of its own, but that one opens whatever file of this computer the drawing
//! names; here a drawing has what is inside it, and nothing else.

use std::time::Duration;

use image::ImageReader;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{ImageHrefResolver, ImageKind, Options, Tree, roxmltree};

use crate::bitmap::Bitmap;
use crate::decode::{Picture, Result, SIDE};
use crate::fonts::Fonts;

mod reach;

/// Smaller drawings are drawn as large as this: an icon can be looked at
/// closely.
const LEAST: f32 = 2048.0;

/// Longer than this nobody waits.
pub(crate) const TIME: Duration = Duration::from_secs(10);

/// Room for a drawing that goes as deep as it may ([`reach::LEVELS`]): in a
/// build for debugging, whose calls take most, `tspan`s in one another take
/// 6.5 MB, a nested `svg` 6, and what names another at most 1.2. Only set
/// aside: what isn't used costs nothing.
pub(crate) const STACK: usize = 64 << 20;

/// A picture inside a drawing.
const INNER: u64 = 50_000_000;

pub(crate) const DAMAGED: &str = "This SVG can't be drawn.";
const TOO_MUCH: &str = "This SVG has too much in it to be drawn here.";

pub(crate) fn read(bytes: &[u8], fonts: &dyn Fonts) -> Result<Picture> {
    draw(bytes, LEAST, fonts)
}

fn draw(bytes: &[u8], least: f32, fonts: &dyn Fonts) -> Result<Picture> {
    let damaged = || DAMAGED.to_owned();
    let text = std::str::from_utf8(bytes).map_err(|_| damaged())?;
    let settings = roxmltree::ParsingOptions {
        // Entities are how drawing programs write their names.
        allow_dtd: true,
        nodes_limit: 2_000_000,
        ..Default::default()
    };
    let document =
        roxmltree::Document::parse_with_options(text, settings).map_err(|_| damaged())?;
    if reach::check(&document).is_err() {
        return Err(TOO_MUCH.to_owned());
    }
    let options = Options {
        image_href_resolver: inner_only(),
        font_resolver: fonts.resolver(),
        ..Options::default()
    };
    let tree = Tree::from_xmltree(&document, &options).map_err(|_| damaged())?;
    let size = tree.size();
    let longest = size.width().max(size.height());
    if !(longest.is_finite() && longest > 0.0) {
        return Err(damaged());
    }
    let by = (longest * 2.0).clamp(least, SIDE as f32) / longest;
    let side = |side: f32| ((side * by).round() as u32).clamp(1, SIDE);
    let (width, height) = (side(size.width()), side(size.height()));
    let mut picture = Pixmap::new(width, height).ok_or_else(damaged)?;
    let place = Transform::from_scale(width as f32 / size.width(), height as f32 / size.height());
    resvg::render(&tree, place, &mut picture.as_mut());
    let rgba = picture.data().as_chunks::<4>().0.to_vec();
    Ok(Picture {
        bitmap: Bitmap::new(width as usize, height as usize, rgba),
        size: (size.width().round().max(1.0) as u32, size.height().round().max(1.0) as u32),
        does_move: false,
        note: None,
    })
}

/// Pictures written into the drawing are shown; a name of a file is not
/// followed, and a drawing within the drawing isn't drawn.
fn inner_only() -> ImageHrefResolver<'static> {
    ImageHrefResolver {
        resolve_data: Box::new(|_, data, _| {
            let reader = ImageReader::new(std::io::Cursor::new(&**data)).with_guessed_format();
            let reader = reader.ok()?;
            let format = reader.format()?;
            let (width, height) = reader.into_dimensions().ok()?;
            if u64::from(width) * u64::from(height) > INNER {
                return None;
            }
            Some(match format {
                image::ImageFormat::Png => ImageKind::PNG(data),
                image::ImageFormat::Jpeg => ImageKind::JPEG(data),
                image::ImageFormat::Gif => ImageKind::GIF(data),
                image::ImageFormat::WebP => ImageKind::WEBP(data),
                _ => return None,
            })
        }),
        resolve_string: Box::new(|_, _| None),
    }
}

#[cfg(test)]
mod tests {
    use overterm_platform::process::{Cancel, Command, Environment, Run};
    use overterm_reader::test_support::processes;

    use super::*;
    use crate::fonts::NoFonts;

    fn read(bytes: Vec<u8>) -> Result<Picture> {
        super::read(&bytes, &NoFonts)
    }

    fn svg(inside: &str) -> Vec<u8> {
        format!(
            "<svg xmlns='http://www.w3.org/2000/svg' xmlns:xlink='http://www.w3.org/1999/xlink' \
             width='40' height='20'>{inside}</svg>"
        )
        .into_bytes()
    }

    #[test]
    fn a_drawing_is_drawn_larger_than_it_says() {
        let drawn = read(svg("<rect width='20' height='20' fill='#f00'/>")).unwrap();
        assert_eq!(drawn.size, (40, 20));
        assert_eq!((drawn.bitmap.width, drawn.bitmap.height), (2048, 1024));
        let row = &drawn.bitmap.rgba[2048 * 500..][..2048];
        assert_eq!((row[100], row[2000]), ([255, 0, 0, 255], [0, 0, 0, 0]));
        assert_eq!(read(b"<svg".to_vec()).unwrap_err(), DAMAGED);
        assert_eq!(read(b"<html></html>".to_vec()).unwrap_err(), DAMAGED);
    }

    /// Drawn by itself this file would be read, whatever it is.
    #[test]
    fn a_file_a_drawing_names_is_not_read() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("secret.png");
        let red = image::RgbaImage::from_pixel(8, 8, image::Rgba([255, 0, 0, 255]));
        red.save(&path).unwrap();
        for name in [path.display().to_string(), format!("file://{}", path.display())] {
            let image = format!("<image width='40' height='20' xlink:href='{name}'/>");
            let drawn = read(svg(&image)).unwrap();
            assert!(drawn.bitmap.rgba.iter().all(|pixel| pixel[3] == 0), "{name}");
        }
    }

    #[test]
    fn a_drawing_that_repeats_itself_without_end_is_refused_at_once() {
        let mut inside = "<g id='a0'><rect width='1' height='1'/></g>".to_owned();
        for level in 1..12 {
            let before = format!("<use xlink:href='#a{}'/>", level - 1).repeat(10);
            inside += &format!("<g id='a{level}'>{before}</g>");
        }
        let started = std::time::Instant::now();
        assert_eq!(read(svg(&inside)).unwrap_err(), TOO_MUCH);
        assert!(started.elapsed() < Duration::from_secs(2));
        // One that names itself is only wrong.
        let itself = "<g id='a'><use href='#a'/></g><rect width='9' height='9'/>";
        assert!(read(svg(itself)).is_ok());
    }

    /// A stack that is full ends the program, so this is one of its own: the
    /// same test, told to draw. It has a quarter of the usual stack.
    #[test]
    fn what_goes_as_deep_as_it_may_is_drawn() {
        const DRAWS: &str = "OVERTERM_TEST_DRAWS";
        if std::env::var_os(DRAWS).is_none() {
            let name = "svg::tests::what_goes_as_deep_as_it_may_is_drawn";
            let command = Command::new(
                std::env::current_exe().unwrap(),
                Environment::empty().with(DRAWS, "yes"),
            )
            .args(["--exact", name, "--nocapture"]);
            let run = Run::new(command);
            let finished = processes().run(run, &Cancel::new()).unwrap();
            let said = String::from_utf8_lossy(&finished.stderr);
            assert!(finished.succeeded(), "{:?}\n{said}", finished.exit);
            assert!(said.contains("all drawn"), "{said}");
            return;
        }
        let drawings = reach::tests::deepest();
        std::thread::scope(|scope| {
            for (name, bytes) in &drawings {
                let draw = || draw(bytes, 64.0, &NoFonts).map(|_| ());
                let drawn = std::thread::Builder::new().stack_size(STACK / 4);
                let drawn = drawn.spawn_scoped(scope, draw).unwrap().join().unwrap();
                assert_eq!(drawn, Ok(()), "{name}");
                eprintln!("{name}");
            }
        });
        eprintln!("all drawn");
    }

    #[test]
    fn what_goes_deeper_is_refused_at_once() {
        let started = std::time::Instant::now();
        for (name, bytes) in reach::tests::too_deep() {
            assert_eq!(read(bytes).err().as_deref(), Some(TOO_MUCH), "{name}");
        }
        assert!(started.elapsed() < Duration::from_secs(20));
    }
}
