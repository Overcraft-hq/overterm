//! A few lines to fill in, laid over the window: a snippet's name and command, or a value
//! for each of its placeholders. Return on the last line is done, ⇥ goes to the next.

use std::rc::Rc;

use gpui::{
    App, AppContext as _, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable,
    KeyDownEvent, MouseDownEvent, Pixels, Render, SharedString, Subscription, WeakEntity, Window,
    deferred, div, prelude::*, px,
};
use overterm_e2e::Node;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_window::{ChromeTheme, Workspace, over_card, over_field, over_ground, over_keys};

const WIDE: Pixels = px(520.0);

/// What is done with the lines, in their order, once they are filled in.
pub type Done = Rc<dyn Fn(Vec<String>, &mut Window, &mut App)>;

pub struct Form {
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    title: SharedString,
    button: SharedString,
    lines: Vec<(SharedString, Entity<Field>)>,
    /// The line the keyboard is in.
    at: usize,
    done: Done,
    _hearing: Vec<Subscription>,
}

impl EventEmitter<DismissEvent> for Form {}

impl Focusable for Form {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.lines[self.at].1.focus_handle(cx)
    }
}

/// Lays it over the window, the keyboard in its first line. `lines`: each one's label and
/// what is in it already.
pub fn show(
    workspace: &mut Workspace,
    title: impl Into<SharedString>,
    button: impl Into<SharedString>,
    lines: Vec<(String, String)>,
    done: Done,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let (theme, this) = (*workspace.theme(), cx.weak_entity());
    let (title, button) = (title.into(), button.into());
    let view = cx.new(|cx| Form::new(this, theme, title, button, lines, done, window, cx));
    workspace.lay_over(&view, window, cx);
    let described = view.downgrade();
    workspace.describe_over(move |window, cx| {
        described.upgrade().map_or_else(
            || Node::new("form").id("snippets.form"),
            |it| it.read(cx).describe(window, cx),
        )
    });
}

impl Form {
    #[allow(clippy::too_many_arguments)]
    fn new(
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        title: SharedString,
        button: SharedString,
        lines: Vec<(String, String)>,
        done: Done,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        let mut hearing = Vec::new();
        let lines: Vec<(SharedString, Entity<Field>)> = lines
            .into_iter()
            .map(|(label, text)| {
                let field = cx.new(|cx| {
                    let mut field = Field::new(label.clone(), cx);
                    field.colors = colors;
                    field.insert(&text, cx);
                    field
                });
                hearing.push(here::subscribe(&field, window, cx, |this, field, event, _, cx| {
                    if let FieldEvent::Copied(_) | FieldEvent::Pasted = event {
                        let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                    }
                }));
                (label.into(), field)
            })
            .collect();
        Self { workspace, theme, title, button, lines, at: 0, done, _hearing: hearing }
    }

    fn go(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let count = self.lines.len().cast_signed();
        self.at = (self.at.cast_signed() + by).rem_euclid(count).cast_unsigned();
        window.focus(&self.lines[self.at].1.focus_handle(cx), cx);
        cx.notify();
    }

    /// Done, once the form is gone.
    pub(crate) fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let values: Vec<String> =
            self.lines.iter().map(|(_, field)| field.read(cx).text().to_owned()).collect();
        let done = self.done.clone();
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| done(values, window, cx));
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.lines[self.at].1.read(cx).is_composing() {
            return;
        }
        let held = event.keystroke.modifiers;
        match event.keystroke.key.as_str() {
            "tab" if held.shift => self.go(-1, window, cx),
            "tab" => self.go(1, window, cx),
            "enter" if self.at + 1 < self.lines.len() => self.go(1, window, cx),
            "enter" => self.finish(window, cx),
            "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        window.prevent_default();
        cx.stop_propagation();
    }

    fn describe(&self, window: &Window, cx: &App) -> Node {
        let mut node = Node::new("form").id("snippets.form").text(&self.title);
        for (at, (label, field)) in self.lines.iter().enumerate() {
            let field = field.read(cx);
            let mut line = Node::new("field").id(&format!("snippets.form.{at}")).text(field.text());
            if field.focus_handle(cx).contains_focused(window, cx) {
                line = line.state("focused");
            }
            node = node.child(line.child(Node::new("label").text(label)));
        }
        node
    }

    #[cfg(test)]
    pub(crate) fn texts(&self, cx: &App) -> Vec<String> {
        self.lines.iter().map(|(_, field)| field.read(cx).text().to_owned()).collect()
    }
}

impl Render for Form {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let lines = self.lines.iter().map(|(label, field)| {
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(12.0))
                        .pt(px(6.0))
                        .text_size(px(11.0))
                        .text_color(theme.text3)
                        .child(label.clone()),
                )
                .child(over_field(field, &theme))
        });
        let [enter, tab, escape] =
            if cfg!(target_os = "macos") { ["↩", "⇥", "esc"] } else { ["Enter", "Tab", "Esc"] };
        let keys =
            vec![(enter, self.button.clone()), (tab, "Next".into()), (escape, "Cancel".into())];
        let high = px(70.0 + 64.0 * self.lines.len() as f32);
        let card = over_card("Snippet", (WIDE, high), window, &theme)
            .text_size(px(12.5))
            .child(
                div()
                    .px(px(12.0))
                    .pt(px(10.0))
                    .text_size(px(13.0))
                    .text_color(theme.text)
                    .child(self.title.clone()),
            )
            .children(lines)
            .child(div().flex_1())
            .child(over_keys(keys, &theme));
        let ground = over_ground(card).capture_key_down(cx.listener(Self::key)).on_any_mouse_down(
            cx.listener(|_, _: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                cx.emit(DismissEvent);
            }),
        );
        deferred(ground).with_priority(1)
    }
}
