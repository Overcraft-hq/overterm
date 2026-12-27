//! A page as it is painted: white paper, what was drawn of it so far, and what
//! is marked on it.

use std::sync::Arc;

use gpui::{
    App, Bounds, Corners, Hsla, Pixels as Px, SharedString, TextAlign, TextRun, Window, black,
    fill, font, point, px, size,
};

use super::tiles::Part;

pub(crate) struct Sheet {
    pub number: usize,
    /// Left, top, width and height in the view.
    pub area: [f64; 4],
    /// In the window's pixels.
    pub size: [u32; 2],
    pub parts: Vec<Part>,
    /// In points: left, top, right and bottom.
    pub marks: Vec<([f32; 4], Hsla)>,
    /// The interface's pixels a point.
    pub scale: f32,
    /// In place of a page that can't be drawn.
    pub why: Option<SharedString>,
    pub said: Option<SharedString>,
}

impl Sheet {
    /// Each pixel of a picture is one of the window's: a page stands where one
    /// begins, and is as many of them wide as its picture is.
    pub fn paint(&self, bounds: Bounds<Px>, edge: Hsla, window: &mut Window, cx: &mut App) {
        let factor = window.scale_factor();
        let [left, top, ..] = self.area;
        let snapped = |side: f64, from: Px| {
            px(((f64::from(from) + side) * f64::from(factor)).round() as f32 / factor)
        };
        let origin = point(snapped(left, bounds.left()), snapped(top, bounds.top()));
        let [width, height] = self.size.map(|side| side as f32 / factor);
        let page = Bounds::new(origin, size(px(width), px(height)));
        let line = px(1.0 / factor);
        window.paint_quad(fill(page.dilate(line), edge));
        window.paint_quad(fill(page, gpui::white()));
        for (picture, [left, top, right, bottom]) in &self.parts {
            let at = |x: f64, y: f64| {
                let [x, y] = [x * f64::from(width), y * f64::from(height)];
                origin + point(px(x as f32), px(y as f32))
            };
            let part = Bounds::from_corners(at(*left, *top), at(*right, *bottom));
            let picture = Arc::clone(picture);
            let _ = window.paint_image(part, part, Corners::default(), picture, 0, false);
        }
        for ([left, top, right, bottom], color) in &self.marks {
            let at = |x: f32, y: f32| origin + point(px(x * self.scale), px(y * self.scale));
            let bar = Bounds::from_corners(at(*left, *top), at(*right, *bottom));
            window.paint_quad(fill(bar.intersect(&page), *color));
        }
        if let Some(why) = &self.why {
            let run = TextRun {
                len: why.len(),
                font: font(overterm_fonts::TEXT),
                color: black().opacity(0.6),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let room = Some(px((width - 24.0).max(40.0)));
            let shaped = window.text_system().shape_text(why.clone(), px(13.), &[run], room, None);
            let mut at = origin + point(px(12.), px((height / 2.0 - 20.0).max(4.0)));
            for text in shaped.into_iter().flatten() {
                let _ = text.paint(at, px(18.), TextAlign::Center, Some(page), window, cx);
                at.y += text.size(px(18.)).height;
            }
        }
    }
}
