//! One walk at a time, for the whole app: folders are read for whoever wants
//! them, once for all of them, and kept for the next who asks.
//!
//! - **Nobody wants it, nothing is read.** A [`Want`] is somebody who looks at
//!   a folder; when the last for a folder is dropped its walk ends, and when
//!   nothing is left to walk the thread does.
//! - **A reading is young for a minute** ([`Census::YOUNG`]). An older one, or
//!   one of a folder that changed since, is still shown and says so; it is
//!   walked again when somebody wants it anew, never by itself.
//! - **A question waits** only as long as it says ([`Want::wait`]).

use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fmt;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use jiff::Timestamp;

use crate::checkout::Figures;
use crate::classify::{Classes, classify};
use crate::git::Git;
use crate::report::{Known, Report};
use crate::system::{self, Computer, Files, Os};
use crate::tree::Scan;
use crate::walk::{Limits, Seen, protected, scan};

/// As what a folder is read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct How {
    /// The checkout that it is, or that it is in: its folders are classed.
    pub checkout: Option<PathBuf>,
    pub limits: Limits,
}

impl How {
    pub fn checkout(top: impl Into<PathBuf>) -> Self {
        Self { checkout: Some(top.into()), limits: Limits::CHECKOUT }
    }

    /// One that the person chose, in no checkout.
    pub fn folder() -> Self {
        Self { checkout: None, limits: Limits::default() }
    }
}

/// A folder as it was read.
#[derive(Debug, Clone)]
pub struct Reading {
    /// With the classes laid over its folders.
    pub scan: Scan,
    pub classes: Classes,
    pub how: How,
    /// How long the walk took, and Git after it.
    pub took: (Duration, Duration),
    folders: usize,
}

impl Reading {
    pub(crate) fn new(
        mut scan: Scan,
        classes: Classes,
        how: How,
        took: (Duration, Duration),
    ) -> Self {
        classes.lay_over(&mut scan);
        let mut folders = 0;
        scan.each(|_, _| folders += 1);
        Self { scan, classes, how, took, folders }
    }

    /// Without what went to the trash.
    fn without(&self, paths: &[PathBuf]) -> Self {
        let mut one = self.clone();
        for path in paths {
            one.scan.remove(path);
        }
        one
    }

    /// Its size by class, without what `others` say is another checkout's.
    pub fn report(&self, others: &HashSet<PathBuf>) -> Report {
        let tracks = |folder: &Path| self.classes.tracks(folder);
        let known = Known { classes: &self.classes.by_path, tracks: &tracks, others };
        Report::of(&self.scan, &known)
    }

    /// Its sizes for the list of checkouts, of which `known` are all.
    pub fn figures(&self, known: &[PathBuf], is_stale: bool) -> Figures {
        Figures::of(&self.scan, &self.classes, known, is_stale)
    }

    /// Whether it says what somebody wants to know.
    fn serves(&self, how: &How) -> bool {
        how.checkout.is_none() || how.checkout == self.how.checkout
    }
}

/// The last reading of a folder.
#[derive(Debug, Clone)]
pub struct Latest {
    pub reading: Arc<Reading>,
    /// Something changed in it since.
    pub is_stale: bool,
}

/// Clones are the same census.
#[derive(Clone)]
pub struct Census(Arc<Shared>);

struct Shared {
    files: Arc<dyn Files>,
    git: Option<Arc<dyn Git>>,
    /// Folders of the home that aren't looked into.
    apart: Vec<PathBuf>,
    /// Held for a moment only.
    state: Mutex<State>,
    landed: Condvar,
    wake: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct State {
    wants: BTreeMap<u64, PathBuf>,
    /// Folders whose reading is wanted once more by somebody who went.
    left: HashSet<PathBuf>,
    wanted: u64,
    due: VecDeque<(PathBuf, How)>,
    going: Option<Going>,
    /// The thread runs.
    is_running: bool,
    readings: HashMap<PathBuf, Latest>,
    /// Those that couldn't be walked: gone, or no folder.
    failed: HashSet<PathBuf>,
}

struct Going {
    root: PathBuf,
    how: How,
    seen: Seen,
    stop: Arc<AtomicBool>,
    /// Something changed in it meanwhile.
    is_stale: bool,
}

impl State {
    fn is_wanted(&self, root: &Path) -> bool {
        self.left.contains(root) || self.wants.values().any(|path| path == root)
    }

