//! What the running containers use, for the page's CPU and memory columns
//! (Swift's `DockerUsageMonitor`): read only while a page's Containers
//! section shows ([`UsageMonitor::want`]), stopped when the last one goes.
//! Each running or paused container is read once a round (one-shot stats),
//! [`LIMIT`] at a time, its CPU set against its read before
//! ([`UsageReadings`]). One for the app: two windows showing it read once.
//!
//! `docker stats --no-stream` would do the same calls without one-shot — all
//! at once, each waiting for two of the engine's samples — in a process every
//! round, and print for people what is read back here as numbers.
//!
//! No async runtime, as the model: the poll is a thread of its own, and each
//! read another, blocking on the engine; one that outlives its deadline is
//! cancelled, its connection closed.

use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use overterm_net::Cancel;

use crate::engine::Engine;
use crate::model::DockerModel;
use crate::stats::{Usage, UsageReadings};

/// Reads at once.
pub const LIMIT: usize = 4;
/// Failed rounds a container's last value outlives: one hiccup, not a number
/// read minutes ago.
pub const KEPT_THROUGH: usize = 1;

/// How often, and how patiently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// Between rounds, counted after one ends: a slow engine (a remote one's
    /// ssh) stretches the cadence rather than piling reads up.
    pub interval: Duration,
    /// After a round that read a container for the first time: its columns
    /// fill a second after it shows, not a round later.
    pub first: Duration,
    /// How long a read may take: one that hangs (a container whose shim
    /// stopped answering) fails, and the round still ends — else nothing is
    /// read again, and every cell keeps its last number as if current.
    pub timeout: Duration,
}

impl Default for Timing {
    /// Swift's: every 3 seconds, a second after a first read, 5 for a read.
    fn default() -> Timing {
        Timing {
            interval: Duration::from_secs(3),
            first: Duration::from_secs(1),
            timeout: Duration::from_secs(5),
        }
    }
}

#[derive(Default)]
struct State {
    wanted: usize,
    /// One more at each poll begun and each stopped: what a round of an
    /// earlier poll checks before its answers are taken.
    generation: u64,
    polling: bool,
    readings: UsageReadings,
    /// Failed reads in a row, by container id.
    misses: HashMap<String, usize>,
    /// By container id, from its second read.
    by_container: HashMap<String, Usage>,
    /// The engine the readings are of: another one's counters mean nothing
    /// here.
    engine: Option<Engine>,
    listeners: Vec<Sender<()>>,
}

impl State {
    fn reset(&mut self) {
        self.readings = UsageReadings::new();
        self.misses.clear();
        self.engine = None;
        if !self.by_container.is_empty() {
            self.by_container.clear();
            self.say();
        }
    }

    fn say(&mut self) {
        self.listeners.retain(|it| it.send(()).is_ok());
    }
}

struct Inner {
    model: DockerModel,
    timing: Timing,
    state: Mutex<State>,
    /// Woken when the poll is to stop.
    wake: Condvar,
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The app's. Cheap to clone; every clone is the same.
#[derive(Clone)]
pub struct UsageMonitor {
    inner: Arc<Inner>,
}

impl UsageMonitor {
    pub fn new(model: DockerModel) -> UsageMonitor {
        UsageMonitor::with(model, Timing::default())
    }

    pub fn with(model: DockerModel, timing: Timing) -> UsageMonitor {
        let inner = Inner { model, timing, state: Mutex::default(), wake: Condvar::new() };
        UsageMonitor { inner: Arc::new(inner) }
    }

    /// Said at each change of [`UsageMonitor::by_container`].
    pub fn subscribe(&self) -> Receiver<()> {
        let (sender, receiver) = channel();
        self.inner.lock().listeners.push(sender);
        receiver
    }

    /// By container id: what each running one used, from its second read.
    /// Nothing once the engine read has gone, at once: a stopped engine's use
    /// isn't shown as if it were there.
    pub fn by_container(&self) -> HashMap<String, Usage> {
        let engine = self.inner.model.engine();
        let state = self.inner.lock();
        let is_read = |it: &Engine| state.engine.as_ref().is_some_and(|read| read.same(it));
        if engine.as_ref().is_some_and(is_read) {
            state.by_container.clone()
        } else {
            HashMap::new()
        }
    }

    pub fn usage(&self, id: &str) -> Option<Usage> {
        self.by_container().remove(id)
    }

    pub fn is_polling(&self) -> bool {
        self.inner.lock().polling
    }

    /// A page's Containers section shows.
    pub fn want(&self) {
        let mut state = self.inner.lock();
        state.wanted += 1;
        if state.polling {
            return;
        }
        state.polling = true;
        state.generation += 1;
        let generation = state.generation;
        drop(state);
        let monitor = self.clone();
        thread::spawn(move || monitor.poll(generation));
    }

    /// It went: at the last one, the reads stop — those on their way
    /// cancelled — and the values go.
    pub fn unwant(&self) {
        let mut state = self.inner.lock();
        state.wanted = state.wanted.saturating_sub(1);
        if state.wanted > 0 {
            return;
        }
        state.polling = false;
        state.generation += 1;
        state.reset();
        drop(state);
        self.inner.wake.notify_all();
    }

    /// Nothing known: the engine went, or another took its place.
    pub fn reset(&self) {
        self.inner.lock().reset();
    }

