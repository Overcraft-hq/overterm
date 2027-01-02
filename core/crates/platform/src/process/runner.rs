use std::collections::VecDeque;
use std::fmt;
use std::future::Future;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::pin::Pin;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

use super::{Cancel, Finished, ProcessError, Processes, Run};

type Outcome = Result<Finished, ProcessError>;

/// Runs commands on threads of its own, so many at once and the rest in line,
/// and answers with futures any executor can wait for.
///
/// Its own threads because a run blocks one for as long as the program takes.
/// On an executor's, a burst of git calls takes them all and the app stands
/// still: the Swift app's cooperative pool did that, and GPUI's background
/// pool has as few. Each kind of work has a runner of its own, so a slow
/// `git fetch` never holds back `kubectl`; git's is 16 wide.
#[derive(Clone)]
pub struct Runner(Arc<Inner>);

struct Inner {
    processes: Processes,
    at_once: usize,
    line: Mutex<Line>,
}

#[derive(Default)]
struct Line {
    waiting: VecDeque<Job>,
    threads: usize,
}

struct Job {
    run: Run,
    cancel: Cancel,
    slot: Arc<Slot>,
}

#[derive(Default)]
struct Slot {
    state: Mutex<SlotState>,
    filled: Condvar,
}

#[derive(Default)]
struct SlotState {
    outcome: Option<Outcome>,
    done: bool,
    waker: Option<Waker>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Runner {
    /// At most `at_once` programs at a time (at least one).
    pub fn new(processes: &Processes, at_once: usize) -> Self {
        Self(Arc::new(Inner {
            processes: processes.clone(),
            at_once: at_once.max(1),
            line: Mutex::default(),
        }))
    }

    /// Puts `run` in line. It goes on its own from here: the future is only
    /// how it is waited for, and how it is cancelled, by dropping it.
    pub fn run(&self, run: Run) -> Running {
        let (cancel, slot) = (Cancel::new(), Arc::new(Slot::default()));
        let running = Running { cancel: cancel.clone(), slot: slot.clone() };
        let start = {
            let mut line = lock(&self.0.line);
            line.waiting.push_back(Job { run, cancel, slot });
            let start = line.threads < self.0.at_once;
            line.threads += usize::from(start);
            start
        };
        if start {
            let inner = self.0.clone();
            let spawned = std::thread::Builder::new()
                .name("overterm-run".to_owned())
                .spawn(move || inner.work());
            if let Err(error) = spawned {
                self.0.no_thread(&error);
            }
        }
        running
    }
}

impl fmt::Debug for Runner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Runner(at once: {})", self.0.at_once)
    }
}

impl Inner {
    /// A thread's life: one run after another, until the line is empty.
    fn work(&self) {
        loop {
            let job = {
                let mut line = lock(&self.line);
                let Some(job) = line.waiting.pop_front() else {
                    line.threads -= 1;
                    return;
                };
                job
            };
            // A caller's `on_stdout` that panics ends its own run, not the
            // thread the next ones need.
            let outcome =
                catch_unwind(AssertUnwindSafe(|| self.processes.run(job.run, &job.cancel)))
                    .unwrap_or(Err(ProcessError::Panicked));
            job.slot.fill(outcome);
        }
    }

    /// The system gave no thread. Others take the line when there are any.
    fn no_thread(&self, error: &std::io::Error) {
        let stranded = {
            let mut line = lock(&self.line);
            line.threads -= 1;
            if line.threads == 0 { std::mem::take(&mut line.waiting) } else { VecDeque::new() }
        };
        for job in stranded {
            job.slot.fill(Err(ProcessError::Io {
                doing: "start a thread to run a program",
                source: std::io::Error::new(error.kind(), error.to_string()),
            }));
        }
    }
}

impl Slot {
    fn fill(&self, outcome: Outcome) {
        let waker = {
            let mut state = lock(&self.state);
            state.outcome = Some(outcome);
            state.done = true;
            state.waker.take()
        };
        self.filled.notify_all();
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

/// A run on its way. Dropped before it is done, it is cancelled — unless the
/// run is [`uncancellable`](Run::uncancellable) and has started.
#[must_use = "dropping it cancels the run"]
pub struct Running {
    cancel: Cancel,
    slot: Arc<Slot>,
}

impl Running {
    /// Presses this run's cancel from elsewhere.
    pub fn canceller(&self) -> Cancel {
        self.cancel.clone()
    }

    /// Waits for it on this thread: for a thread that has nothing else to do.
    pub fn wait(self) -> Result<Finished, ProcessError> {
        let mut state = lock(&self.slot.state);
        loop {
            if let Some(outcome) = state.outcome.take() {
                return outcome;
            }
            state = self.slot.filled.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

impl Future for Running {
    type Output = Result<Finished, ProcessError>;

    fn poll(self: Pin<&mut Self>, context: &mut Context<'_>) -> Poll<Self::Output> {
        let mut state = lock(&self.slot.state);
        if let Some(outcome) = state.outcome.take() {
            return Poll::Ready(outcome);
        }
        state.waker = Some(context.waker().clone());
        Poll::Pending
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let done = lock(&self.slot.state).done;
        if !done {
            self.cancel.cancel();
        }
    }
}

impl fmt::Debug for Running {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Running(done: {})", lock(&self.slot.state).done)
    }
}
