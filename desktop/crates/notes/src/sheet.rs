//! A name asked for over the window: a new note's, a folder's, another one. It
//! says why a name can't be, and stays until there is one that can.

use gpui::accesskit::Role;
use gpui::{
    Context, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, Render,
    SharedString, Subscription, Window, div, prelude::*, px,
};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_window::{ChromeTheme, push};

pub enum SheetEvent {
    Named(String),
    Cancelled,
    /// The field's clipboard, which it leaves to whoever has it.
    Said(Entity<Field>, FieldEvent),
}

pub struct Sheet {
    title: SharedString,
    about: SharedString,
    button: SharedString,
    pub field: Entity<Field>,
    pub problem: Option<String>,
    /// The disk is at it.
    pub is_busy: bool,
    theme: ChromeTheme,
    focus: FocusHandle,
    _hears: Subscription,
}

/// What is asked for.
pub struct Wanted {
    pub title: &'static str,
    /// Where it comes, or what has the name now.
    pub about: String,
    pub name: String,
    pub button: &'static str,
}

impl EventEmitter<SheetEvent> for Sheet {}

impl Focusable for Sheet {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.field.focus_handle(cx)
    }
}

impl Sheet {
    pub fn new(
        wanted: Wanted,
        theme: &ChromeTheme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        let field = cx.new(|cx| {
            let mut field = Field::new("Name", cx);
            field.colors = colors;
            field.set_text(&wanted.name, cx);
            field.select_all(cx);
            field
        });
        let hears =
            here::subscribe(
                &field,
                window,
                cx,
                |this: &mut Self, field, event, _, cx| match event {
                    FieldEvent::Entered(_) => this.done(cx),
                    FieldEvent::Escaped => cx.emit(SheetEvent::Cancelled),
                    FieldEvent::Changed => {
                        this.problem = None;
                        cx.notify();
                    }
                    event => cx.emit(SheetEvent::Said(field.clone(), event.clone())),
                },
            );
        Self {
            title: wanted.title.into(),
            about: wanted.about.into(),
            button: wanted.button.into(),
            field,
            problem: None,
            is_busy: false,
            theme: *theme,
            focus: cx.focus_handle(),
            _hears: hears,
        }
    }

    pub fn done(&mut self, cx: &mut Context<Self>) {
        if !self.is_busy {
            let name = self.field.read(cx).text().trim().to_owned();
            cx.emit(SheetEvent::Named(name));
        }
    }

    /// Why it can't be: it is asked on.
    pub fn refuse(&mut self, why: String, cx: &mut Context<Self>) {
        (self.problem, self.is_busy) = (Some(why), false);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
            cx.emit(SheetEvent::Cancelled);
            cx.stop_propagation();
        }
    }
}

impl Render for Sheet {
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
        let yes = push(self.button.clone(), true, &theme)
            .debug_selector(|| "note named".into())
            .on_click(cx.listener(|this, _, _, cx| this.done(cx)));
        let no = push("Cancel", false, &theme)
            .on_click(cx.listener(|_, _, _, cx| cx.emit(SheetEvent::Cancelled)));
        div()
            .id("note name")
            .role(Role::Dialog)
            .aria_label(self.title.clone())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .w(px(420.0))
            .p(px(16.0))
            .flex()
            .flex_col()
            .gap(px(10.0))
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
                    .child(self.title.clone()),
            )
            .child(div().text_color(theme.text2).child(self.about.clone()))
            .child(field)
            .children(self.problem.clone().map(|it| div().text_color(theme.orange_text).child(it)))
            .child(div().flex().justify_end().gap(px(8.0)).child(no).child(yes))
    }
}
