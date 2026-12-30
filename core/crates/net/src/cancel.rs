//! A request given up.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use tokio::sync::Notify;

/// Shared by whoever may give a request up and the request.
#[derive(Clone, Debug, Default)]
pub struct Cancel(Arc<Inner>);

#[derive(Debug, Default)]
struct Inner {
    cancelled: AtomicBool,
    notify: Notify,
    /// What cancels it too.
    parent: Option<Cancel>,
}

impl Cancel {
    pub fn new() -> Cancel {
        Cancel::default()
    }

    /// One of its own for a request among several: cancelled when this one
    /// is, its own cancel — a stream that ends drops its connection by it —
    /// reaching no other.
    pub fn child(&self) -> Cancel {
        Cancel(Arc::new(Inner { parent: Some(self.clone()), ..Inner::default() }))
    }

    /// Gives it up: never sent if it wasn't yet, its connection closed if it was.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::SeqCst);
        self.0.notify.notify_waiters();
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::SeqCst)
            || self.0.parent.as_ref().is_some_and(Cancel::is_cancelled)
    }

    /// Answers once it is cancelled, or its parent is.
    pub(crate) async fn cancelled(&self) {
        loop {
            let notified = self.0.notify.notified();
            if self.is_cancelled() {
                return;
            }
            match &self.0.parent {
                None => notified.await,
                Some(parent) => {
                    let parent = Box::pin(parent.cancelled());
                    tokio::select! {
                        () = notified => {}
                        () = parent => {}
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Cancel;

    #[test]
    fn a_child_is_cancelled_by_its_parent_and_never_the_other_way() {
        let parent = Cancel::new();
        let (one, two) = (parent.child(), parent.child());
        one.cancel();
        assert!(one.is_cancelled());
        assert!(!two.is_cancelled() && !parent.is_cancelled());
        parent.cancel();
        assert!(two.is_cancelled());
        futures::executor::block_on(two.cancelled());
    }
}
