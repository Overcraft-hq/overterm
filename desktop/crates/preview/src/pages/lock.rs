//! What stands in the place of a document that has a password.

use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Role, SharedString, Window, div, prelude::*, px,
};
use gpui_base::input::{Enter, Input, InputAccessibility, InputState};
use overterm_pages::Password;

use crate::look::{Look, control, edited, empty, field_style};

/// The password somebody typed: whoever hears it tries it, and keeps it only
/// as long as the document is open.
#[derive(Debug)]
pub(crate) struct Unlock(pub Password);

pub(crate) struct Lock {
    name: SharedString,
    field: Option<Entity<InputState>>,
    /// One was tried already.
    was_wrong: bool,
    /// It is being tried.
    is_trying: bool,
    /// The keyboard goes to the field with the next drawing, if it is here.
    is_wanted: bool,
    look: Look,
    focus: FocusHandle,
}

impl EventEmitter<Unlock> for Lock {}

impl Lock {
    pub fn new(name: SharedString, look: Look, focus: FocusHandle) -> Self {
        Self { name, field: None, was_wrong: false, is_trying: false, is_wanted: true, look, focus }
    }

    /// With the first drawing: a field is a window's.
    fn made(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Entity<InputState> {
        let look = self.look;
        let field = self.field.get_or_insert_with(|| {
            cx.new(|cx| {
                let mut field = InputState::new(window, cx)
                    .placeholder("Password")
                    .context_menu(false)
                    .masked(true);
                field.set_accessibility(
                    InputAccessibility::new(Some(Role::PasswordInput))
                        .with_label(Some("Password".into())),
                );
                field
            })
        });
        if std::mem::take(&mut self.is_wanted) && self.focus.is_focused(window) {
            field.update(cx, |field, cx| field.focus(window, cx));
        }
        field.update(cx, |field, _| field.set_editor_style(field_style(&look)));
        field.clone()
    }

    pub fn typing_places(&self, cx: &gpui::App) -> Vec<gpui::Bounds<gpui::Pixels>> {
        self.field.iter().map(|field| field.read(cx).input_bounds()).collect()
    }

    /// The next window makes its own.
    pub fn leave_window(&mut self) {
        (self.field, self.is_wanted) = (None, true);
    }

    /// What was typed isn't it, or the file is another one by now.
    pub fn is_still_locked(&mut self, was_tried: bool, cx: &mut Context<Self>) {
        (self.was_wrong, self.is_trying, self.is_wanted) = (was_tried, false, true);
        cx.notify();
    }

    pub fn set_look(&mut self, look: Look, cx: &mut Context<Self>) {
        self.look = look;
        cx.notify();
    }

    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(field) = &self.field else { return };
        let password = field.read(cx).text().to_string();
        if !password.is_empty() && !self.is_trying {
            self.is_trying = true;
            // What comes in the field's place has the keyboard then.
            window.focus(&self.focus, cx);
            cx.emit(Unlock(password.into()));
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn field(&self) -> Option<&Entity<InputState>> {
        self.field.as_ref()
    }

    #[cfg(test)]
    pub fn was_wrong(&self) -> bool {
        self.was_wrong
    }
}

impl Render for Lock {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (look, field) = (self.look, self.made(window, cx));
        let words = if self.was_wrong {
            "That isn't its password.".to_owned()
        } else {
            format!("{} needs a password to be opened.", self.name)
        };
        empty(&look, words)
            .track_focus(&self.focus)
            .capture_action(cx.listener(|lock, _: &Enter, window, cx| {
                cx.stop_propagation();
                lock.unlock(window, cx);
            }))
            .child(
                div()
                    .w(px(260.))
                    .px(px(8.))
                    .py(px(5.))
                    .rounded(px(5.))
                    .border_1()
                    .border_color(look.border)
                    .bg(look.raised)
                    .overflow_hidden()
                    .map(|it| edited(it, true))
                    .child(Input::new(&field)),
            )
            .child(
                control("unlock", if self.is_trying { "Opening…" } else { "Open" })
                    .press(&look, cx.listener(|lock, _, window, cx| lock.unlock(window, cx))),
            )
    }
}
