//! A pane from one window to another. Its program runs on and hears of
//! nothing but the keyboard, should that change hands.

use super::TerminalPane;
use ghostty_vt::MouseAction;
use gpui::{Context, Window};

impl TerminalPane {
    /// Whether a question of its stands over its window, to be answered there.
    pub fn is_asking(&self) -> bool {
        self.asking
    }

    /// It is about to be another window's: what this one holds of it goes.
    pub fn leave_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(button) = self.reported.take() {
            // It would be down for ever: it is let go of over the other.
            let at = window.mouse_position();
            self.report(MouseAction::Release, Some(button), at, window.modifiers());
        }
        (self.dragging, self.link, self.pointing) = (None, None, None);
        self.picked = false;
        self.composed("", window, cx);
        for picture in self.pictures.values().flatten() {
            let _ = window.drop_image(picture.clone());
        }
        self._subscriptions.clear();
    }

    /// It is this window's from now on.
    pub fn enter_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.window = window.window_handle();
        self._subscriptions = Self::ties(&self.focus, window, cx);
        self.search_arrives(window, cx);
        self.visible = window.is_visible();
        self.held = (window.modifiers(), window.capslock().on);
        // The frame it waited for was the other window's to draw.
        self.awaiting = false;
        self.focus_changed(window, cx);
        self.hush();
        self.keep_time(cx);
        self.woken(window, cx);
        cx.notify();
    }
}
