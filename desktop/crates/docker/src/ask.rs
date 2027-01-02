//! A sheet over the page that asks for words: a container's new name, its
//! settings. It says what is wrong as it is typed and stays open until the
//! page says it is done; Esc or Cancel closes it.

use gpui::accesskit::Role;
use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, Render,
    SharedString, Subscription, Window, div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_window::{ChromeTheme, color, push, status};

pub enum AskEvent {
    /// What is typed changed: the page says again what is wrong.
    Changed,
    Done,
    Cancelled,
    /// A field's clipboard, which it leaves to whoever has it.
    Said(Entity<Field>, FieldEvent),
}

pub struct Ask {
    pub title: SharedString,
    pub about: Option<SharedString>,
    /// What would be refused, in red: the button waits for it to go.
    pub problem: Option<String>,
    /// Said under it, not in the way: a caution, the command it equals.
    pub notes: Vec<String>,
    pub fields: Vec<(SharedString, Entity<Field>)>,
    /// One of a few, as chips: its words and the one chosen.
    pub choice: Option<(SharedString, Vec<&'static str>, usize)>,
    pub button: SharedString,
    theme: ChromeTheme,
    focus: FocusHandle,
    _hears: Vec<Subscription>,
}

impl EventEmitter<AskEvent> for Ask {}

impl Focusable for Ask {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Ask {
    /// `fields`: each one's label and what it holds first.
    pub fn new(
        title: impl Into<SharedString>,
        fields: &[(&'static str, String)],
        button: impl Into<SharedString>,
        theme: &ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.3),
        };
        let mut made = Vec::new();
        let mut hears = Vec::new();
        for (label, text) in fields {
            let field = cx.new(|cx| {
                let mut field = Field::new(*label, cx);
                field.colors = colors;
                field.set_text(text, cx);
                field
            });
            hears.push(here::subscribe(&field, window, cx, Self::field_said));
            made.push(((*label).into(), field));
        }
        if let Some((_, first)) = made.first() {
            window.focus(&first.focus_handle(cx), cx);
            first.update(cx, |it, cx| it.select_all(cx));
        }
        Self {
            title: title.into(),
            about: None,
            problem: None,
            notes: Vec::new(),
            fields: made,
            choice: None,
            button: button.into(),
            theme: *theme,
            focus: cx.focus_handle(),
            _hears: hears,
        }
    }

    pub fn text(&self, at: usize, cx: &gpui::App) -> String {
        self.fields.get(at).map(|it| it.1.read(cx).text().to_owned()).unwrap_or_default()
    }

    pub fn chosen(&self) -> Option<&'static str> {
        self.choice.as_ref().and_then(|(_, all, at)| all.get(*at).copied())
    }

    fn field_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => cx.emit(AskEvent::Changed),
            FieldEvent::Entered(_) => cx.emit(AskEvent::Done),
            FieldEvent::Escaped => cx.emit(AskEvent::Cancelled),
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                cx.emit(AskEvent::Said(field.clone(), event.clone()));
            }
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" {
            cx.emit(AskEvent::Cancelled);
            cx.stop_propagation();
        }
    }
}

impl Render for Ask {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let label = |words: SharedString| {
            div().w(px(90.0)).flex_none().text_color(theme.text2).child(words)
        };
        let fields = self.fields.iter().map(|(name, field)| {
            div().flex().items_center().gap(px(8.0)).child(label(name.clone())).child(
                div()
                    .flex_1()
                    .h(px(26.0))
                    .px(px(8.0))
                    .flex()
                    .items_center()
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(theme.menu_edge)
                    .bg(theme.term)
                    .child(field.clone()),
            )
        });
        let mut choice = None;
        if let Some((name, all, chosen)) = self.choice.clone() {
            let mut chips = Vec::new();
            for (at, words) in all.into_iter().enumerate() {
                let chip = push(words, at == chosen, &theme).h(px(22.0));
                chips.push(chip.on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(choice) = &mut this.choice {
                        choice.2 = at;
                    }
                    cx.emit(AskEvent::Changed);
                    cx.notify();
                })));
            }
            let chips = div().flex().flex_wrap().gap(px(4.0)).children(chips);
            choice = Some(div().flex().items_center().gap(px(8.0)).child(label(name)).child(chips));
        }
        let is_refused = self.problem.is_some();
        let yes = push(self.button.clone(), !is_refused, &theme)
            .debug_selector(|| "ask yes".into())
            .when(!is_refused, |it| {
                it.on_click(cx.listener(|_, _, _, cx| cx.emit(AskEvent::Done)))
            });
        let no = push("Cancel", false, &theme)
            .debug_selector(|| "ask no".into())
            .on_click(cx.listener(|_, _, _, cx| cx.emit(AskEvent::Cancelled)));
        let card = div()
            .id("ask")
            .role(Role::Dialog)
            .aria_label(self.title.clone())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .w(px(460.0))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .rounded(px(10.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(12.0))
            .text_color(theme.text)
            .child(div().font_weight(FontWeight::SEMIBOLD).child(self.title.clone()))
            .children(self.about.clone().map(|it| div().text_color(theme.text2).child(it)))
            .children(fields)
            .children(choice)
            .children(self.problem.clone().map(|it| {
                div()
                    .debug_selector(|| "ask problem".into())
                    .text_color(color(status::FAILED))
                    .child(it)
            }))
            .children(self.notes.iter().map(|it| div().text_color(theme.text3).child(it.clone())))
            .child(div().flex().justify_end().gap(px(8.0)).child(no).child(yes));
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.25))
            .child(card)
    }
}
