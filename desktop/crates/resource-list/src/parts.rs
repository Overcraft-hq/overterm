//! What a page has around its list, the same on every one: words that are
//! pressed, a section's row at the side, the sheet of its keys.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, ClickEvent, Div, ElementId, FontWeight, Pixels, SharedString, Stateful,
    Styled, Window, div, font, prelude::*, px,
};
use overterm_window::{ChromeTheme, Icon, button, icon, tip};

/// A page's first line.
const HEAD: Pixels = px(56.0);

/// Words over a list that are a button. Who has it says what it does.
pub fn words(
    id: impl Into<ElementId>,
    words: impl Into<SharedString>,
    help: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let (words, hovered) = (words.into(), theme.row_hovered);
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(words.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.0))
        .h(px(22.0))
        .px(px(6.0))
        .rounded(px(6.0))
        .text_size(px(11.0))
        .text_color(theme.text2)
        .hover(move |style| style.bg(hovered))
        .child(words)
        .tooltip(tip(help, theme))
}

/// The same, where a menu opens under it.
pub fn choice(
    id: impl Into<ElementId>,
    said: impl Into<SharedString>,
    help: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    words(id, said, help, theme).child(icon(Icon::DOWN, px(9.0), theme.text3))
}

/// Over a page's list: what it is of, what is shown of it, and at the end its keys. Where
/// that isn't wide enough for one line, `controls` go on lines of their own under the
/// first: none is ever cut off.
pub fn head(
    said: impl IntoElement,
    controls: impl IntoIterator<Item = AnyElement>,
    last: impl IntoElement,
) -> Div {
    let line = || div().flex().items_center();
    let left = line().gap(px(10.0)).flex_grow(1.0).flex_shrink(1.0).flex_basis(px(160.0));
    let controls = line().flex_wrap().gap(px(6.0)).min_w_0().py(px(8.0)).children(controls);
    let both = line().flex_wrap().gap_x(px(8.0)).flex_1().min_w_0();
    div()
        .flex()
        .flex_none()
        .gap(px(6.0))
        .pl(px(20.0))
        .pr(px(12.0))
        .child(both.child(left.min_w_0().h(HEAD).child(said)).child(controls))
        .child(line().flex_none().h(HEAD).child(last))
}

/// A page's sections, beside its list. They give way first.
pub fn at_side<T: Styled>(it: T, wide: f32) -> T {
    it.w(px(wide)).min_w(px(130.0)).flex_grow(0.0).flex_shrink(1_000.0)
}

/// The list and what is around it, beside that.
pub fn beside_side<T: Styled>(it: T) -> T {
    it.flex_grow(1.0).flex_shrink(1.0).flex_basis(px(310.0)).min_w_0()
}

/// Over some rows at the side.
pub fn caption(words: &str, theme: &ChromeTheme) -> Div {
    div()
        .px(px(12.0))
        .pb(px(2.0))
        .text_size(px(10.0))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(theme.text3)
        .child(words.to_uppercase())
}

/// A row at the side that is a button. `says`: to who can't see it.
pub fn side_row(
    id: impl Into<ElementId>,
    says: impl Into<SharedString>,
    high: f32,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let hovered = theme.row_hovered;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(says.into())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.0))
        .h(px(high))
        .px(px(12.0))
        .rounded(px(6.0))
        .hover(move |style| style.bg(hovered))
}

/// A figure or a key at the end of such a row.
pub fn side_number(words: impl Into<SharedString>, theme: &ChromeTheme) -> Div {
    div()
        .flex_none()
        .font(font(overterm_fonts::TEXT))
        .text_size(px(11.0))
        .text_color(theme.text3)
        .child(words.into())
}

/// All of a page's keys, over it until one is pressed.
pub struct Sheet<'a> {
    pub title: &'static str,
    /// Each group with its keys and what they do.
    pub keys: Vec<(&'static str, Vec<(&'a str, &'a str)>)>,
    /// The filter's words and what each takes; none, and it has no column.
    pub words: Vec<(String, String)>,
    pub note: &'static str,
}

impl Sheet<'_> {
    pub fn draw(
        self,
        theme: &ChromeTheme,
        close: impl Fn(&mut Window, &mut App) + Clone + 'static,
    ) -> AnyElement {
        let line = |sign: &str, wide: f32, title: &str| {
            let sign = div()
                .flex_none()
                .w(px(wide))
                .font(font(overterm_fonts::TEXT))
                .text_color(theme.text)
                .child(sign.to_owned());
            let title = div().flex_1().min_w_0().text_color(theme.text2).child(title.to_owned());
            div().flex().gap(px(8.0)).text_size(px(11.0)).child(sign).child(title)
        };
        let heading = |title: &str| {
            div()
                .pt(px(8.0))
                .text_size(px(10.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text3)
                .child(title.to_uppercase())
        };
        let column = || div().flex_1().min_w_0().flex().flex_col().gap(px(4.0));
        let mut keys = column();
        for (group, all) in &self.keys {
            let all = all.iter().map(|(sign, title)| line(sign, 56.0, title));
            keys = keys.child(heading(group)).children(all);
        }
        let has_words = !self.words.is_empty();
        let words = self.words.iter().map(|(name, says)| line(name, 72.0, says));
        let words =
            has_words.then(|| column().child(heading("Words of the filter")).children(words));
        let (closes, away) = (close.clone(), close);
        let shut = button("close", Icon::CLOSE, px(22.0), "Close  Esc", theme);
        let title = div()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.title),
            )
            .child(shut.on_click(move |_: &ClickEvent, window, cx| closes(window, cx)));
        let note = div().pt(px(8.0)).text_size(px(11.0)).text_color(theme.text3).child(self.note);
        let card = div()
            .id("keys")
            .role(Role::Dialog)
            .aria_label(self.title)
            .occlude()
            .w(px(860.0))
            .max_w_full()
            .max_h_full()
            .overflow_y_scroll()
            .p(px(18.0))
            .flex()
            .flex_col()
            .gap(px(6.0))
            .rounded(px(10.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .child(title)
            .child(div().flex().gap(px(24.0)).child(keys).children(words))
            .child(note);
        div()
            .id("behind the keys")
            .absolute()
            .inset_0()
            .occlude()
            .p(px(24.0))
            .flex()
            .items_center()
            .justify_center()
            .bg(theme.win.opacity(0.5))
            .on_click(move |_: &ClickEvent, window, cx| away(window, cx))
            .child(card.on_click(|_, _, cx| cx.stop_propagation()))
            .into_any_element()
    }
}
