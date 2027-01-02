//! The picture behind the text of every terminal: read once for all the panes that
//! have the same, beside the interface, and let go of with the last of them.
//!
//! It lies on the pane's own ground and under everything the program draws, so what a
//! program gives a ground of its own covers it. As strong as the person wants it by its
//! pixels: GPUI draws a picture whole.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use ghostty_config::PictureFit;
use gpui::{
    App, AppContext as _, Bounds, Entity, Global, Pixels, RenderImage, Size, Task, WeakEntity, px,
    size,
};
use image::{DynamicImage, ImageDecoder as _, ImageReader, Limits};

/// What the person wants there.
#[derive(Clone, Debug, PartialEq)]
pub struct Behind {
    pub file: PathBuf,
    /// 1 for all of it.
    pub opacity: f32,
    pub fit: PictureFit,
}

/// The longest side that is kept. A larger one is made smaller, so that a photograph
/// takes 64 MB at most.
const SIDE: u32 = 4096;
/// The longest that is read at all.
const LONGEST: u32 = 20_000;

/// By the file and how strong it is, in bits.
type Key = (PathBuf, u32);

#[derive(Default)]
struct Known(HashMap<Key, WeakEntity<Read>>);

impl Global for Known {}

/// One that is there, or on its way. Kept by the panes it is behind.
pub struct Read {
    image: Option<Arc<RenderImage>>,
    _reading: Task<()>,
}

impl Read {
    /// None while it is read, and for a file that is no picture.
    pub fn image(&self) -> Option<Arc<RenderImage>> {
        self.image.clone()
    }
}

/// Asks for it, or gives what another pane asked for. A file that is written again is
/// read again when nobody has the old one any more.
pub fn ask(behind: &Behind, cx: &mut App) -> Entity<Read> {
    let key = (behind.file.clone(), behind.opacity.to_bits());
    let known = &mut cx.default_global::<Known>().0;
    known.retain(|_, read| read.upgrade().is_some());
    if let Some(read) = known.get(&key).and_then(WeakEntity::upgrade) {
        return read;
    }
    let read = cx.new(|cx| {
        cx.on_release(|read: &mut Read, cx| {
            if let Some(image) = read.image.take() {
                cx.drop_image(image, None);
            }
        })
        .detach();
        let Behind { file, opacity, .. } = behind.clone();
        let image = cx.background_executor().spawn(async move {
            made(&file, opacity)
                .inspect_err(|why| eprintln!("overterm: {}: {why}", file.display()))
                .ok()
        });
        let reading = cx.spawn(async move |read, cx| {
            let image = image.await;
            let _ = read.update(cx, |read: &mut Read, cx| {
                read.image = image;
                cx.refresh_windows();
            });
        });
        Read { image: None, _reading: reading }
    });
    cx.default_global::<Known>().0.insert(key, read.downgrade());
    read
}

fn made(file: &Path, opacity: f32) -> Result<Arc<RenderImage>, image::ImageError> {
    // Before it is opened: a pipe would be waited for.
    if !file.metadata()?.is_file() {
        return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
    }
    let mut reader = ImageReader::open(file)?.with_guessed_format()?;
    let mut limits = Limits::default();
    (limits.max_image_width, limits.max_image_height) = (Some(LONGEST), Some(LONGEST));
    reader.limits(limits);
    let mut decoder = reader.into_decoder()?;
    let turned = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    if image.width().max(image.height()) > SIDE {
        image = image.thumbnail(SIDE, SIDE);
    }
    image.apply_orientation(turned);
    let mut image = image.into_rgba8();
    for pixel in image.pixels_mut() {
        // As GPUI has them.
        pixel.0.swap(0, 2);
        pixel.0[3] = (f32::from(pixel.0[3]) * opacity).round() as u8;
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(image)])))
}

/// Where it lies behind `pane`: in its middle, and wider or higher than it where it
/// covers it. `pixel` is one of the screen's.
pub fn place(fit: PictureFit, pane: Bounds<Pixels>, image: [f32; 2], pixel: f32) -> Bounds<Pixels> {
    let [wide, high] = image.map(|it| it.max(1.0));
    let (across, down) = (f32::from(pane.size.width), f32::from(pane.size.height));
    let (by_width, by_height) = (across / wide, down / high);
    let whole = |scale: f32| size(px(wide * scale), px(high * scale));
    let its: Size<Pixels> = match fit {
        PictureFit::Contain => whole(by_width.min(by_height)),
        PictureFit::Cover => whole(by_width.max(by_height)),
        PictureFit::Stretch => pane.size,
        PictureFit::None => whole(pixel),
    };
    Bounds::centered_at(pane.center(), its)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{TestAppContext, point};
    use image::{Rgba, RgbaImage};

    #[test]
    fn it_lies_in_the_middle_as_the_person_wants_it() {
        let pane = Bounds::new(point(px(100.0), px(50.0)), size(px(400.0), px(200.0)));
        let of = |fit| {
            let at = place(fit, pane, [100.0, 100.0], 0.5);
            [at.left(), at.top(), at.size.width, at.size.height].map(f32::from)
        };
        assert_eq!(of(PictureFit::Contain), [200.0, 50.0, 200.0, 200.0]);
        assert_eq!(of(PictureFit::Cover), [100.0, -50.0, 400.0, 400.0]);
        assert_eq!(of(PictureFit::Stretch), [100.0, 50.0, 400.0, 200.0]);
        assert_eq!(of(PictureFit::None), [275.0, 125.0, 50.0, 50.0]);
    }

    #[test]
    fn it_is_as_strong_as_the_person_wants_it() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("red.png");
        RgbaImage::from_pixel(5000, 10, Rgba([255, 10, 0, 200])).save(&file).unwrap();
        let image = made(&file, 0.25).unwrap();
        let size = image.size(0).map(|it| it.0);
        assert_eq!((size.width, size.height), (4096, 8));
        assert_eq!(image.as_bytes(0).unwrap()[..4], [0, 10, 255, 50]);
        std::fs::write(&file, "no picture").unwrap();
        assert!(made(&file, 1.0).is_err() && made(folder.path(), 1.0).is_err());
    }

    #[gpui::test]
    fn it_is_read_once_for_all_who_have_it(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("red.png");
        RgbaImage::new(2, 2).save(&file).unwrap();
        let behind = Behind { file, opacity: 1.0, fit: PictureFit::Cover };
        let read = cx.update(|cx| ask(&behind, cx));
        // How it lies is each one's.
        let other = Behind { fit: PictureFit::None, ..behind.clone() };
        assert_eq!(cx.update(|cx| ask(&other, cx)), read);
        cx.run_until_parked();
        assert!(read.read_with(cx, |it, _| it.image().is_some()));
        let paler = Behind { opacity: 0.5, ..behind.clone() };
        assert_ne!(cx.update(|cx| ask(&paler, cx)), read);
        let gone = read.downgrade();
        drop(read);
        cx.run_until_parked();
        assert!(gone.upgrade().is_none(), "with the last who had it");
    }
}