    fn poll(&self, generation: u64) {
        let is_current = |state: &State| state.generation == generation;
        loop {
            let waiting = self.round_of(Some(generation));
            let pause = if waiting { self.inner.timing.first } else { self.inner.timing.interval };
            let state = self.inner.lock();
            let (state, _) = self
                .inner
                .wake
                .wait_timeout_while(state, pause, |state| is_current(state))
                .unwrap_or_else(PoisonError::into_inner);
            if !is_current(&state) {
                return;
            }
        }
    }

    /// Every running or paused container read once; whether one read for the
    /// first time waits for its second. The poll calls it, and the tests, a
    /// round at a time.
    pub fn round(&self) -> bool {
        self.round_of(None)
    }

    fn round_of(&self, generation: Option<u64>) -> bool {
        let model = &self.inner.model;
        let Some(engine) = model.engine() else {
            self.reset();
            return false;
        };
        let asked = {
            let mut state = self.inner.lock();
            if generation.is_some_and(|it| it != state.generation) {
                return false;
            }
            if !state.engine.as_ref().is_some_and(|it| it.same(&engine)) {
                state.reset();
                state.engine = Some(engine.clone());
            }
            state.generation
        };
        let ids: Vec<String> = model
            .containers()
            .into_iter()
            .filter(|it| it.container_state().has_stats())
            .map(|it| it.id)
            .collect();
        let goes_on = {
            let inner = self.inner.clone();
            move || inner.lock().generation == asked
        };
        let reader = {
            let (model, engine) = (model.clone(), engine.clone());
            move |id: &str, cancel: &Cancel| {
                // A switched-away engine isn't asked again: its ssh is closing.
                if !model.engine().is_some_and(|it| it.same(&engine)) {
                    return None;
                }
                block_on(engine.one_shot_stats_until(id, cancel)).ok()
            }
        };
        let samples = read(&ids, LIMIT, self.inner.timing.timeout, goes_on, reader);
        let mut state = self.inner.lock();
        let still = model.engine().is_some_and(|it| it.same(&engine));
        if state.generation != asked || !still {
            return false;
        }
        let running: HashSet<String> = ids.iter().cloned().collect();
        state.readings.keep(&running);
        state.misses.retain(|id, _| running.contains(id));
        let mut next = HashMap::new();
        let mut waiting = false;
        for id in &ids {
            let Some(sample) = samples.get(id) else {
                // Failed, or too slow: what it showed stays a round, then a
                // dash. Not read again sooner for it: a read that fails once
                // a second is no better than once a round.
                let missed = state.misses.get(id).copied().unwrap_or(0) + 1;
                state.misses.insert(id.clone(), missed);
                if missed <= KEPT_THROUGH
                    && let Some(kept) = state.by_container.get(id)
                {
                    next.insert(id.clone(), kept.clone());
                }
                continue;
            };
            state.misses.remove(id);
            if let Some(usage) = state.readings.add(sample, id) {
                next.insert(id.clone(), usage);
            } else if state.readings.has(id) {
                // Its first read, or its first since a restart: the next one
                // says. An empty one (it stopped) is forgotten, and so is what
                // it showed.
                match state.by_container.get(id) {
                    Some(kept) => {
                        next.insert(id.clone(), kept.clone());
                    }
                    None => waiting = true,
                }
            }
        }
        if next != state.by_container {
            state.by_container = next;
            state.say();
        }
        waiting
    }
}

/// `read` for each of `ids`, at most `limit` at a time, none for longer than
/// `timeout` — one past it cancelled and its answer, if it comes, left out —
/// and none begun once `goes_on` says no; what came back.
pub fn read<V: Send + 'static>(
    ids: &[String],
    limit: usize,
    timeout: Duration,
    goes_on: impl Fn() -> bool,
    read: impl Fn(&str, &Cancel) -> Option<V> + Send + Sync + 'static,
) -> HashMap<String, V> {
    let read = Arc::new(read);
    let (sender, answers) = channel::<(String, Option<V>)>();
    let mut pending = ids.iter();
    // Each read on its way: its id, its deadline and its cancel.
    let mut flying: Vec<(String, Instant, Cancel)> = Vec::new();
    let mut found = HashMap::new();
    let mut begin = |flying: &mut Vec<(String, Instant, Cancel)>| {
        let Some(id) = pending.next() else { return };
        let (cancel, read, sender, id) = (Cancel::new(), read.clone(), sender.clone(), id.clone());
        flying.push((id.clone(), Instant::now() + timeout, cancel.clone()));
        thread::spawn(move || {
            let value = read(&id, &cancel);
            let _ = sender.send((id, value));
        });
    };
    for _ in 0..limit.max(1) {
        begin(&mut flying);
    }
    while !flying.is_empty() {
        let soonest = flying.iter().map(|it| it.1).min().unwrap_or_else(Instant::now);
        let wait = soonest.saturating_duration_since(Instant::now());
        match answers.recv_timeout(wait) {
            Ok((id, value)) => {
                // One cancelled at its deadline that answers after is left out.
                let Some(at) = flying.iter().position(|it| it.0 == id) else { continue };
                flying.swap_remove(at);
                if let Some(value) = value {
                    found.insert(id, value);
                }
            }
            Err(RecvTimeoutError::Timeout) => {
                let now = Instant::now();
                flying.retain(|(_, deadline, cancel)| {
                    let late = *deadline <= now;
                    if late {
                        cancel.cancel();
                    }
                    !late
                });
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
        while flying.len() < limit.max(1) && goes_on() {
            let before = flying.len();
            begin(&mut flying);
            if flying.len() == before {
                break;
            }
        }
    }
    found
}