    fn young(&self, root: &Path, how: &How) -> Option<&Arc<Reading>> {
        let latest = self.readings.get(root).filter(|latest| !latest.is_stale)?;
        let age = Timestamp::now().duration_since(latest.reading.scan.at);
        let is_young = Duration::try_from(age).is_ok_and(|age| age < Census::YOUNG);
        (is_young && latest.reading.serves(how)).then_some(&latest.reading)
    }

    /// Keeps as many readings that nobody wants as there is room for, the
    /// newest. What is dropped is given back, to go when nobody waits.
    fn trim(&mut self) -> Vec<Latest> {
        let unwanted = self.readings.iter().filter(|(root, _)| !self.is_wanted(root));
        let mut unwanted: Vec<_> = unwanted
            .map(|(root, latest)| (latest.reading.scan.at, latest.reading.folders, root.clone()))
            .collect();
        unwanted.sort_by_key(|(at, ..)| std::cmp::Reverse(*at));
        let mut folders = 0;
        let mut dropped = Vec::new();
        for (_, count, root) in unwanted {
            folders += count;
            if folders > Census::KEPT {
                dropped.extend(self.readings.remove(&root));
            }
        }
        dropped
    }
}

impl Census {
    /// A younger reading isn't made again for the next who wants it.
    pub const YOUNG: Duration = Duration::from_secs(60);
    /// So many folders are kept of readings that nobody wants just now.
    pub const KEPT: usize = 200_000;
    /// How often it is said how far a walk is.
    const TOLD: Duration = Duration::from_millis(100);

    /// Reads this computer. `git`: `None` where there is none, and then no
    /// folder has a class. `wake` is called when something is new, on whichever
    /// thread has it, and is to say no more than that.
    pub fn new(
        home: &Path,
        git: Option<Arc<dyn Git>>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        Self::over(Arc::new(Computer), git, protected(Os::HERE, home), wake)
    }

    fn over(
        files: Arc<dyn Files>,
        git: Option<Arc<dyn Git>>,
        apart: Vec<PathBuf>,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (state, landed) = Default::default();
        Self(Arc::new(Shared { files, git, apart, state, landed, wake: Box::new(wake) }))
    }

    /// Reads `root`, unless there is a young reading, for somebody who looks at
    /// it until what this returns is dropped.
    pub fn want(&self, root: &Path, how: How) -> Want {
        let mut state = self.0.state();
        state.wanted += 1;
        let number = state.wanted;
        state.wants.insert(number, root.to_owned());
        state.failed.remove(root);
        self.0.read(state, root, &how);
        Want { shared: self.0.clone(), number, root: root.to_owned(), how }
    }

    pub fn latest(&self, root: &Path) -> Option<Latest> {
        self.0.state().readings.get(root).cloned()
    }

    /// The reading that `path` is in, of the nearest folder above it, where
    /// `path` is a folder of it.
    pub fn covering(&self, path: &Path) -> Option<Latest> {
        let state = self.0.state();
        let mut above = path.ancestors().filter_map(|folder| state.readings.get(folder));
        above.find(|latest| latest.reading.scan.folder(path).is_some()).cloned()
    }

    /// How far the walk of `root` is. `None`: it isn't waited for.
    pub fn progress(&self, root: &Path) -> Option<Seen> {
        let state = self.0.state();
        let going = state.going.as_ref().filter(|going| going.root == root);
        let is_due = || state.due.iter().any(|(path, _)| path == root);
        going.map(|going| going.seen).or_else(|| is_due().then(Seen::default))
    }

    /// It couldn't be walked: it isn't there, or is no folder.
    pub fn has_failed(&self, root: &Path) -> bool {
        self.0.state().failed.contains(root)
    }

