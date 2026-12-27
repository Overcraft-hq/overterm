//! The colours and sizes of a preview's bars, and the few controls in them.
//! All of it is here to be replaced: the app has no design system in Rust yet,
//! and this is the look the editor's bars have until there is one.

use std::rc::Rc;

use gpui::{
    AnyView, App, ClickEvent, Context, Div, ElementId, FontWeight, Hsla, MouseButton, Role,
    SharedString, Stateful, Toggled, Window, div, prelude::*, px, rgb,
};
use gpui_base::input::{self as view, InputEditorStyle};
use overterm_field::edit;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Look {
    pub background: Hsla,
    pub text: Hsla,
    pub dim: Hsla,
    pub border: Hsla,
    /// Behind the bars.
    pub raised: Hsla,
    /// Behind what is on, or chosen.
    pub selection: Hsla,
    /// Behind what a person should know of.
    pub warning: Hsla,
    /// Behind what was looked for, and behind the one of it somebody is at.
    pub found: [Hsla; 2],
    /// X, Y and Z, as every CAD program has them: red, green and blue.
    pub axes: [Hsla; 3],
}

impl Look {
    /// From a terminal's colours, as the editor's look is: its background, its
    /// text's, and its first eight.
    pub fn of_terminal(background: Hsla, text: Hsla, palette: [Hsla; 8]) -> Self {
        let [_, red, green, yellow, blue, ..] = palette;
        let over = |color: Hsla, share: f32| background.blend(color.opacity(share));
        Self {
            background,
            text,
            dim: over(text, 0.6),
            border: over(text, 0.16),
            raised: over(text, 0.05),
            selection: over(blue, 0.3),
            warning: over(yellow, 0.22),
            // On white paper, whatever the terminal's colours are.
            found: [gpui::hsla(0.14, 1.0, 0.5, 0.4), gpui::hsla(0.08, 1.0, 0.5, 0.55)],
            axes: [red, green, blue],
        }
    }

    pub fn is_dark(&self) -> bool {
        self.background.l < 0.5
    }
}

impl Default for Look {
    /// The terminal's own when nobody chose any: One Dark's.
    fn default() -> Self {
        let palette = [
            0x28_2c34, 0xe0_6c75, 0x98_c379, 0xe5_c07b, 0x61_afef, 0xc6_78dd, 0x56_b6c2, 0xdc_dfe4,
        ];
        Self::of_terminal(
            rgb(0x28_2c34).into(),
            rgb(0xdc_dfe4).into(),
            palette.map(|one| rgb(one).into()),
        )
    }
}

/// A row of controls over what is shown. Narrower than they are, it scrolls.
pub(crate) fn toolbar(look: &Look, label: &'static str) -> Stateful<Div> {
    div()
        .id("tools")
        .role(Role::Toolbar)
        .aria_label(label)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .min_h(px(34.))
        .px(px(10.))
        .overflow_x_scroll()
        .border_b_1()
        .border_color(look.border)
        .bg(look.raised)
        .text_size(px(12.))
        .line_height(px(18.))
}

/// In a field somebody writes in.
pub(crate) fn field_style(look: &Look) -> InputEditorStyle {
    InputEditorStyle {
        foreground: look.text,
        muted_foreground: look.dim,
        background: look.raised,
        selection: look.selection,
        caret: look.text,
        ..Default::default()
    }
}

/// Around such a field, for the Edit menu. What is secret is not copied.
pub(crate) fn edited<E: InteractiveElement>(around: E, is_secret: bool) -> E {
    let names: edit::Names = [
        Some(Box::new(view::Undo)),
        Some(Box::new(view::Redo)),
        (!is_secret).then(|| Box::new(view::Cut) as _),
        (!is_secret).then(|| Box::new(view::Copy) as _),
        Some(Box::new(view::Paste)),
        Some(Box::new(view::SelectAll)),
    ];
    edit::known_as(around, names)
}

/// Between two groups of controls.
pub(crate) fn rule(look: &Look) -> Div {
    div().flex_none().w(px(1.)).h(px(16.)).mx(px(3.)).bg(look.border)
}

/// Over a file that is text and more: which of the two is seen. `keys` turn it,
/// as a person reads them; `press` is told whether the text is wanted.
pub fn switch(
    look: &Look,
    shows_text: bool,
    keys: &str,
    press: impl Fn(&bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let press = Rc::new(press);
    let one = |title: &'static str, help: &str, is_text: bool| {
        let press = Rc::clone(&press);
        control(title, title)
            .help(format!("{help} ({keys})"))
            .on(shows_text == is_text)
            .press(look, move |_, window, cx| press(&is_text, window, cx))
    };
    toolbar(look, "Text or Preview")
        .id("switch")
        .child(one("Text", "The file as it is written", true))
        .child(one("Preview", "The file as it looks", false))
}

/// What a control does when it is pressed.
type Press = dyn Fn(&ClickEvent, &mut Window, &mut App) + 'static;

pub(crate) struct Control {
    id: ElementId,
    title: SharedString,
    help: SharedString,
    /// On or off, for one that stays pressed.
    is_on: Option<bool>,
}

pub(crate) fn control(id: impl Into<ElementId>, title: impl Into<SharedString>) -> Control {
    Control { id: id.into(), title: title.into(), help: SharedString::default(), is_on: None }
}

