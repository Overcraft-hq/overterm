//! Where a list's filter is typed.

use gpui::{Div, Entity, div, prelude::*, px};
use overterm_field::Field;
use overterm_window::{ChromeTheme, Icon, icon};

/// A field with a picture before it. Whoever draws it gives it its width.
pub fn filter_box(field: &Entity<Field>, picture: Icon, theme: &ChromeTheme) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .h(px(24.0))
        .px(px(8.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(theme.menu_edge)
        .bg(theme.term)
        .text_size(px(12.0))
        .child(icon(picture, px(12.0), theme.text3))
        .child(div().flex_1().min_w_0().child(field.clone()))
}
