//! A question put to a server, and what comes of it.

use std::fmt;
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::task::{Context, Poll, Waker};

use crate::edits::BadWorkspaceEdit;
use crate::lock;

/// Why there is no answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// There is no server for this text here, or it was given up on
    /// ([`Status`](crate::Status) says which).
    NoServer,
    /// This server doesn't do that.
    Unable,
    /// It ended before it answered.
    Ended(String),
    TimedOut,
    /// It said no.
    Refused {
        code: i64,
        message: String,
    },
    /// Its answer can't be used as it is.
    Unreadable,
    /// A change of files that isn't made.
    Edit(BadWorkspaceEdit),
}

impl Fault {
    /// Nothing to tell anybody: the text changed, or the server had better
    /// things to do. It may be asked again.
    pub fn is_passing(&self) -> bool {
        // ServerCancelled, ContentModified and RequestCancelled.
        matches!(self, Self::Refused { code: -32802..=-32800, .. })
    }
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoServer => f.write_str("no language server"),
            Self::Unable => f.write_str("this language server can't do that"),
            Self::Ended(why) => write!(f, "the language server ended: {why}"),
            Self::TimedOut => f.write_str("the language server didn't answer in time"),
            Self::Refused { message, code } if message.is_empty() => {
                write!(f, "the language server said no ({code})")
            }
            Self::Refused { message, .. } => f.write_str(message),
            Self::Unreadable => f.write_str("the language server's answer can't be read"),
            Self::Edit(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Fault {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Edit(why) => Some(why),
            _ => None,
        }
    }
}

struct Slot<T> {
    state: Mutex<SlotState<T>>,
    filled: Condvar,
}

struct SlotState<T> {
    outcome: Option<Result<T, Fault>>,
    is_done: bool,
    waker: Option<Waker>,
}

/// An answer on its way: a future any executor can wait for. Dropped before it
/// came, the server is told that nobody waits for it.
#[must_use = "dropping it takes the question back"]
pub struct Answer<T> {
    slot: Arc<Slot<T>>,
    take_back: Option<Box<dyn FnOnce() + Send>>,
}

/// The other end of an [`Answer`]. Dropped unkept, the answer is that the
/// server ended.
pub(crate) struct Promise<T>(Arc<Slot<T>>);

pub(crate) fn promise<T>() -> (Promise<T>, Answer<T>) {
    let state = SlotState { outcome: None, is_done: false, waker: None };
    let slot = Arc::new(Slot { state: Mutex::new(state), filled: Condvar::new() });
    (Promise(slot.clone()), Answer { slot, take_back: None })
}

impl<T> Promise<T> {
    pub(crate) fn keep(self, outcome: Result<T, Fault>) {
        self.fill(outcome);
    }

    fn fill(&self, outcome: Result<T, Fault>) {
        let waker = {
            let mut state = lock(&self.0.state);
            if state.is_done {
                return;
            }
            state.outcome = Some(outcome);
            state.is_done = true;
            state.waker.take()
        };
        self.0.filled.notify_all();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl<T> Drop for Promise<T> {
    fn drop(&mut self) {
        self.fill(Err(Fault::Ended("it was let go".to_owned())));
    }
}

impl<T> Answer<T> {
    pub(crate) fn or_take_back(mut self, take_back: impl FnOnce() + Send + 'static) -> Self {
        self.take_back = Some(Box::new(take_back));
        self
    }

    /// Waits for it on this thread: for one that has nothing else to do.
    pub fn wait(self) -> Result<T, Fault> {
        let mut state = lock(&self.slot.state);
        loop {
            if let Some(outcome) = state.outcome.take() {
                return outcome;
            }
            state = self.slot.filled.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl<T> Future for Answer<T> {
    type Output = Result<T, Fault>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = lock(&self.slot.state);
        if let Some(outcome) = state.outcome.take() {
            return Poll::Ready(outcome);
        }
        state.waker = Some(context.waker().clone());
        Poll::Pending
    }
}

impl<T> Drop for Answer<T> {
    fn drop(&mut self) {
        let is_done = lock(&self.slot.state).is_done;
        if let Some(take_back) = self.take_back.take().filter(|_| !is_done) {
            take_back();
        }
    }
}

impl<T> fmt::Debug for Answer<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Answer").field("is_done", &lock(&self.slot.state).is_done).finish()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Wake;

    use super::*;

    #[derive(Default)]
    struct Count(AtomicUsize);

    impl Wake for Count {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[test]
    fn a_future_wakes_when_it_is_answered() {
        let (promise, mut answer) = promise();
        let count = Arc::new(Count::default());
        let waker = Waker::from(count.clone());
        let mut context = Context::from_waker(&waker);
        assert!(Pin::new(&mut answer).poll(&mut context).is_pending());
        promise.keep(Ok(7));
        assert_eq!(count.0.load(Ordering::Relaxed), 1);
        assert_eq!(Pin::new(&mut answer).poll(&mut context), Poll::Ready(Ok(7)));
    }

    #[test]
    fn only_an_unanswered_question_is_taken_back() {
        let taken = Arc::new(AtomicUsize::new(0));
        let take_back = || {
            let taken = taken.clone();
            move || {
                taken.fetch_add(1, Ordering::Relaxed);
            }
        };
        let (kept, answer) = promise::<()>();
        kept.keep(Ok(()));
        drop(answer.or_take_back(take_back()));
        assert_eq!(taken.load(Ordering::Relaxed), 0);
        let (_open, answer) = promise::<()>();
        drop(answer.or_take_back(take_back()));
        assert_eq!(taken.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn a_promise_dropped_is_an_end() {
        let (promise, answer) = promise::<()>();
        drop(promise);
        assert!(matches!(answer.wait(), Err(Fault::Ended(_))));
    }
}
