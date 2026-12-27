//! SVG: drawn once, large enough to be looked at closely. GPUI has a reader
//! of its own, but that one opens whatever file of this computer the drawing
//! names; here a drawing has what is inside it, and nothing else.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, LazyLock, mpsc};
use std::time::Duration;

use image::ImageReader;
use resvg::tiny_skia::{Pixmap, Transform};
use resvg::usvg::{ImageHrefResolver, ImageKind, Options, Tree, fontdb, roxmltree};

use super::decode::{Decoded, Result, SIDE};
use super::pixels::Pixels;

mod reach;

/// Smaller drawings are drawn as large as this: an icon can be looked at
/// closely.
const LEAST: f32 = 2048.0;

/// Longer than this nobody waits.
const TIME: Duration = Duration::from_secs(10);

/// Room for a drawing that goes as deep as it may ([`reach::LEVELS`]): in a
/// build for debugging, whose calls take most, `tspan`s in one another take
/// 6.5 MB, a nested `svg` 6, and what names another at most 1.2. Only set
/// aside: what isn't used costs nothing.
const STACK: usize = 64 << 20;

/// A picture inside a drawing.
const INNER: u64 = 50_000_000;

const DAMAGED: &str = "This SVG can't be drawn.";
const TOO_MUCH: &str = "This SVG has too much in it to be drawn here.";

/// Drawing can't be stopped from outside. One that doesn't end is left behind
/// on its thread, and the person is told.
pub fn read(bytes: Vec<u8>) -> Result<Decoded> {
    let (answer, answered) = mpsc::sync_channel(1);
    let started =
        std::thread::Builder::new().name("svg".to_owned()).stack_size(STACK).spawn(move || {
            let drawn = catch_unwind(AssertUnwindSafe(|| draw(&bytes, LEAST)));
            let _ = answer.send(drawn.unwrap_or_else(|_| Err(DAMAGED.to_owned())));
        });
    if started.is_err() {
        return Err(DAMAGED.to_owned());
    }
    match answered.recv_timeout(TIME) {
        Ok(drawn) => drawn,
        Err(mpsc::RecvTimeoutError::Timeout) => Err("This SVG takes too long to draw.".to_owned()),
        Err(mpsc::RecvTimeoutError::Disconnected) => Err(DAMAGED.to_owned()),
    }
}

fn draw(bytes: &[u8], least: f32) -> Result<Decoded> {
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
    let mut options = Options { image_href_resolver: inner_only(), ..Options::default() };
    if text.contains("<text") || text.contains(":text") {
        options.fontdb = Arc::clone(&FONTS);
    }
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
    Ok(Decoded {
        pixels: Arc::new(Pixels::of_multiplied(width as usize, height as usize, picture.data())),
        size: (size.width().round().max(1.0) as u32, size.height().round().max(1.0) as u32),
        bytes: bytes.len() as u64,
        moves: None,
        note: None,
    })
}

/// Reading what fonts there are takes a while: once, and only for a drawing
/// with words in it.
static FONTS: LazyLock<Arc<fontdb::Database>> = LazyLock::new(|| {
    let mut fonts = fontdb::Database::new();
    fonts.load_system_fonts();
    Arc::new(fonts)
});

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
    use overterm_platform::process::warden::Guard;
    use overterm_platform::process::{Cancel, Command, Environment, Processes, Run};

    use super::*;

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
        assert_eq!(drawn.pixels.size(), (2048, 1024));
        assert!(drawn.pixels.has_alpha);
        let row = &drawn.pixels.levels[0].rgba[2048 * 500..][..2048];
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
            assert!(drawn.pixels.levels[0].rgba.iter().all(|pixel| pixel[3] == 0), "{name}");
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
            let name = "picture::svg::tests::what_goes_as_deep_as_it_may_is_drawn";
            let command = Command::new(
                std::env::current_exe().unwrap(),
                Environment::empty().with(DRAWS, "yes"),
            )
            .args(["--exact", name, "--nocapture"]);
            let run = Run::new(command);
            let finished = Processes::new(Guard::Nobody).unwrap().run(run, &Cancel::new()).unwrap();
            let said = String::from_utf8_lossy(&finished.stderr);
            assert!(finished.succeeded(), "{:?}\n{said}", finished.exit);
            assert!(said.contains("all drawn"), "{said}");
            return;
        }
        let drawings = reach::tests::deepest();
        std::thread::scope(|scope| {
            for (name, bytes) in &drawings {
                let draw = || draw(bytes, 64.0).map(|_| ());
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
