//! A question over the window: what is about to happen, in lines, and a yes that may want a
//! name. Whoever asks gets one answer, and none twice.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Context, Entity, FocusHandle, Focusable as _, FontWeight, KeyDownEvent,
    MouseButton, Render, Subscription, Window, deferred, div, point, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_terraform::apply::Question;
use overterm_window::{ChromeTheme, color, push, status, tip};

/// What the person said to it. `None` is no.
pub(crate) type Said = Option<Yes>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Yes {
    pub typed: String,
    pub to_the_move: bool,
}

type Answered = Box<dyn FnOnce(Said, &mut Window, &mut App)>;

pub(crate) struct Asking {
    pub question: Question,
    /// Over its lines: that it is asked again.
    again: Option<&'static str>,
    pub field: Option<Entity<Field>>,
    pub agrees: bool,
    answered: Option<Answered>,
    theme: ChromeTheme,
    pub focus: FocusHandle,
    _listening: Option<Subscription>,
}

impl Asking {
    /// It has the keyboard from now on.
    pub fn new(
        question: Question,
        again: Option<&'static str>,
        theme: ChromeTheme,
        answered: impl FnOnce(Said, &mut Window, &mut App) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        let field = question.typed.as_ref().map(|name| {
            let field = cx.new(|cx| Field::new(name.clone(), cx));
            let selection = theme.accent.opacity(0.4);
            let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
            field.update(cx, |it, _| it.colors = colors);
            field
        });
        let listening = field.as_ref().map(|field| {
            here::subscribe(field, window, cx, |this, _, event, window, cx| match event {
                // Whoever typed the name has said it: Return is a yes there too.
                FieldEvent::Entered(_) => this.say_yes(window, cx),
                FieldEvent::Escaped => this.say(None, window, cx),
                _ => cx.notify(),
            })
        });
        let first = field.as_ref().map_or(focus.clone(), |it| it.focus_handle(cx));
        window.focus(&first, cx);
        Self {
            question,
            again,
            field,
            agrees: false,
            answered: Some(Box::new(answered)),
            theme,
            focus,
            _listening: listening,
        }
    }

    pub fn may(&self, cx: &App) -> bool {
        let typed = self.field.as_ref().map(|it| it.read(cx).text().to_owned());
        typed == self.question.typed && (self.question.moves.is_none() || self.agrees)
    }

    pub fn say_yes(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.may(cx) {
            // A press took the keyboard, and the name is still to be typed.
            if let Some(field) = &self.field {
                window.focus(&field.focus_handle(cx), cx);
            }
            return;
        }
        let typed = self.question.typed.clone().unwrap_or_default();
        self.say(Some(Yes { typed, to_the_move: self.agrees }), window, cx);
    }

    pub fn say(&mut self, said: Said, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(answered) = self.answered.take() {
            window.defer(cx, move |window, cx| answered(said, window, cx));
        }
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        // What is typed into the name goes on: a key that stops here is never a letter.
        if !self.focus.is_focused(window) {
            return;
        }
        // Nothing of the window's own while it is asked.
        cx.stop_propagation();
        if event.keystroke.modifiers.modified() {
            return;
        }
        match &*event.keystroke.key {
            "escape" => self.say(None, window, cx),
            // Something is gone after it: that wants a press.
            "enter" if !self.question.is_destructive => self.say_yes(window, cx),
            _ => {}
        }
    }

    fn agreement(&self, words: &str, cx: &mut Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let is_on = self.agrees;
        let square = div()
            .flex_none()
            .mt(px(2.0))
            .size(px(13.0))
            .rounded(px(3.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(if is_on { theme.accent } else { theme.icon });
        div()
            .id("agree")
            .role(Role::CheckBox)
            .aria_label(words.to_owned())
            .aria_toggled(if is_on {
                gpui::accesskit::Toggled::True
            } else {
                gpui::accesskit::Toggled::False
            })
            .tab_index(0)
            .flex()
            .gap(px(8.0))
            .cursor_pointer()
            .child(square)
            .child(div().flex_1().min_w_0().child(words.to_owned()))
            .on_click(cx.listener(|this, _, _, cx| {
                this.agrees = !this.agrees;
                cx.notify();
            }))
            .into_any_element()
    }
}

impl Render for Asking {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (theme, may) = (self.theme, self.may(cx));
        let question = self.question.clone();
        let danger = color(status::FAILED);
        let lines = question.lines.iter().map(|line| {
            // It belongs to the line above it.
            let is_under = line.starts_with("  ");
            div()
                .when(is_under, |it| it.pl(px(14.0)).text_color(theme.text2))
                .child(line.trim_start().to_owned())
        });
        let field = self.field.clone().zip(question.typed.clone()).map(|(field, name)| {
            let field = div()
                .px(px(8.0))
                .py(px(5.0))
                .rounded(px(6.0))
                .border_1()
                .border_color(theme.menu_edge)
                .bg(theme.term)
                .child(field);
            div()
                .flex()
                .flex_col()
                .gap(px(4.0))
                .child(div().text_color(theme.text2).child(format!("Type {name} to go on:")))
                .child(field)
        });
        let moves = question.moves.as_ref().map(|it| self.agreement(it, cx));
        let cancel = push("Cancel", false, &theme)
            .on_click(cx.listener(|this, _, window, cx| this.say(None, window, cx)));
        let has_name = field.is_none()
            || self
                .field
                .as_ref()
                .is_some_and(|it| Some(it.read(cx).text()) == question.typed.as_deref());
        let lacks = match has_name {
            true => "Its box isn’t ticked yet",
            false => "The name isn’t typed yet",
        };
        let yes = push(question.button, may && !question.is_destructive, &theme)
            .debug_selector(|| "say yes".into())
            .when(question.is_destructive && may, |it| it.text_color(danger))
            .when(!may, |it| it.opacity(0.5).tooltip(tip(lacks, &theme)))
            .on_click(cx.listener(|this, _, window, cx| this.say_yes(window, cx)));
        let head = if question.is_production { danger } else { theme.text2 };
        let size = window.viewport_size();
        let card = div()
            .id("question")
            .role(Role::Dialog)
            .aria_label(question.title.clone())
            .w(px(520.0))
            .max_w(size.width - px(48.0))
            .max_h(size.height - px(96.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .p(px(16.0))
            .rounded(px(12.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(
                div()
                    .text_size(px(14.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(question.title.clone()),
            )
            .child({
                let scope = question.scope.clone();
                div()
                    .debug_selector(move || format!("scope {scope}"))
                    .text_color(head)
                    .child(question.scope.clone())
            })
            .children(self.again.map(|it| div().text_color(theme.orange_text).child(it)))
            .child(
                div()
                    .id("lines")
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_h_0()
                    .gap(px(3.0))
                    .overflow_y_scroll()
                    .children(lines),
            )
            .children(moves)
            .children(field)
            .child(div().flex().justify_end().gap(px(8.0)).child(cancel).child(yes));
        let over = div()
            .occlude()
            .w(size.width)
            .h(size.height)
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::black().opacity(0.35))
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .child(card);
        deferred(gpui::anchored().position(point(px(0.0), px(0.0))).child(over)).with_priority(3)
    }
}