    /// Something changed at `path`. The readings that it is in are old, and are
    /// made again for the next who wants them.
    pub fn changed(&self, path: &Path) {
        let mut state = self.0.state();
        let touches = |root: &Path| path.starts_with(root) || root.starts_with(path);
        if let Some(going) = state.going.as_mut().filter(|going| touches(&going.root)) {
            going.is_stale = true;
        }
        let mut is_new = false;
        for (_, latest) in state.readings.iter_mut().filter(|(root, _)| touches(root)) {
            is_new |= !std::mem::replace(&mut latest.is_stale, true);
        }
        drop(state);
        if is_new {
            (self.0.wake)();
        }
    }

    /// These went to the trash: the readings are without them, and not old for
    /// that. Takes as long as copying them does.
    pub fn gone(&self, paths: &[PathBuf]) {
        let holds = |root: &Path| paths.iter().any(|path| path.starts_with(root));
        let state = self.0.state();
        let held = state.readings.iter().filter(|(root, _)| holds(root));
        let held: Vec<(PathBuf, Arc<Reading>)> =
            held.map(|(root, latest)| (root.clone(), latest.reading.clone())).collect();
        drop(state);
        for (root, before) in held {
            let after = Arc::new(before.without(paths));
            let mut state = self.0.state();
            if let Some(latest) = state.readings.get_mut(&root)
                && Arc::ptr_eq(&latest.reading, &before)
            {
                latest.reading = after;
            }
        }
        (self.0.wake)();
    }

    /// Something is being walked, or is about to be.
    pub fn is_running(&self) -> bool {
        self.0.state().is_running
    }
}

impl fmt::Debug for Census {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.0.state();
        f.debug_struct("Census")
            .field("wants", &state.wants)
            .field("is_running", &state.is_running)
            .finish_non_exhaustive()
    }
}

/// Somebody who looks at a folder. Dropped, they don't.
#[must_use = "nothing is read once it is dropped"]
pub struct Want {
    shared: Arc<Shared>,
    number: u64,
    root: PathBuf,
    how: How,
}

impl Want {
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Reads it again, however young the last reading is.
    pub fn again(&self) {
        let mut state = self.shared.state();
        if let Some(latest) = state.readings.get_mut(&self.root) {
            latest.is_stale = true;
        }
        state.failed.remove(&self.root);
        self.shared.read(state, &self.root, &self.how);
    }

    /// Somebody who doesn't wait for it, but who may ask again soon: what is
    /// being read is read to its end, and no more.
    pub fn finish(self) {
        let mut state = self.shared.state();
        let is_going = state.going.as_ref().is_some_and(|going| going.root == self.root);
        if is_going || state.due.iter().any(|(root, _)| *root == self.root) {
            state.left.insert(self.root.clone());
        }
    }

    /// The reading, once it is there. Waits for it: for a thread that may.
    /// `None`: it took longer than `patience`, or there is no such folder.
    pub fn wait(&self, patience: Duration) -> Option<Arc<Reading>> {
        let until = Instant::now().checked_add(patience)?;
        let mut state = self.shared.state();
        loop {
            if let Some(reading) = state.young(&self.root, &self.how) {
                return Some(reading.clone());
            }
            let is_waited_for = state.due.iter().any(|(root, _)| *root == self.root)
                || state.going.as_ref().is_some_and(|going| going.root == self.root);
            if !is_waited_for {
                // It grew old while it was looked at, or changed as it was
                // read: it is as new as one gets.
                let latest = state.readings.get(&self.root);
                let latest = latest.filter(|latest| latest.reading.serves(&self.how));
                return latest.map(|latest| latest.reading.clone());
            }
            let left = until.checked_duration_since(Instant::now())?;
            let waited = self.shared.landed.wait_timeout(state, left);
            state = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
    }
}

impl fmt::Debug for Want {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Want").field(&self.root).finish()
    }
}

