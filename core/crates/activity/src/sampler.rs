//! When the computer is read, and for whom. One for the app: a single reading
//! serves everybody who looks, at the pace of whoever looks most often.
//!
//! - **Nobody looks, nothing is read.** A [`Want`] is somebody who looks; when
//!   the last is dropped, the thread ends. No timer is left behind.
//! - **Whoever asks for more is answered soon** ([`Sampler::EARLIEST`]), and
//!   once for a burst. Processes that a list scrolled to wait for the next
//!   reading.
//! - **A question** ([`Sampler::census`], [`Sampler::look_up`]) is answered by
//!   the last reading where that is young enough, else by one made on the
//!   thread that asks. Two that ask at once share it.
//! - **One reading at a time.** It holds up nobody but those who wait for it:
//!   [`Sampler::want`], [`Sampler::set_context`] and [`Sampler::latest`] are
//!   for the app's main thread.
//! - **On a computer that is busy** the readings are further apart
//!   ([`Sampler::BUSY`]).

use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use crate::command::Masker;
use crate::context::Context;
use crate::made::{Bullets, Computer};
use crate::reader::{Limits, Reader};
use crate::snapshot::{Demand, Snapshot};
use crate::system::{self, System};

/// Clones are the same sampler.
#[derive(Clone)]
pub struct Sampler(Arc<Shared>);

struct Shared {
    system: Arc<dyn System>,
    /// Whoever reads holds it. Taken before `state`, never after.
    reader: Mutex<Reader>,
    /// Held for a moment only.
    state: Mutex<State>,
    changed: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct State {
    wants: BTreeMap<u64, (Demand, Duration)>,
    /// How many there have been.
    wanted: u64,
    /// The thread runs.
    is_running: bool,
    schedule: Schedule,
    context: Arc<Context>,
    latest: Option<Arc<Snapshot>>,
    /// The last that had everything.
    census: Option<Arc<Snapshot>>,
}

impl State {
    /// What everybody who looks wants together.
    fn demand(&self) -> Demand {
        let mut all = Demand::default();
        self.wants.values().for_each(|(demand, _)| all.join(demand));
        all
    }

    fn every(&self) -> Option<Duration> {
        self.wants.values().map(|(_, every)| *every).min()
    }

    /// From the end of one reading to the next.
    fn pace(&self) -> Duration {
        let every = self.every().unwrap_or(Sampler::EVERY);
        let is_slowed = self.latest.as_ref().is_some_and(|latest| latest.is_slowed);
        if is_slowed { every.max(Sampler::BUSY) } else { every }
    }
}

/// When the next reading is due.
#[derive(Debug, Default)]
struct Schedule {
    /// `None` before the first, and while one is being made that nobody
    /// hurried since.
    next: Option<Instant>,
    begun: Option<Instant>,
    /// Quick ones in a row, for what the readings before had no time for.
    quick: u32,
}

impl Schedule {
    /// A computer that starts hundreds of programs a second is never caught up
    /// with.
    const QUICK: u32 = 8;

    /// The next is due as soon as may be.
    fn hurry(&mut self, now: Instant) {
        let soonest = self.begun.map_or(now, |begun| now.max(begun + Sampler::EARLIEST));
        self.next = Some(self.next.map_or(soonest, |next| next.min(soonest)));
    }

    fn begin(&mut self, now: Instant) {
        self.begun = Some(now);
        self.next = None;
    }

    /// A reading ended. Whoever hurried the next one meanwhile isn't served by
    /// it.
    fn landed(&mut self, now: Instant, pace: Duration, has_more: bool) {
        self.quick = if has_more { self.quick + 1 } else { 0 };
        let is_quick = has_more && self.quick <= Self::QUICK;
        let pace = if is_quick { pace.min(Sampler::EARLIEST) } else { pace };
        self.next.get_or_insert(now + pace);
    }
}

impl Sampler {
    /// How often a page or the window's own numbers are read.
    pub const EVERY: Duration = Duration::from_secs(2);
    /// How often on a computer that is busy.
    pub const BUSY: Duration = Duration::from_secs(5);
    /// The least between the beginnings of two readings, unless somebody asks.
    pub const EARLIEST: Duration = Duration::from_millis(250);
    /// Readings that one question may take: each has room for only so many
    /// programs that weren't there before.
    const ROUNDS: usize = 8;

