//! A row of cells beside a name, drawn.

use std::sync::Arc;

use gpui::{IntoElement, bounds, canvas, fill, point, prelude::*, px, size};
use overterm_chart::strip::{highest, strip};
use overterm_window::ChromeTheme;

use crate::colors;

/// What something used, a bar for each stretch of time, the oldest first. `cells`: parts of
/// `whole`; without one, of the highest of them, which says nothing of how much that is: all in
/// one colour then. Where nothing was measured there is only a line at the foot. Whoever draws it
/// gives it its size.
pub fn cells(
    cells: Arc<[Option<f64>]>,
    whole: Option<f64>,
    theme: &ChromeTheme,
) -> impl IntoElement + Styled + use<> {
    let (is_dark, plain, none) = (theme.is_dark, theme.text3, theme.text3.opacity(0.5));
    canvas(
        |_, _, _| (),
        move |place, (), window, _| {
            let room = (f32::from(place.size.width), f32::from(place.size.height));
            let of = whole.unwrap_or_else(|| highest(&cells));
            for bar in strip(&cells, of, room) {
                let ink = match bar.heat {
                    None => none,
                    Some(_) if whole.is_none() => plain,
                    Some(heat) => colors::heat(heat, is_dark),
                };
                let from = place.origin + point(px(bar.x), px(bar.y));
                // A little less than a cell, so that one is told from the next.
                let wide = (bar.width - 0.5).max(0.5);
                window.paint_quad(fill(bounds(from, size(px(wide), px(bar.height))), ink));
            }
        },
    )
}
