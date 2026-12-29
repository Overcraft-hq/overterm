//! Measures a list of folders, a few at a time, for whoever looks at it: the
//! tools' caches with the features' own rows, and what the agents keep.
//!
//! Nobody looks, nothing is measured: a [`Look`] is somebody who does, and with
//! the last of them the walks end, and the threads. What was measured less than
//! ten minutes ago ([`Meter::YOUNG`]) isn't measured again.

use std::collections::{HashMap, VecDeque};
use std::fmt;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::agents::{self, Kept};
use crate::caches::{self, Cache, Clean, Docker, List, Pins, Places, Row, SOURCE, Wants};
use crate::checkout::Checkout;
use crate::sources::{self, Source, source_of};
use crate::system::{self, Computer, Files, Os};
use crate::walk::{Limits, Seen};

/// What the lists are made for, as the app knows it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct About {
    pub checkouts: Vec<Checkout>,
    /// The person has Docker's page.
    pub docker: bool,
    /// The person's folder for downloads, once they asked to look into it.
    pub downloads: Option<PathBuf>,
}

/// Lists what there is to measure. Called on a thread of the meter's.
type Catalog = dyn Fn(&dyn Files, &About) -> Vec<Cache> + Send + Sync;

/// Clones are the same meter.
#[derive(Clone)]
pub struct Meter(Arc<Shared>);

struct Shared {
    files: Arc<dyn Files>,
    catalog: Box<Catalog>,
    sources: Vec<Box<dyn Source>>,
    /// Held for a moment only.
    state: Mutex<State>,
    wake: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct State {
    looks: usize,
    about: Arc<About>,
    list: List,
    /// When each was measured, by a row's or a source's id, and what was found.
    /// A source's rows are only in the list.
    kept: HashMap<String, (Timestamp, Option<Row>)>,
    round: Option<Round>,
    workers: usize,
    /// When all of it was there.
    measured: Option<Timestamp>,
}

/// One time through the list.
struct Round {
    stop: Arc<AtomicBool>,
    /// What is older is measured again; `None`: only what isn't kept.
    oldest: Option<Duration>,
    due: VecDeque<Job>,
    /// Those due and those being done.
    open: usize,
}

enum Job {
    List,
    Cache(Cache),
    /// By its place among the sources.
    Source(usize),
}

impl Meter {
    /// What is younger isn't measured again.
    pub const YOUNG: Duration = Duration::from_secs(600);
    /// So many are measured at once.
    pub const WIDTH: usize = 4;

    /// The tools' caches of this computer, in `places` where they were told to keep them
    /// elsewhere, and the rows of `sources`. `wake` is
    /// called when something is new, on whichever thread has it, and is to say
    /// no more than that.
    pub fn of_tools(
        home: &Path,
        places: Places,
        sources: Vec<Box<dyn Source>>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let home = home.to_owned();
        let catalog = move |files: &dyn Files, about: &About| {
            let checkouts: Vec<PathBuf> =
                about.checkouts.iter().map(|checkout| checkout.path.clone()).collect();
            let pins = Pins::read(&home, &checkouts);
            let (docker, downloads) = (about.docker, about.downloads.clone());
            caches::catalog(
                files,
                &home,
                &Wants { docker, downloads, pins, places: places.clone(), now: Timestamp::now() },
            )
        };
        Self::over(Arc::new(Computer), Box::new(catalog), sources, wake)
    }

    /// What the agents keep on this computer.
    pub fn of_agents(kept: Kept, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let catalog =
            move |files: &dyn Files, about: &About| agents::catalog(files, &kept, &about.checkouts);
        Self::over(Arc::new(Computer), Box::new(catalog), Vec::new(), wake)
    }

    fn over(
        files: Arc<dyn Files>,
        catalog: Box<Catalog>,
        sources: Vec<Box<dyn Source>>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let state = Mutex::default();
        Self(Arc::new(Shared { files, catalog, sources, state, wake: Box::new(wake) }))
    }

    /// What the next list is made for. By itself it makes none.
    pub fn set_about(&self, about: About) {
        self.0.state().about = Arc::new(about);
    }

