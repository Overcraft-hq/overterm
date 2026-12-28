//! Secure keyboard entry: on while the pane has the keyboard and its program
//! asks for a password, off the moment either ends; or for as long as it has
//! the keyboard, where the person wants that.

use super::{PaneEvent, TerminalPane};
use gpui::{Context, Subscription, Task, Window};
use overterm_platform::secure_input::{Hold, SecureInput};
use std::time::Duration;

/// Between two looks at the terminal's settings: nothing tells of a change.
/// Ghostty looks as often.
const LOOK: Duration = Duration::from_millis(200);

/// Dropped with the pane, it lets go.
pub(super) struct Guard {
    /// None in an isolated run, and where the system has nothing of the kind:
    /// then nobody looks either.
    pub input: Option<SecureInput>,
    held: Option<Hold>,
    looking: Option<Task<()>>,
}

impl Guard {
    pub fn new(input: Option<SecureInput>) -> Self {
        Self { input, held: None, looking: None }
    }

    pub fn let_go(&mut self) {
        self.looking = None;
        self.held = None;
    }
}

impl TerminalPane {
    /// Whether what is typed is kept from other programs now.
    pub fn is_guarded(&self) -> bool {
        self.guard.held.is_some()
    }

    /// As on a system that can keep the keyboard, with one that a test looks at.
    #[cfg(any(test, feature = "test-support"))]
    pub fn guard_with(&mut self, input: SecureInput, cx: &mut Context<Self>) {
        self.guard.input = Some(input);
        self.guard_keys(cx);
    }

    /// A window that closes says nothing of losing the keyboard, and its pane
    /// may live on in somebody's hand.
    pub(super) fn let_go_with(window: &Window, cx: &mut Context<Self>) -> Subscription {
        let (pane, window) = (cx.weak_entity(), window.window_handle().window_id());
        cx.on_window_closed(move |cx, closed| {
            if closed == window {
                let _ = pane.update(cx, |pane, _| pane.guard.let_go());
            }
        })
    }

    /// Looks for a password prompt while there is reason to, and lets go of
    /// the keyboard at once when there is none.
    pub(super) fn guard_keys(&mut self, cx: &mut Context<Self>) {
        if self.guard.input.is_none() {
            return;
        }
        let has_keyboard = self.focused && !self.ended;
        if has_keyboard && self.settings.secure_input {
            self.guard.looking = None;
            return self.guards(true, cx);
        }
        let wanted = has_keyboard && self.settings.auto_secure_input;
        let Some(asks) = self.asks().filter(|_| wanted) else {
            self.guard.looking = None;
            return self.guards(false, cx);
        };
        if self.guard.looking.is_some() {
            return;
        }
        // An answer that comes after the keyboard went is never heard: the
        // task is gone.
        self.guard.looking = Some(cx.spawn(async move |pane, cx| {
            loop {
                let asks = asks.clone();
                let asking = cx.background_executor().spawn(async move { asks() }).await;
                let there = pane.update(cx, |pane, cx| pane.guards(asking, cx));
                if there.is_err() {
                    return;
                }
                cx.background_executor().timer(LOOK).await;
            }
        }));
    }

    fn guards(&mut self, wanted: bool, cx: &mut Context<Self>) {
        if wanted != self.is_guarded() {
            let input = self.guard.input.as_ref().filter(|_| wanted);
            self.guard.held = input.map(SecureInput::hold);
            cx.emit(PaneEvent::Guarded);
            cx.notify();
        }
    }

    fn asks(&self) -> Option<super::Asks> {
        #[cfg(test)]
        if let Some(asks) = &self.asks {
            return Some(asks.clone());
        }
        Some(self.session.as_ref()?.asks_for_password())
    }
}
