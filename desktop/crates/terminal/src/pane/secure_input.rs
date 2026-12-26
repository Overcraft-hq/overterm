//! Secure keyboard entry: on while the pane has the keyboard and its program
//! asks for a password, off the moment either ends.

use super::TerminalPane;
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

    /// Whether there was something to let go of.
    pub fn let_go(&mut self) -> bool {
        self.looking = None;
        self.held.take().is_some()
    }
}

impl TerminalPane {
    /// Whether what is typed is kept from other programs now.
    pub fn is_guarded(&self) -> bool {
        self.guard.held.is_some()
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
        let wanted = self.settings.auto_secure_input && self.focused && !self.ended;
        let Some(asks) = self.asks().filter(|_| wanted) else {
            if self.guard.let_go() {
                cx.notify();
            }
            return;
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
                let there = pane.update(cx, |pane, cx| {
                    if asking != pane.is_guarded() {
                        let input = pane.guard.input.as_ref().filter(|_| asking);
                        pane.guard.held = input.map(SecureInput::hold);
                        cx.notify();
                    }
                });
                if there.is_err() {
                    return;
                }
                cx.background_executor().timer(LOOK).await;
            }
        }));
    }

    fn asks(&self) -> Option<super::Asks> {
        #[cfg(test)]
        if let Some(asks) = &self.asks {
            return Some(asks.clone());
        }
        Some(self.session.as_ref()?.asks_for_password())
    }
}
