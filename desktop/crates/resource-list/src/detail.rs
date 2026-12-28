//! What is looked at closely, beside the list: one pane, as wide as the person
//! dragged it.

use std::cell::Cell;
use std::rc::Rc;

use gpui::{
    AnyElement, Context, CursorStyle, IntoElement, MouseButton, MouseDownEvent, Pixels, Render,
    canvas, div, prelude::*, px,
};
use overterm_window::ChromeTheme;

use crate::view::drags;

/// The least that the pane and the list keep, and the most the pane gets.
const LEAST: f32 = 320.0;
const MOST: f32 = 640.0;
/// Of the room that both have, until the person said otherwise, up to so much.
const SHARE: f32 = 0.45;
const USUAL: f32 = 560.0;
/// What takes the pointer at the pane's edge.
const EDGE: Pixels = px(8.0);

/// How wide a page's detail is.
#[derive(Default)]
pub struct Detail {
    /// As the person dragged it, for a page that remembers it.
    pub wanted: Option<f32>,
    /// Where the pointer went down, and how wide it was then.
    drag: Option<(Pixels, f32)>,
    /// What the list and the pane have together, as it was drawn last.
    room: Rc<Cell<f32>>,
}

impl Detail {
    /// Its width isn't one to remember yet.
    pub fn is_dragged(&self) -> bool {
        self.drag.is_some()
    }

    pub fn width(&self) -> f32 {
        width(self.room.get(), self.wanted)
    }
}

fn width(room: f32, wanted: Option<f32>) -> f32 {
    let most = (room - LEAST).clamp(LEAST, MOST);
    wanted.unwrap_or((room * SHARE).min(USUAL)).clamp(LEAST, most)
}

/// `list`, and `shown` beside it. `of` is where the page keeps its [`Detail`];
/// two presses on the edge between them put its width back.
pub fn with_detail<T: Render>(
    page: &mut T,
    of: fn(&mut T) -> &mut Detail,
    list: impl IntoElement,
    shown: Option<AnyElement>,
    theme: &ChromeTheme,
    cx: &mut Context<T>,
) -> AnyElement {
    let detail = of(page);
    let (wide, is_dragged) = (detail.width(), detail.drag.is_some());
    let (room, view) = (detail.room.clone(), cx.entity());
    let measure = canvas(
        move |bounds, _, cx| {
            let now = f32::from(bounds.size.width);
            if room.replace(now) != now {
                view.update(cx, |_, cx| cx.notify());
            }
        },
        |_, (), _, _| {},
    );
    let edge = div()
        .id("the detail’s edge")
        .absolute()
        .top_0()
        .left(-EDGE / 2.0)
        .w(EDGE)
        .h_full()
        .occlude()
        .cursor(CursorStyle::ResizeLeftRight)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |page, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                let detail = of(page);
                if event.click_count == 2 {
                    (detail.wanted, detail.drag) = (None, None);
                } else {
                    detail.drag = Some((event.position.x, detail.width()));
                }
                cx.notify();
            }),
        );
    let follow = is_dragged.then(|| {
        drags(
            cx,
            move |page, at, cx| {
                let detail = of(page);
                if let Some((from, before)) = detail.drag {
                    let wanted = before + f32::from(from - at);
                    detail.wanted = Some(width(detail.room.get(), Some(wanted)));
                    cx.notify();
                }
            },
            move |page, cx| {
                if of(page).drag.take().is_some() {
                    cx.notify();
                }
            },
        )
    });
    let shown = shown.map(|it| {
        div()
            .relative()
            .flex_none()
            .w(px(wide))
            .h_full()
            .border_l_1()
            .border_color(theme.border)
            .child(it)
            .child(edge)
    });
    div()
        .relative()
        .size_full()
        .flex()
        .child(measure.absolute().size_full())
        .child(div().flex_1().min_w_0().h_full().child(list))
        .children(shown)
        .children(follow)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_keeps_its_room() {
        assert_eq!(width(1_000.0, None), 450.0);
        assert_eq!(width(2_000.0, None), 560.0);
        assert_eq!(width(2_000.0, Some(900.0)), 640.0);
        assert_eq!(width(800.0, Some(600.0)), 480.0);
        assert_eq!(width(1_000.0, Some(20.0)), 320.0);
        // Before anything was drawn, and in a window too narrow for both.
        assert_eq!(width(0.0, None), 320.0);
    }
}