impl Control {
    /// What it does, and the key that does it too.
    pub fn help(mut self, help: impl Into<SharedString>) -> Self {
        self.help = help.into();
        self
    }

    pub fn on(mut self, is_on: bool) -> Self {
        self.is_on = Some(is_on);
        self
    }

    pub fn press(
        self,
        look: &Look,
        press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Stateful<Div> {
        let press: Box<Press> = Box::new(press);
        let (look, is_on) = (*look, self.is_on == Some(true));
        div()
            .id(self.id)
            .role(Role::Button)
            .aria_label(self.title.clone())
            .when(!self.help.is_empty(), |button| {
                button.aria_description(self.help.clone()).tooltip(hint(self.help, look))
            })
            .when_some(self.is_on, |button, is_on| {
                button.aria_toggled(if is_on { Toggled::True } else { Toggled::False })
            })
            .flex_none()
            .px(px(7.))
            .py(px(2.))
            .rounded(px(4.))
            .cursor_pointer()
            .whitespace_nowrap()
            .text_color(if is_on { look.text } else { look.dim })
            .when(is_on, |button| button.bg(look.selection))
            .hover(move |style| {
                let style = style.text_color(look.text);
                if is_on { style } else { style.bg(look.text.opacity(0.1)) }
            })
            // The keyboard stays with what is shown.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(move |event, window, cx| press(event, window, cx))
            .child(self.title)
    }
}

/// A few words by the pointer.
struct Hint {
    words: SharedString,
    look: Look,
}

pub(crate) fn hint(words: SharedString, look: Look) -> impl Fn(&mut Window, &mut App) -> AnyView {
    move |_, cx| cx.new(|_| Hint { words: words.clone(), look }).into()
}

impl Render for Hint {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(5.))
            .border_1()
            .border_color(self.look.border)
            .bg(self.look.background.blend(self.look.text.opacity(0.08)))
            .text_color(self.look.text)
            .text_size(px(12.))
            .line_height(px(17.))
            .child(self.words.clone())
    }
}

/// A sentence in a bar of its own.
pub(crate) fn note(
    look: &Look,
    id: impl Into<ElementId>,
    words: impl Into<SharedString>,
    is_warning: bool,
) -> Stateful<Div> {
    let words = words.into();
    div()
        .id(id)
        .role(if is_warning { Role::Alert } else { Role::Note })
        .aria_label(words.clone())
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(5.))
        .border_color(look.border)
        .when(is_warning, |note| note.bg(look.warning))
        .text_color(if is_warning { look.text } else { look.dim })
        .text_size(px(12.))
        .line_height(px(17.))
        .child(div().min_w_0().flex_1().child(words))
}

/// What there is to know in a line, under what is shown.
pub(crate) fn line(look: &Look, words: impl Into<SharedString>) -> Stateful<Div> {
    let words = words.into();
    div()
        .id("line")
        .role(Role::Status)
        .aria_label(words.clone())
        .flex_none()
        .px(px(12.))
        .py(px(5.))
        .border_t_1()
        .border_color(look.border)
        .text_color(look.dim)
        .text_size(px(12.))
        .line_height(px(17.))
        .truncate()
        .tooltip(hint(words.clone(), *look))
        .child(words)
}

/// In the middle of nothing: why there is nothing, and what can be done.
pub(crate) fn empty(look: &Look, words: impl Into<SharedString>) -> Stateful<Div> {
    let words = words.into();
    div()
        .id("empty")
        .role(Role::Status)
        .aria_label(words.clone())
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .p(px(24.))
        .text_color(look.dim)
        .text_size(px(13.))
        .line_height(px(19.))
        .child(div().max_w(px(460.)).text_center().child(words))
}

/// A box with a tick in it, or none.
pub(crate) fn tick(look: &Look, is_on: bool) -> Div {
    div()
        .flex_none()
        .size(px(12.))
        .rounded(px(3.))
        .border_1()
        .border_color(look.dim)
        .p(px(2.))
        .when(is_on, |tick| tick.child(div().size_full().rounded(px(1.)).bg(look.text)))
}

/// The weight of a list's heading.
pub(crate) const HEADING: FontWeight = FontWeight::SEMIBOLD;

/// A list of things to do, where the pointer is; the first that is pressed
/// closes it, and so does a press anywhere else.
pub(crate) fn menu(look: &Look) -> Stateful<Div> {
    div()
        .id("menu")
        .role(Role::Menu)
        .occlude()
        .flex()
        .flex_col()
        .p(px(4.))
        .min_w(px(150.))
        .rounded(px(6.))
        .border_1()
        .border_color(look.border)
        .bg(look.background.blend(look.text.opacity(0.08)))
        .shadow_md()
        .text_color(look.text)
        .text_size(px(12.))
        .line_height(px(18.))
}

pub(crate) fn menu_item(look: &Look, title: &'static str) -> Stateful<Div> {
    let selection = look.selection;
    div()
        .id(title)
        .role(Role::MenuItem)
        .aria_label(title)
        .px(px(8.))
        .py(px(3.))
        .rounded(px(4.))
        .cursor_pointer()
        .hover(move |style| style.bg(selection))
        .child(title)
}
