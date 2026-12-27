//! One line that is typed, over whatever is in the window: a name, a port. What
//! can't be taken stays there, with why.

use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, FontWeight,
    MouseDownEvent, Pixels, Render, SharedString, Subscription, Task, WeakEntity, Window, deferred,
    div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_window::{ChromeTheme, Workspace, over_card, over_ground, over_keys};

const SIZE: (Pixels, Pixels) = (px(460.0), px(168.0));
const MAC: bool = cfg!(target_os = "macos");

/// Why it can't be, in a sentence.
pub(crate) type Taken = Result<(), String>;

/// Does it with what was typed.
type Takes = Rc<dyn Fn(String, &mut App) -> Task<Taken>>;

/// What is asked for.
pub(crate) struct Asked {
    pub title: &'static str,
    /// What becomes of it.
    pub about: SharedString,
    /// What is in the line while nothing is typed.
    pub hint: &'static str,
    /// What is in it at first.
    pub text: String,
    /// What Return does.
    pub does: &'static str,
}

pub(crate) struct Typed {
    asked: Asked,
    workspace: WeakEntity<Workspace>,
    theme: ChromeTheme,
    field: Entity<Field>,
    takes: Takes,
    /// Why what was typed wasn't taken.
    why: Option<String>,
    taking: Option<Task<()>>,
    _hearing: Subscription,
}

impl EventEmitter<DismissEvent> for Typed {}

impl Focusable for Typed {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Typed {
    /// Lays it over the window.
    pub fn lay(
        asked: Asked,
        theme: ChromeTheme,
        takes: impl Fn(String, &mut App) -> Task<Taken> + 'static,
        it: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let workspace = cx.weak_entity();
        let view = cx.new(|cx| Self::new(asked, workspace, theme, Rc::new(takes), window, cx));
        it.lay_over(&view, window, cx);
    }

    pub(crate) fn new(
        asked: Asked,
        workspace: WeakEntity<Workspace>,
        theme: ChromeTheme,
        takes: Takes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let field = cx.new(|cx| Field::new(asked.hint, cx));
        field.update(cx, |it, cx| {
            let selection = theme.accent.opacity(0.4);
            it.colors = FieldColors { text: theme.text, dim: theme.text3, selection };
            it.set_text(&asked.text, cx);
            it.select_all(cx);
        });
        let hearing =
            here::subscribe(&field, window, cx, |this, field, event, _, cx| match event {
                FieldEvent::Changed => {
                    this.why = None;
                    cx.notify();
                }
                FieldEvent::Entered(_) => this.take(cx),
                FieldEvent::Escaped => cx.emit(DismissEvent),
                FieldEvent::Copied(_) | FieldEvent::Pasted => {
                    let _ = this.workspace.update(cx, |it, cx| it.field_said(field, event, cx));
                }
            });
        Self { asked, workspace, theme, field, takes, why: None, taking: None, _hearing: hearing }
    }

    pub(crate) fn take(&mut self, cx: &mut Context<Self>) {
        // A second Return while the first is at work is none.
        if self.taking.is_some() {
            return;
        }
        let text = self.field.read(cx).text().to_owned();
        let taken = (self.takes)(text, cx);
        self.taking = Some(cx.spawn(async move |this, cx| {
            let taken = taken.await;
            let _ = this.update(cx, |this, cx| {
                this.taking = None;
                match taken {
                    Ok(()) => cx.emit(DismissEvent),
                    Err(why) => this.why = Some(why),
                }
                cx.notify();
            });
        }));
    }

    #[cfg(test)]
    pub fn why(&self) -> Option<&str> {
        self.why.as_deref()
    }

    #[cfg(test)]
    pub fn title(&self) -> &'static str {
        self.asked.title
    }
}

impl Render for Typed {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let [enter, escape] = if MAC { ["↩", "esc"] } else { ["Enter", "Esc"] };
        let title = div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD);
        let (below, shade) = match &self.why {
            Some(why) => (why.clone().into(), theme.orange_text),
            None => (self.asked.about.clone(), theme.text3),
        };
        let field = div()
            .h(px(28.0))
            .flex_none()
            .px(px(8.0))
            .flex()
            .items_center()
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .bg(theme.card)
            .child(div().flex_1().min_w_0().child(self.field.clone()));
        let below = div()
            .id("about")
            .role(Role::Status)
            .aria_label(below.clone())
            .text_size(px(11.0))
            .text_color(shade)
            .child(below);
        let body = div()
            .flex_1()
            .min_h_0()
            .p(px(14.0))
            .flex()
            .flex_col()
            .gap(px(8.0))
            .child(title.child(self.asked.title))
            .child(field)
            .child(below);
        let keys = [(enter, self.asked.does.into()), (escape, "Cancel".into())];
        let card = over_card(self.asked.title, SIZE, window, &theme)
            .text_size(px(12.5))
            .child(body)
            .child(over_keys(keys, &theme));
        let away = cx.listener(|_, _: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            cx.emit(DismissEvent);
        });
        deferred(over_ground(card).on_any_mouse_down(away)).with_priority(1)
    }
}
