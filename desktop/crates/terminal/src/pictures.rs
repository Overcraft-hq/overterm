//! Images programs show (Kitty's protocol): their pixels as GPUI takes them,
//! kept while they are on the screen.

use crate::metrics::Metrics;
use ghostty_vt::{Image, Layer, Placement};
use gpui::RenderImage;
use std::sync::Arc;

/// An image as it is drawn. Places are in pixels of the screen from the grid's
/// corner: x, y, width, height.
pub struct Picture {
    pub image: Arc<RenderImage>,
    pub layer: Layer,
    /// The part to be seen.
    pub seen: (f32, f32, f32, f32),
    /// Where the whole image would lie, for that part to be where it is.
    pub whole: (f32, f32, f32, f32),
}

/// The key of an image: its number, and what changes with its pixels.
pub type Name = (u32, u64);

pub fn name(image: &Image) -> Name {
    (image.id, image.generation)
}

/// Where a placement's part of its image lies, and the whole of it.
pub fn place(placement: &Placement, metrics: &Metrics) -> Option<(Rect, Rect)> {
    let (x, y, w, h) = placement.source;
    let (across, down) = placement.size;
    if w == 0 || h == 0 || across == 0 || down == 0 {
        return None;
    }
    let left = placement.col as f32 * metrics.width + placement.offset.0 as f32;
    let top = placement.row as f32 * metrics.height + placement.offset.1 as f32;
    let (across, down) = (across as f32, down as f32);
    let (wide, high) = (across / w as f32, down / h as f32);
    let whole = (
        left - x as f32 * wide,
        top - y as f32 * high,
        placement.image.width as f32 * wide,
        placement.image.height as f32 * high,
    );
    Some(((left, top, across, down), whole))
}

type Rect = (f32, f32, f32, f32);

/// The image in GPUI's order of colours. It takes as long as the image is
/// large: not on the interface's thread.
pub fn render(image: &Image) -> Option<Arc<RenderImage>> {
    let mut pixels = image.pixels.to_vec();
    for pixel in pixels.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let buffer = image::RgbaImage::from_raw(image.width, image.height, pixels)?;
    Some(Arc::new(RenderImage::new([image::Frame::new(buffer)])))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::FontMeasure;

    #[test]
    fn a_part_of_an_image_is_where_the_whole_would_have_it() {
        let font = FontMeasure {
            advance: 10.0,
            ascent: 15.0,
            descent: 5.0,
            line_gap: 0.0,
            size: 14.0,
            underline: None,
        };
        let metrics = Metrics::new(font, 1.0, 1.0);
        let image = Arc::new(Image {
            id: 1,
            generation: 1,
            width: 100,
            height: 50,
            pixels: vec![0; 100 * 50 * 4].into(),
        });
        let placement = Placement {
            image,
            layer: Layer::AboveText,
            z: 0,
            col: 2,
            row: -1,
            offset: (3, 4),
            size: (40, 20),
            source: (50, 25, 20, 10),
        };
        let (seen, whole) = place(&placement, &metrics).unwrap();
        assert_eq!(seen, (23.0, -16.0, 40.0, 20.0));
        assert_eq!(whole, (-77.0, -66.0, 200.0, 100.0));
        assert!(place(&Placement { size: (0, 5), ..placement }, &metrics).is_none());
    }

    #[test]
    fn colours_are_put_in_the_order_gpui_draws_them() {
        let image = Image {
            id: 1,
            generation: 0,
            width: 2,
            height: 1,
            pixels: vec![1, 2, 3, 4, 5, 6, 7, 8].into(),
        };
        let rendered = render(&image).unwrap();
        assert_eq!(rendered.as_bytes(0), Some(&[3, 2, 1, 4, 7, 6, 5, 8][..]));
        assert!(render(&Image { width: 3, ..image }).is_none());
    }
}