    /// Measures what isn't young, for somebody who looks until what this
    /// returns is dropped.
    pub fn look(&self) -> Look {
        let mut state = self.0.state();
        state.looks += 1;
        let is_young = state.measured.is_some_and(|at| is_young(at, Self::YOUNG));
        if state.round.is_none() && !is_young {
            self.0.begin(state, Some(Self::YOUNG));
        }
        Look(self.0.clone())
    }

    /// The rows as they are: what is being measured has the size of before.
    pub fn list(&self) -> List {
        self.0.state().list.clone()
    }

    /// When all of it was there last. `None`: never, or it was left before.
    pub fn measured(&self) -> Option<Timestamp> {
        self.0.state().measured
    }

    pub fn is_measuring(&self) -> bool {
        self.0.state().round.is_some()
    }

    /// Everything again, however young.
    pub fn again(&self) {
        let mut state = self.0.state();
        state.kept.clear();
        state.measured = None;
        self.0.begin(state, Some(Duration::ZERO));
    }

    /// One row again: something was done about it. All rows of its feature
    /// where it is a feature's.
    pub fn again_one(&self, row: &str) {
        let mut state = self.0.state();
        state.kept.remove(feature(row).unwrap_or(row));
        let oldest = state.round.as_ref().and_then(|round| round.oldest);
        self.0.begin(state, oldest);
    }

    /// A row's command was typed into a tab: what it takes isn't known until it
    /// is measured again.
    pub fn typed(&self, row: &str, is_dry_run: bool) {
        let mut state = self.0.state();
        state.list.typed(row, is_dry_run);
        if !is_dry_run {
            state.kept.remove(feature(row).unwrap_or(row));
        }
        drop(state);
        (self.0.wake)();
    }

    /// What Docker's engine says; `None`: it doesn't answer.
    pub fn set_docker(&self, docker: Option<Docker>) {
        self.0.state().list.set_docker(docker);
        (self.0.wake)();
    }

    /// Why a feature doesn't let its row go now. Asks it, and may take a while.
    pub fn busy(&self, row: &str) -> Option<String> {
        source_of(&self.0.sources, row)?.busy()
    }

    /// Something is being measured, or somebody's walk is about to end.
    pub fn is_running(&self) -> bool {
        self.0.state().workers > 0
    }
}

/// `source:simulators` of `source:simulators:devices`; `None`: a tool's row.
fn feature(row: &str) -> Option<&str> {
    let (name, _) = row.strip_prefix(SOURCE)?.split_once(':')?;
    Some(&row[..SOURCE.len() + name.len()])
}

fn is_young(at: Timestamp, age: Duration) -> bool {
    Duration::try_from(Timestamp::now().duration_since(at)).is_ok_and(|since| since < age)
}

impl fmt::Debug for Meter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.0.state();
        f.debug_struct("Meter")
            .field("looks", &state.looks)
            .field("workers", &state.workers)
            .finish_non_exhaustive()
    }
}

/// Somebody who looks. Dropped, they don't.
#[must_use = "nothing is measured once it is dropped"]
pub struct Look(Arc<Shared>);

impl fmt::Debug for Look {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Look").finish()
    }
}

impl Drop for Look {
    fn drop(&mut self) {
        let mut state = self.0.state();
        state.looks -= 1;
        if state.looks == 0
            && let Some(round) = state.round.take()
        {
            round.stop.store(true, Ordering::Relaxed);
            // The next who looks has what is there and measures the rest.
            state.measured = None;
        }
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Goes through the list from its beginning, if anybody looks.
    fn begin(self: &Arc<Self>, mut state: MutexGuard<'_, State>, oldest: Option<Duration>) {
        if let Some(before) = state.round.take() {
            before.stop.store(true, Ordering::Relaxed);
        }
        if state.looks == 0 {
            state.measured = None;
            return;
        }
        let due = VecDeque::from([Job::List]);
        state.round = Some(Round { stop: Arc::default(), oldest, due, open: 1 });
        self.staff(&mut state);
    }

    /// As many threads as there is work for.
    fn staff(self: &Arc<Self>, state: &mut State) {
        while let Some(round) = &state.round
            && state.workers < Meter::WIDTH.min(round.due.len())
        {
            let shared = self.clone();
            let name = "disk meter".to_owned();
            if thread::Builder::new().name(name).spawn(move || shared.work()).is_err() {
                // The others do it all. With none, the next look tries again.
                if state.workers == 0 {
                    (state.round, state.measured) = (None, None);
                }
                return;
            }
            state.workers += 1;
        }
    }

    /// Does what is due, and ends.
    fn work(self: &Arc<Self>) {
        /// Should a job panic, its round is over, and not the meter.
        struct End<'a>(&'a Shared);
        impl Drop for End<'_> {
            fn drop(&mut self) {
                let mut state = self.0.state();
                state.workers -= 1;
                if thread::panicking() {
                    (state.round, state.measured) = (None, None);
                }
                drop(state);
                (self.0.wake)();
            }
        }

