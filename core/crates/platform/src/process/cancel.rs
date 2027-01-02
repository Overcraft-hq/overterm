use std::fmt;
use std::sync::{Arc, Mutex, PoisonError, Weak};

/// What a run is woken by when it is cancelled.
pub(crate) trait Wake: Send + Sync {
    fn wake(&self);
}

#[derive(Default)]
struct State {
    cancelled: bool,
    waiting: Vec<Weak<dyn Wake>>,
}

/// A person's "stop": given to a run as it starts, pressed from anywhere.
/// Clones are the same one. It is pressed once and stays so.
#[derive(Clone, Default)]
pub struct Cancel(Arc<Mutex<State>>);

impl Cancel {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn cancel(&self) {
        let waiting = {
            let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            state.cancelled = true;
            std::mem::take(&mut state.waiting)
        };
        for wake in waiting.iter().filter_map(Weak::upgrade) {
            wake.wake();
        }
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.lock().unwrap_or_else(PoisonError::into_inner).cancelled
    }

    /// Wakes `wake` at the cancel; at once if it has already come.
    pub(crate) fn tell(&self, wake: &Arc<dyn Wake>) {
        let cancelled = {
            let mut state = self.0.lock().unwrap_or_else(PoisonError::into_inner);
            state.waiting.retain(|waiting| waiting.strong_count() > 0);
            state.waiting.push(Arc::downgrade(wake));
            state.cancelled
        };
        if cancelled {
            wake.wake();
        }
    }
}

impl fmt::Debug for Cancel {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Cancel({})", self.is_cancelled())
    }
}
