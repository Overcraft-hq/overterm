//! What the window's parts have in common: a card on its ground, a small
//! button, the words that appear over one.

use gpui::{
    AnyView, App, BoxShadow, Div, ElementId, Hsla, IntoElement, MouseButton, Pixels, Render,
    SharedString, Stateful, Window, div, prelude::*, px, svg,
};

use crate::icons::{Icon, icon};
use crate::theme::ChromeTheme;

/// Between two cards, and around them all.
pub(crate) const GAP: Pixels = px(10.0);
pub(crate) const RADIUS: Pixels = px(10.0);

/// Text of the window's own is this large.
pub(crate) const TEXT: Pixels = px(12.0);

/// A card, whatever is in it. GPUI clips to squares, so the corners are drawn
/// over what is in it: a terminal that fills its last cell reaches into them.
pub(crate) fn card(theme: &ChromeTheme, ground: Hsla, content: impl IntoElement) -> Div {
    let shadow = BoxShadow::new(px(0.), px(2.), theme.card_shadow).blur_radius(px(6.));
    // The card's shadow is on the ground there too, thinner.
    let outside = theme.win.blend(theme.card_shadow.opacity(0.28));
    let corner = move |turns: f32| {
        const CORNER: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 10 10'>\
            <path d='M0 0H10A10 10 0 0 0 0 10Z'/></svg>";
        let turn = gpui::Transformation::rotate(gpui::percentage(turns));
        let corner = svg().data(CORNER.as_bytes()).with_transformation(turn);
        corner.absolute().size(RADIUS).text_color(outside)
    };
    div()
        .relative()
        .overflow_hidden()
        .rounded(RADIUS)
        .bg(ground)
        .shadow(vec![shadow])
        .child(content)
        .child(corner(0.0).top_0().left_0())
        .child(corner(0.25).top_0().right_0())
        .child(corner(0.5).bottom_0().right_0())
        .child(corner(0.75).bottom_0().left_0())
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .size_full()
                .rounded(RADIUS)
                .border_1()
                .border_color(theme.border),
        )
}

/// A press on it is on nothing that has a use for the keyboard: that stays
/// where it is. The window would have it else, and what is typed goes nowhere.
pub(crate) fn keeps_keyboard<E: InteractiveElement>(element: E) -> E {
    let all = [MouseButton::Left, MouseButton::Right, MouseButton::Middle].into_iter();
    all.fold(element, |element, button| {
        element.on_mouse_down(button, |_, window, _| window.prevent_default())
    })
}

/// A picture to press, `size` square; it says what it does over itself.
pub fn button(
    id: impl Into<ElementId>,
    picture: impl Into<Icon>,
    size: Pixels,
    says: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let (says, hovered): (SharedString, _) = (says.into(), theme.row_hovered);
    div()
        .id(id)
        .role(gpui::accesskit::Role::Button)
        .aria_label(says.clone())
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .size(size)
        .rounded(px(6.0))
        .hover(move |style| style.bg(hovered))
        .occlude()
        .child(icon(picture, size * 0.58, theme.text2))
        .tooltip(tip(says, theme))
}

/// Words over what the pointer rests on.
struct Tip {
    says: SharedString,
    theme: ChromeTheme,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let theme = &self.theme;
        let lines = self.says.lines().map(|it| div().child(it.to_owned()));
        // Away from the pointer, whose hand would lie on it.
        div().pt(px(6.0)).pl(px(6.0)).child(
            div()
                .max_w(px(360.0))
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .bg(theme.menu)
                .border_1()
                .border_color(theme.menu_edge)
                .text_size(px(11.0))
                .text_color(theme.text)
                .children(lines),
        )
    }
}

pub fn tip(
    says: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let (says, theme) = (says.into(), *theme);
    move |_, cx| cx.new(|_| Tip { says: says.clone(), theme }).into()
}

/// What an action is called and, behind it, the key it is on.
pub(crate) fn with_key(name: &str, key: Option<String>) -> SharedString {
    match key {
        Some(key) => format!("{name}  {key}").into(),
        None => name.to_owned().into(),
    }
}
