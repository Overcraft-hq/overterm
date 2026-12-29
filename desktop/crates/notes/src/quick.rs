//! The field of Quick Note: one line, where it goes, and whether it is a task.

use gpui::accesskit::{Role, Toggled};
use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, MouseButton,
    Render, Subscription, Window, div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_window::{ChromeTheme, push};

/// Which note it goes to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum To {
    #[default]
    Today,
    Branch,
}

/// What was chosen the last time is offered the next.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub to: To,
    pub is_task: bool,
}

pub enum QuickEvent {
    /// Return: the line is the owner's to write.
    Entered(String, Choice),
    Cancelled,
    /// The field's clipboard, which it leaves to whoever has it.
    Said(Entity<Field>, FieldEvent),
}

pub struct Quick {
    pub field: Entity<Field>,
    pub choice: Choice,
    /// Whether there is a branch to have a note; none until that is known.
    has_checkout: Option<bool>,
    pub problem: Option<String>,
    is_busy: bool,
    theme: ChromeTheme,
    focus: FocusHandle,
    _hears: Subscription,
}

impl EventEmitter<QuickEvent> for Quick {}

impl Focusable for Quick {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Quick {
    pub fn new(
        choice: Choice,
        theme: &ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        let field = cx.new(|cx| {
            let mut field = Field::new("A thought, a link, a to-do — Return to add it", cx);
            field.colors = colors;
            field
        });
        let hears =
            here::subscribe(
                &field,
                window,
                cx,
                |this: &mut Self, field, event, _, cx| match event {
                    FieldEvent::Entered(_) => this.done(cx),
                    FieldEvent::Escaped => cx.emit(QuickEvent::Cancelled),
                    FieldEvent::Changed => {
                        this.problem = None;
                        cx.notify();
                    }
                    event => cx.emit(QuickEvent::Said(field.clone(), event.clone())),
                },
            );
        Self {
            field,
            choice,
            has_checkout: None,
            problem: None,
            is_busy: false,
            theme: *theme,
            focus: cx.focus_handle(),
            _hears: hears,
        }
    }

    /// Without a checkout there is no branch, and today's note it is.
    pub fn know(&mut self, has_checkout: bool, cx: &mut Context<Self>) {
        self.has_checkout = Some(has_checkout);
        if !has_checkout {
            self.choice.to = To::Today;
        }
        cx.notify();
    }

    /// An empty line is none, and closes it.
    pub fn done(&mut self, cx: &mut Context<Self>) {
        if self.is_busy {
            return;
        }
        let text = self.field.read(cx).text().to_owned();
        if text.trim().is_empty() {
            return cx.emit(QuickEvent::Cancelled);
        }
        self.is_busy = true;
        cx.emit(QuickEvent::Entered(text, self.choice));
    }

    /// It wasn't written: the line stays, with why.
    pub fn refuse(&mut self, why: String, cx: &mut Context<Self>) {
        (self.problem, self.is_busy) = (Some(why), false);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.emit(QuickEvent::Cancelled);
            cx.stop_propagation();
        }
    }

    fn target(&self, to: To, words: &'static str, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (theme, is_it) = (self.theme, self.choice.to == to);
        let can = to == To::Today || self.has_checkout != Some(false);
        div()
            .id(words)
            .debug_selector(move || format!("quick {words}"))
            .role(Role::RadioButton)
            .aria_label(words)
            .aria_selected(is_it)
            .px(px(8.0))
            .py(px(2.0))
            .rounded(px(5.0))
            .when(is_it, |it| it.bg(theme.row_selected).font_weight(FontWeight::MEDIUM))
            .when(!can, |it| it.text_color(theme.text3))
            // The keyboard stays in the field.
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .when(can, |it| {
                it.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                    this.choice.to = to;
                    cx.notify();
                }))
            })
            .child(words)
    }

    fn task(&self, cx: &Context<Self>) -> impl IntoElement + use<> {
        let (theme, is_task) = (self.theme, self.choice.is_task);
        let mark = div()
            .size(px(13.0))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(3.5))
            .border_1()
            .border_color(if is_task { theme.accent } else { theme.text3 })
            .text_size(px(10.0))
            .when(is_task, |it| it.bg(theme.accent).text_color(gpui::white()).child("✓"));
        div()
            .id("quick task")
            .debug_selector(|| "quick task".into())
            .role(Role::CheckBox)
            .aria_label("Task")
            .aria_toggled(if is_task { Toggled::True } else { Toggled::False })
            .flex()
            .items_center()
            .gap(px(6.0))
            .cursor_pointer()
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(|this, _, _, cx| {
                this.choice.is_task = !this.choice.is_task;
                cx.notify();
            }))
            .child(mark)
            .child("Task")
    }
}

impl Render for Quick {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let field = div()
            .px(px(8.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.menu_edge)
            .bg(theme.term)
            .child(self.field.clone());
        let yes = push("Add", true, &theme).on_click(cx.listener(|this, _, _, cx| this.done(cx)));
        let no = push("Cancel", false, &theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(QuickEvent::Cancelled)));
        let targets = div()
            .flex()
            .gap(px(2.0))
            .child(self.target(To::Today, "Today", cx))
            .child(self.target(To::Branch, "Branch Note", cx));
        let foot = div()
            .flex()
            .items_center()
            .gap(px(12.0))
            .child(targets)
            .child(self.task(cx))
            .child(div().flex_1())
            .child(div().flex().gap(px(8.0)).child(no).child(yes));
        div()
            .id("quick note")
            .debug_selector(|| "quick note".into())
            .role(Role::Dialog)
            .aria_label("Quick Note")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .w(px(460.0))
            .p(px(14.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
            .rounded(px(12.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_size(px(12.5))
            .text_color(theme.text)
            .child(field)
            .children(self.problem.clone().map(|it| div().text_color(theme.orange_text).child(it)))
            .child(foot)
    }
}