    /// Reads this computer. `masker` hides what is secret in command lines;
    /// `wake` is called after each reading, on whichever thread made it, and
    /// is to say no more than that [`latest`](Self::latest) is another.
    pub fn new(masker: Arc<dyn Masker>, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::over(system::here(), masker, wake)
    }

    /// Reads a made-up computer.
    pub fn made(computer: &Computer, wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::over(Arc::new(computer.clone()), Arc::new(Bullets), wake)
    }

    fn over(
        system: Arc<dyn System>,
        masker: Arc<dyn Masker>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self(Arc::new(Shared {
            reader: Mutex::new(Reader::new(system.clone(), masker, Limits::default())),
            system,
            state: Mutex::default(),
            changed: Condvar::new(),
            wake: Box::new(wake),
        }))
    }

    /// Reads for somebody who looks, until what this returns is dropped.
    pub fn want(&self, demand: Demand, every: Duration) -> Want {
        let number = self.0.want(None, demand, every);
        Want { shared: self.0.clone(), number }
    }

    /// What the app knows has changed. The next reading goes by it, and one
    /// comes soon where a pane that somebody looks at has got its shell.
    pub fn set_context(&self, context: Context) {
        let context = Arc::new(context);
        let mut state = self.0.state();
        let before = std::mem::replace(&mut state.context, context);
        let is_new = |pane: &&crate::context::Pane| {
            pane.root.is_some()
                && before.pane(&pane.tag).is_none_or(|known| known.root != pane.root)
        };
        let demand = state.demand();
        let has_new = state.context.panes.iter().filter(is_new).any(|pane| demand.reads(pane));
        if has_new {
            state.schedule.hurry(Instant::now());
            self.0.changed.notify_all();
        }
        drop(state);
        drop(before);
    }

    pub fn context(&self) -> Arc<Context> {
        self.0.state().context.clone()
    }

    /// The last reading, whoever it was for.
    pub fn latest(&self) -> Option<Arc<Snapshot>> {
        self.0.state().latest.clone()
    }

    /// Everything that runs, no older than `within`. Waits for the reading:
    /// for a thread that may. `None` where the system doesn't list its
    /// processes.
    pub fn census(&self, within: Duration) -> Option<Arc<Snapshot>> {
        self.look_up(&Demand::everything(), within, |_| true)
    }

    /// The answer to a question about what `demand` reads: the last reading
    /// where it is no older than `within` and `answers`, else one made now.
    /// Waits as [`census`](Self::census) does.
    pub fn look_up(
        &self,
        demand: &Demand,
        within: Duration,
        answers: impl Fn(&Snapshot) -> bool,
    ) -> Option<Arc<Snapshot>> {
        let known = || {
            let state = self.0.state();
            let known = [state.latest.clone(), state.census.clone()];
            drop(state);
            known.into_iter().flatten().find(|snapshot| {
                self.0.age(snapshot) < within
                    && snapshot.demand.covers(demand)
                    && snapshot.unread == 0
                    && answers(snapshot)
            })
        };
        if let Some(snapshot) = known() {
            return Some(snapshot);
        }
        let mut reader = self.0.reader();
        // One that was being made meanwhile may do.
        if let Some(snapshot) = known() {
            return Some(snapshot);
        }
        let mut snapshot = self.0.read(&mut reader, Some(demand))?;
        for _ in 1..Self::ROUNDS {
            if snapshot.unread == 0 {
                break;
            }
            let Some(next) = self.0.read(&mut reader, Some(demand)) else { break };
            snapshot = next;
        }
        drop(reader);
        (self.0.wake)();
        Some(snapshot)
    }

    /// How long ago a reading was made; the time the computer slept counts.
    pub fn age(&self, snapshot: &Snapshot) -> Duration {
        self.0.age(snapshot)
    }

    /// The readings go on.
    pub fn is_running(&self) -> bool {
        self.0.state().is_running
    }
}

impl fmt::Debug for Sampler {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.0.state();
        f.debug_struct("Sampler")
            .field("wants", &state.wants)
            .field("is_running", &state.is_running)
            .finish_non_exhaustive()
    }
}

/// Somebody who looks. Dropped, they don't.
#[must_use = "nothing is read once it is dropped"]
pub struct Want {
    shared: Arc<Shared>,
    number: u64,
}

impl Want {
    /// They look at something else now.
    pub fn change(&self, demand: Demand, every: Duration) {
        self.shared.want(Some(self.number), demand, every);
    }
}