impl Drop for Want {
    fn drop(&mut self) {
        let mut state = self.shared.state();
        state.wants.remove(&self.number);
        if state.is_wanted(&self.root) {
            return;
        }
        state.due.retain(|(root, _)| *root != self.root);
        if let Some(going) = state.going.as_ref().filter(|going| going.root == self.root) {
            going.stop.store(true, Ordering::Relaxed);
        }
        let dropped = state.trim();
        drop(state);
        drop(dropped);
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Has `root` walked, if it needs to be.
    fn read(self: &Arc<Self>, mut state: MutexGuard<'_, State>, root: &Path, how: &How) {
        let is_going = state.going.as_ref().is_some_and(|going| {
            let serves = how.checkout.is_none() || how.checkout == going.how.checkout;
            going.root == root && serves && !going.stop.load(Ordering::Relaxed)
        });
        let is_due = state.due.iter().any(|(path, due)| path == root && due == how);
        if is_going || is_due || state.young(root, how).is_some() {
            return;
        }
        state.due.push_back((root.to_owned(), how.clone()));
        if state.is_running {
            return;
        }
        state.is_running = true;
        drop(state);
        let shared = self.clone();
        let name = "disk census".to_owned();
        if thread::Builder::new().name(name).spawn(move || shared.run()).is_err() {
            // No thread to be had: the next who wants something tries again.
            let mut state = self.state();
            (state.is_running, state.due, state.left) = Default::default();
        }
    }

    /// Walks what is due, one after the other, and ends.
    fn run(&self) {
        /// Should a walk panic, the next want finds the thread gone.
        struct End<'a>(&'a Shared);
        impl Drop for End<'_> {
            fn drop(&mut self) {
                if thread::panicking() {
                    let mut state = self.0.state();
                    (state.is_running, state.going, state.left) = Default::default();
                }
                self.0.landed.notify_all();
                (self.0.wake)();
            }
        }

        system::quiet();
        let _end = End(self);
        loop {
            let mut state = self.state();
            state.going = None;
            let Some((root, how)) = state.due.pop_front() else {
                // Under the lock, so that a want that comes now starts another.
                state.is_running = false;
                return;
            };
            if state.young(&root, &how).is_some() {
                continue;
            }
            let stop = Arc::new(AtomicBool::new(false));
            state.going = Some(Going {
                root: root.clone(),
                how: how.clone(),
                seen: Seen::default(),
                stop: stop.clone(),
                is_stale: false,
            });
            drop(state);
            let reading = self.walk(&root, how, &stop);
            self.land(root, reading, &stop);
        }
    }

    /// `None`: it was stopped, or there is no such folder.
    fn walk(&self, root: &Path, how: How, stop: &AtomicBool) -> Option<Reading> {
        let mut told = Instant::now();
        let mut going = |seen| {
            if stop.load(Ordering::Relaxed) {
                return ControlFlow::Break(());
            }
            if let Some(going) = &mut self.state().going {
                going.seen = seen;
            }
            if told.elapsed() >= Census::TOLD {
                told = Instant::now();
                (self.wake)();
            }
            ControlFlow::Continue(())
        };
        let start = Instant::now();
        let files = &*self.files;
        let scan = scan(files, Os::HERE, root, &self.apart, how.limits, &mut going).ok()?;
        let walked = start.elapsed();
        if stop.load(Ordering::Relaxed) || (scan.root.is_unreadable && files.look(root).is_err()) {
            return None;
        }
        let classes = match (&how.checkout, &self.git) {
            (Some(top), Some(git)) => classify(files, &**git, &scan, top),
            _ => Classes::default(),
        };
        let classed = start.elapsed().saturating_sub(walked);
        Some(Reading::new(scan, classes, how, (walked, classed)))
    }

    fn land(&self, root: PathBuf, reading: Option<Reading>, stop: &AtomicBool) {
        let mut state = self.state();
        let is_stale = state.going.take().is_some_and(|going| going.is_stale);
        state.left.remove(&root);
        let mut before = None;
        match reading {
            Some(reading) => {
                let latest = Latest { reading: Arc::new(reading), is_stale };
                before = state.readings.insert(root, latest);
            }
            None if !stop.load(Ordering::Relaxed) => {
                before = state.readings.remove(&root);
                state.failed.insert(root);
            }
            None => {}
        }
        let dropped = state.trim();
        drop(state);
        self.landed.notify_all();
        (self.wake)();
        drop((before, dropped));
    }
}

#[cfg(test)]
mod tests;