        system::quiet();
        let _end = End(self);
        loop {
            let mut state = self.state();
            let Some(round) = &mut state.round else { return };
            let Some(job) = round.due.pop_front() else { return };
            let stop = round.stop.clone();
            let about = state.about.clone();
            drop(state);
            self.do_one(job, &about, &stop);
        }
    }

    fn do_one(self: &Arc<Self>, job: Job, about: &About, stop: &Arc<AtomicBool>) {
        let now = Timestamp::now();
        match job {
            Job::List => {
                let caches = (self.catalog)(&*self.files, about);
                self.land(stop, |state| state.set(caches, &self.sources));
            }
            Job::Cache(cache) => {
                let mut going = |_: Seen| match stop.load(Ordering::Relaxed) {
                    true => ControlFlow::Break(()),
                    false => ControlFlow::Continue(()),
                };
                let (files, limits) = (&*self.files, Limits::CACHE);
                let Ok(row) = caches::measured(files, Os::HERE, cache, limits, &mut going) else {
                    return;
                };
                self.land(stop, |state| {
                    state.kept.insert(row.cache.id.clone(), (now, Some(row.clone())));
                    state.list.take(row);
                });
            }
            Job::Source(at) => {
                let source = &*self.sources[at];
                let rows = sources::rows(source, now, &TimeZone::system());
                self.land(stop, |state| {
                    state.kept.insert(format!("{SOURCE}{}", source.id()), (now, None));
                    state.list.of_source(source.id(), rows);
                });
            }
        }
    }

    /// A job is done; nothing of it is taken once its round was stopped.
    fn land(self: &Arc<Self>, stop: &Arc<AtomicBool>, take: impl FnOnce(&mut State)) {
        let mut state = self.state();
        if stop.load(Ordering::Relaxed) {
            return;
        }
        take(&mut state);
        if let Some(round) = &mut state.round {
            round.open -= 1;
            if round.open == 0 {
                let is_all = round.oldest.is_some();
                state.round = None;
                if is_all || state.measured.is_none() {
                    state.measured = Some(Timestamp::now());
                }
            }
        }
        self.staff(&mut state);
        drop(state);
        (self.wake)();
    }
}

impl State {
    /// The list is made: what is kept is taken, the rest is due.
    fn set(&mut self, caches: Vec<Cache>, sources: &[Box<dyn Source>]) {
        let Some(round) = &mut self.round else { return };
        let is_kept =
            |at: Timestamp, oldest: Option<Duration>| oldest.is_none_or(|age| is_young(at, age));
        self.list.list(caches.clone());
        // Another program is waited for: first, while the walks go on.
        for (at, source) in sources.iter().enumerate() {
            let kept = self.kept.get(&format!("{SOURCE}{}", source.id()));
            if !kept.is_some_and(|(at, _)| is_kept(*at, round.oldest)) {
                round.due.push_back(Job::Source(at));
            }
        }
        for cache in caches.into_iter().filter(|cache| cache.clean != Clean::Docker) {
            match self.kept.get(&cache.id) {
                Some((at, Some(row)))
                    if row.cache.paths == cache.paths && is_kept(*at, round.oldest) =>
                {
                    self.list.take(Row { cache, ..row.clone() });
                }
                _ => round.due.push_back(Job::Cache(cache)),
            }
        }
        round.open += round.due.len();
    }
}

#[cfg(test)]
mod tests;