impl fmt::Debug for Want {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Want").field(&self.shared.state().wants.get(&self.number)).finish()
    }
}

impl Drop for Want {
    fn drop(&mut self) {
        let mut state = self.shared.state();
        state.wants.remove(&self.number);
        if state.wants.is_empty() {
            self.shared.changed.notify_all();
        }
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn reader(&self) -> MutexGuard<'_, Reader> {
        self.reader.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn age(&self, snapshot: &Snapshot) -> Duration {
        let now = self.system.now().continuous;
        Duration::from_nanos(now.saturating_sub(snapshot.now.continuous))
    }

    fn want(self: &Arc<Self>, who: Option<u64>, demand: Demand, every: Duration) -> u64 {
        let mut state = self.state();
        let fastest = state.every();
        let number = who.unwrap_or_else(|| {
            state.wanted += 1;
            state.wanted
        });
        state.wants.insert(number, (demand, every));
        let mut asked = state.demand();
        asked.focus.clear();
        let has_it = state.latest.as_ref().is_some_and(|latest| latest.demand.covers(&asked));
        let is_faster = fastest.is_none_or(|fastest| every < fastest);
        if !has_it || is_faster || !state.is_running {
            state.schedule.hurry(Instant::now());
            self.changed.notify_all();
        }
        if !state.is_running {
            let shared = self.clone();
            let thread = thread::Builder::new().name("activity".to_owned());
            // Where the system gives no thread, the next who looks tries again.
            state.is_running = thread.spawn(move || shared.run()).is_ok();
        }
        number
    }

    /// The thread, until nobody looks.
    fn run(self: Arc<Self>) {
        let _running = Running(&self);
        let mut state = self.state();
        while !state.wants.is_empty() {
            let now = Instant::now();
            let wait = state.schedule.next.map_or(Duration::ZERO, |next| next - now);
            if wait.is_zero() {
                drop(state);
                self.turn();
                state = self.state();
            } else {
                let waited = self.changed.wait_timeout(state, wait);
                state = waited.unwrap_or_else(PoisonError::into_inner).0;
            }
        }
        // Said together with the look at the wants, so that whoever comes now
        // starts another.
        state.is_running = false;
        state.schedule.next = None;
        // The last reading is enough to begin with.
        let census = state.census.take();
        drop(state);
        drop(census);
    }

    /// One reading, unless somebody's question brought it meanwhile.
    fn turn(&self) {
        let mut reader = self.reader();
        let is_due = {
            let state = self.state();
            state.schedule.next.is_none_or(|next| next <= Instant::now()) && !state.wants.is_empty()
        };
        if !is_due {
            return;
        }
        let is_read = self.read(&mut reader, None).is_some();
        drop(reader);
        if is_read {
            (self.wake)();
        }
    }

    /// `question`: what somebody waits for, beside what is wanted.
    fn read(&self, reader: &mut Reader, question: Option<&Demand>) -> Option<Arc<Snapshot>> {
        let (demand, context) = {
            let mut state = self.state();
            let mut demand = state.demand();
            demand.join(question.unwrap_or(&Demand::default()));
            state.schedule.begin(Instant::now());
            (demand, state.context.clone())
        };
        let snapshot = reader.read(&demand, &context, question.is_some()).map(Arc::new);
        let mut state = self.state();
        let Some(snapshot) = snapshot else {
            // It is tried again at the usual pace.
            let pace = state.pace();
            state.schedule.landed(Instant::now(), pace, false);
            return None;
        };
        let latest = state.latest.replace(snapshot.clone());
        let mut census = None;
        if snapshot.demand.everything {
            census = state.census.replace(snapshot.clone());
        } else if state.census.as_ref().is_some_and(|census| self.age(census) > 2 * Sampler::EVERY)
        {
            // Nobody would be answered by it, and it holds a second history.
            census = state.census.take();
        }
        let pace = state.pace();
        let has_more = snapshot.unread > 0 && !snapshot.is_slowed;
        state.schedule.landed(Instant::now(), pace, has_more);
        drop(state);
        // Thousands of small things: not while others wait for the lock.
        drop((latest, census));
        Some(snapshot)
    }
}

/// Were a reading to panic, whoever looks next would start another thread.
struct Running<'a>(&'a Shared);

impl Drop for Running<'_> {
    fn drop(&mut self) {
        if thread::panicking() {
            self.0.state().is_running = false;
        }
    }
}

#[cfg(test)]
mod tests;
