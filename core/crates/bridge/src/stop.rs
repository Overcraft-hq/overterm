//! Giving a call up, and who has to hear of it.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::channel::oneshot;
use overterm_net::Cancel;

type Hook = Box<dyn FnOnce() + Send>;

/// One call's: pressed once, by its agent (`notifications/cancelled`), by its
/// pane's end or by the app's. Clones are the same one.
#[derive(Clone, Default)]
pub(crate) struct Stop(Arc<Inner>);

#[derive(Default)]
struct Inner {
    /// What `overterm-net`'s requests take.
    cancel: Cancel,
    hooks: Mutex<Hooks>,
}

#[derive(Default)]
struct Hooks {
    next: u64,
    waiting: Vec<(u64, Hook)>,
}

impl Stop {
    pub(crate) fn press(&self) {
        self.0.cancel.cancel();
        // After the flag: who comes now is called by `on_press` itself.
        let waiting = std::mem::take(&mut self.hooks().waiting);
        for (_, hook) in waiting {
            hook();
        }
    }

    pub(crate) fn is_pressed(&self) -> bool {
        self.0.cancel.is_cancelled()
    }

    pub(crate) fn cancel(&self) -> &Cancel {
        &self.0.cancel
    }

    /// Calls `hook` at the press, on the thread that presses; at once where it
    /// was pressed already. No more once the answer is dropped.
    pub(crate) fn on_press(&self, hook: impl FnOnce() + Send + 'static) -> OnPress {
        let number = {
            let mut hooks = self.hooks();
            let number = hooks.next;
            hooks.next += 1;
            hooks.waiting.push((number, Box::new(hook)));
            number
        };
        if self.is_pressed() {
            // Either this one takes it or the press did: it is called once.
            let hook = {
                let mut hooks = self.hooks();
                let at = hooks.waiting.iter().position(|(other, _)| *other == number);
                at.map(|at| hooks.waiting.swap_remove(at).1)
            };
            if let Some(hook) = hook {
                hook();
            }
        }
        OnPress { stop: self.clone(), number }
    }

    /// Answers once it is pressed.
    pub(crate) async fn pressed(&self) {
        let (press, pressed) = oneshot::channel();
        let _hook = self.on_press(move || {
            let _ = press.send(());
        });
        let _ = pressed.await;
    }

    fn hooks(&self) -> MutexGuard<'_, Hooks> {
        self.0.hooks.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// What is to be done when a call is given up. Dropped, it isn't any more.
#[must_use = "dropped, nothing is done"]
pub struct OnPress {
    stop: Stop,
    number: u64,
}

impl Drop for OnPress {
    fn drop(&mut self) {
        self.stop.hooks().waiting.retain(|(number, _)| *number != self.number);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};

    use super::*;

    #[test]
    fn a_hook_is_called_once_and_a_dropped_one_never() {
        let (stop, count) = (Stop::default(), Arc::new(AtomicUsize::new(0)));
        let hook = |count: &Arc<AtomicUsize>| {
            let count = count.clone();
            move || {
                count.fetch_add(1, Ordering::SeqCst);
            }
        };
        let _kept = stop.on_press(hook(&count));
        drop(stop.on_press(hook(&count)));
        assert!(!stop.is_pressed() && !stop.cancel().is_cancelled());
        stop.press();
        stop.press();
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(stop.is_pressed() && stop.cancel().is_cancelled());
        let _late = stop.on_press(hook(&count));
        assert_eq!(count.load(Ordering::SeqCst), 2, "at once");
        futures::executor::block_on(stop.pressed());
    }
}
