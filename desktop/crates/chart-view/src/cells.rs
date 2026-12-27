//! A row of cells beside a name, drawn.

use std::sync::Arc;

use gpui::{IntoElement, Pixels, bounds, canvas, fill, point, prelude::*, px, size};
use overterm_chart::strip::strip;
use overterm_window::ChromeTheme;

use crate::colors;

/// What something used, a bar for each stretch of time, the oldest first. `cells`: parts of
/// `whole`. Where nothing was measured there is only a line at the foot.
pub fn cells(
    cells: Arc<[Option<f64>]>,
    whole: f64,
    (width, height): (Pixels, Pixels),
    theme: &ChromeTheme,
) -> impl IntoElement + use<> {
    let (is_dark, none) = (theme.is_dark, theme.text3.opacity(0.5));
    canvas(
        |_, _, _| (),
        move |place, (), window, _| {
            let room = (f32::from(place.size.width), f32::from(place.size.height));
            for bar in strip(&cells, whole, room) {
                let ink = bar.heat.map_or(none, |heat| colors::heat(heat, is_dark));
                let from = place.origin + point(px(bar.x), px(bar.y));
                // A little less than a cell, so that one is told from the next.
                let wide = (bar.width - 0.5).max(0.5);
                window.paint_quad(fill(bounds(from, size(px(wide), px(bar.height))), ink));
            }
        },
    )
    .flex_none()
    .w(width)
    .h(height)
}
