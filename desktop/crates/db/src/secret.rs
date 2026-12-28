//! A password typed in: shown as dots, never copied out, its text in memory
//! that is wiped when it goes. Only added to at its end and taken from there,
//! as a system's secure field is; an input method's text isn't composed in
//! it.

use std::ops::Range;

use gpui::accesskit::Role;
use gpui::{
    App, Bounds, Context, ElementInputHandler, EntityInputHandler, EventEmitter, FocusHandle,
    Focusable, KeyDownEvent, Pixels, Point, Render, SharedString, UTF16Selection, Window, canvas,
    div, prelude::*,
};
use overterm_window::ChromeTheme;
use zeroize::Zeroizing;

pub enum SecretEvent {
    Changed,
    /// Return.
    Entered,
}

pub struct SecretField {
    text: Zeroizing<String>,
    label: SharedString,
    focus: FocusHandle,
    pub theme: ChromeTheme,
}

impl EventEmitter<SecretEvent> for SecretField {}

impl Focusable for SecretField {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl SecretField {
    pub fn new(label: impl Into<SharedString>, cx: &mut Context<Self>) -> Self {
        Self {
            text: Zeroizing::new(String::new()),
            label: label.into(),
            focus: cx.focus_handle().tab_index(0).tab_stop(true),
            theme: ChromeTheme::default(),
        }
    }

    /// Filled in from what was found: a container's env.
    pub fn fill(&mut self, text: &str) {
        self.text = Zeroizing::new(text.to_owned());
    }

    /// What was typed: for Save and Test alone.
    pub fn secret(&self) -> Zeroizing<String> {
        self.text.clone()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    fn add(&mut self, typed: &str, cx: &mut Context<Self>) {
        let kept: String = typed.chars().filter(|it| !it.is_control()).collect();
        if kept.is_empty() {
            return;
        }
        self.text.push_str(&kept);
        cx.emit(SecretEvent::Changed);
        cx.notify();
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let keys = &event.keystroke;
        let command = keys.modifiers.platform || keys.modifiers.control;
        match keys.key.as_str() {
            "backspace" if keys.modifiers.alt || command => {
                self.text.clear();
                cx.emit(SecretEvent::Changed);
            }
            "backspace" => {
                self.text.pop();
                cx.emit(SecretEvent::Changed);
            }
            "enter" => cx.emit(SecretEvent::Entered),
            "v" if command => {
                let pasted = cx.read_from_clipboard().and_then(|it| it.text());
                if let Some(text) = pasted {
                    let text = Zeroizing::new(text);
                    self.add(text.trim_end_matches(['\r', '\n']), cx);
                }
            }
            // Nothing of it leaves: copying and cutting are refused.
            "c" | "x" if command => {}
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }
}

impl Render for SecretField {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let dots: String = "•".repeat(self.text.chars().count());
        let is_focused = self.focus.is_focused(window);
        let entity = cx.entity();
        let focus = self.focus.clone();
        let input = canvas(
            |_, _, _| {},
            move |bounds, (), window, cx| {
                window.handle_input(&focus, ElementInputHandler::new(bounds, entity.clone()), cx);
            },
        )
        .absolute()
        .size_full();
        let words = if dots.is_empty() {
            div().text_color(theme.text3).child(self.label.clone())
        } else {
            div().child(dots)
        };
        div()
            .id(SharedString::from(format!("secret {}", self.label)))
            .role(Role::PasswordInput)
            .aria_label(self.label.clone())
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .relative()
            .min_h(gpui::px(18.0))
            .flex()
            .items_center()
            .child(input)
            .child(words)
            .when(is_focused, |it| {
                it.child(div().w(gpui::px(1.0)).h(gpui::px(14.0)).bg(theme.text))
            })
            .on_click(cx.listener(|this, _, window, cx| window.focus(&this.focus, cx)))
    }
}

/// Text comes in at the end; nothing of it is read back.
impl EntityInputHandler for SecretField {
    fn text_for_range(
        &mut self,
        _: Range<usize>,
        _: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        None
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let end = self.text.encode_utf16().count();
        Some(UTF16Selection { range: end..end, reversed: false })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        None
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {}

    fn replace_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add(text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _: Option<Range<usize>>,
        text: &str,
        _: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add(text, cx);
    }

    fn bounds_for_range(
        &mut self,
        _: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        Some(bounds)
    }

    fn character_index_for_point(
        &mut self,
        _: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }
}
