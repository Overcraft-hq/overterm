//! Icons drawn from the outlines of the app's own symbols, where GPUI can't
//! be asked for that font: a small picture each, which GPUI keeps one of for
//! every size and gives the colour of the text (docs/rust.md, The fonts inside
//! the app).

use crate::metrics::Metrics;
use crate::runs;
use gpui::SharedString;
use overterm_fonts::outline::{Piece, Symbols};
use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::hash::{DefaultHasher, Hash as _, Hasher as _};
use std::rc::Rc;

/// An icon in its cells. Places are in pixels of the screen from the cell's
/// top left corner, whole ones, for its edges to be where they were made.
pub struct Icon {
    /// GPUI keeps the picture by this.
    pub name: SharedString,
    pub svg: Vec<u8>,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

/// By character and how many cells it has; none for one the file lacks.
type Made = HashMap<(char, u16), Option<Rc<Icon>>>;

pub struct Icons {
    symbols: Symbols,
    /// Of the font, in pixels of the screen.
    size: f32,
    cell: f32,
    /// The middle of the text, from the cell's top.
    middle: f32,
    /// By character and the cells it may take.
    made: RefCell<Made>,
}

impl Icons {
    /// `size` is the font's and `middle` how far the text's middle is over its
    /// baseline, in pixels of the window.
    pub fn new(size: f32, middle: f32, metrics: &Metrics) -> Option<Self> {
        Some(Self {
            symbols: Symbols::new()?,
            size: size * metrics.scale,
            cell: metrics.width,
            middle: metrics.baseline - middle * metrics.scale,
            made: RefCell::default(),
        })
    }

    /// None for a character the symbols don't have.
    pub fn icon(&self, char: char, room: u16) -> Option<Rc<Icon>> {
        self.made.borrow_mut().entry((char, room)).or_insert_with(|| self.make(char, room)).clone()
    }

    fn make(&self, char: char, room: u16) -> Option<Rc<Icon>> {
        let outline = self.symbols.outline(char)?;
        let (scale, left) = runs::fit_narrow(outline.advance * self.size, self.cell, room);
        let size = self.size * scale;
        let (ascent, descent) = self.symbols.height();
        let baseline = self.middle + (ascent - descent) / 2.0 * size;
        let at = |x: f32, y: f32| (left + x * size, baseline + y * size);
        // A curve is inside the triangle of its three points.
        let points = outline.pieces.iter().flat_map(|piece| match *piece {
            Piece::Move(x, y) | Piece::Line(x, y) => vec![at(x, y)],
            Piece::Curve(x1, y1, x, y) => vec![at(x1, y1), at(x, y)],
            Piece::Close => Vec::new(),
        });
        let mut sides = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for (x, y) in points {
            sides = [sides[0].min(x), sides[1].min(y), sides[2].max(x), sides[3].max(y)];
        }
        let [x, y] = [sides[0].floor(), sides[1].floor()];
        let [w, h] = [sides[2].ceil() - x, sides[3].ceil() - y];
        if !(w >= 1.0 && h >= 1.0) {
            return None;
        }
        let mut svg = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}"><path d=""#
        );
        let at = |px: f32, py: f32| {
            let (px, py) = at(px, py);
            (px - x, py - y)
        };
        for piece in &outline.pieces {
            let _ = match *piece {
                Piece::Move(x, y) => {
                    let (x, y) = at(x, y);
                    write!(svg, "M{x:.3} {y:.3}")
                }
                Piece::Line(x, y) => {
                    let (x, y) = at(x, y);
                    write!(svg, "L{x:.3} {y:.3}")
                }
                Piece::Curve(x1, y1, x, y) => {
                    let ((x1, y1), (x, y)) = (at(x1, y1), at(x, y));
                    write!(svg, "Q{x1:.3} {y1:.3} {x:.3} {y:.3}")
                }
                Piece::Close => write!(svg, "Z"),
            };
        }
        svg.push_str(r#""/></svg>"#);
        // The same picture by the same name, in whichever pane.
        let mut hash = DefaultHasher::new();
        svg.hash(&mut hash);
        let name = format!("overterm-icon-{:016x}", hash.finish()).into();
        Some(Rc::new(Icon { name, svg: svg.into_bytes(), x, y, w, h }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::metrics::FontMeasure;
    use std::sync::Arc;

    const FONT: FontMeasure = FontMeasure {
        advance: 9.6,
        ascent: 16.3,
        descent: 4.8,
        line_gap: 0.0,
        size: 16.0,
        underline: None,
    };

    fn icons(scale: f32) -> (Icons, Metrics) {
        let metrics = Metrics::new(FONT, 1.0, scale);
        let middle = (FONT.ascent - FONT.descent) / 2.0;
        (Icons::new(FONT.size, middle, &metrics).unwrap(), metrics)
    }

    #[test]
    fn an_icon_is_in_its_cells_on_whole_pixels() {
        for scale in [1.0, 1.5, 2.0] {
            let (icons, metrics) = icons(scale);
            for char in ['\u{f015}', '\u{f408}', '\u{f0a1e}', '\u{e7a8}', '\u{2665}'] {
                let widths = [1, 2].map(|room| {
                    let icon = icons.icon(char, room).unwrap();
                    for side in [icon.x, icon.y, icon.w, icon.h] {
                        assert_eq!(side, side.round());
                    }
                    // Some reach a little over what they say is their width.
                    let most = metrics.width * f32::from(room) + 2.0 * scale;
                    assert!(icon.x + icon.w <= most, "{char:?} {}", icon.x + icon.w);
                    assert!(icon.y >= 0.0 && icon.y + icon.h <= metrics.height, "{char:?}");
                    icon.w
                });
                assert!(widths[1] >= widths[0]);
            }
            assert!(icons.icon('a', 1).is_none());
        }
    }

    #[test]
    fn one_picture_is_kept_for_all_the_panes() {
        let name = |scale, room| icons(scale).0.icon('\u{f015}', room).unwrap().name.clone();
        assert_eq!(name(1.0, 2), name(1.0, 2));
        assert_ne!(name(1.0, 2), name(1.0, 1));
        assert_ne!(name(1.0, 2), name(2.0, 2));
    }

    #[test]
    fn gpui_draws_the_picture_the_size_it_says() {
        let icon = icons(2.0).0.icon('\u{f408}', 2).unwrap();
        let picture =
            gpui::SvgRenderer::new(Arc::new(())).render_single_frame(&icon.svg, 1.0).unwrap();
        // It makes them twice as large.
        let size = picture.size(0);
        assert_eq!((size.width.0, size.height.0), (icon.w as i32 * 2, icon.h as i32 * 2));
        let ink = |pixel: &[u8]| u64::from(pixel[3]);
        let pixels = picture.as_bytes(0).unwrap();
        let full: u64 = pixels.chunks(4).map(ink).sum::<u64>() / 255;
        // GitHub's mark: a disc with a cat left out of it.
        let part = full as f32 / (pixels.len() / 4) as f32;
        assert!((0.35..0.75).contains(&part), "{part}");
    }
}
