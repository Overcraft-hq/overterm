//! Watches the room on the disks: the home's, and those that a known checkout
//! is on. One question to the system a minute while a window is on the screen,
//! and one when macOS says that a disk gets full; never a walk. It deletes
//! nothing, it says that there is little left.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use overterm_platform::{Folder, Platform};

use crate::space::{Crossings, Level, Line, Volume};
use crate::system::bell::Bell;
use crate::system::{self, Computer, Files};
use crate::text;

/// Clones are the same guard.
#[derive(Clone)]
pub struct Guard(Arc<Shared>);

struct Shared {
    files: Arc<dyn Files>,
    home: PathBuf,
    is_isolated: bool,
    bell: Bell,
    /// Held for a moment only.
    state: Mutex<State>,
    wake: Box<dyn Fn() + Send + Sync>,
}

#[derive(Default)]
struct State {
    looks: usize,
    /// The thread runs.
    is_running: bool,
    /// `None`: the person has turned Disk off.
    line: Option<Line>,
    checkouts: Vec<PathBuf>,
    /// The home's first.
    volumes: Vec<Volume>,
    /// Which disk each checkout is on.
    places: HashMap<PathBuf, u64>,
    crossings: Crossings,
    crossed: Vec<Volume>,
    /// Instead of the computer's.
    made: Option<Vec<Volume>>,
}

impl Guard {
    pub const EVERY: Duration = Duration::from_secs(60);
    /// So many checkouts are asked about.
    const MOST: usize = 64;

    /// `wake` is called when something is new, on the guard's thread, and is to
    /// say no more than that. Watches nothing until it has a [`Line`].
    pub fn new(platform: &Platform, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let home = platform.folders().path(Folder::Home).to_owned();
        Self::over(Arc::new(Computer), home, platform.is_isolated(), wake)
    }

    fn over(
        files: Arc<dyn Files>,
        home: PathBuf,
        is_isolated: bool,
        wake: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        let (bell, state) = (Bell::new(!is_isolated), Mutex::default());
        Self(Arc::new(Shared { files, home, is_isolated, bell, state, wake: Box::new(wake) }))
    }

    /// What the person has set (`None`: Disk is off), and the checkouts whose
    /// disks count.
    pub fn set(&self, line: Option<Line>, checkouts: Vec<PathBuf>) {
        let mut state = self.0.state();
        if state.line == line && state.checkouts == checkouts {
            return;
        }
        (state.line, state.checkouts) = (line, checkouts);
        if line.is_none() {
            state.volumes.clear();
            (state.crossings, state.crossed) = Default::default();
        }
        self.0.start(state);
    }

    /// A window is on the screen, until what this returns is dropped.
    pub fn look(&self) -> Look {
        let mut state = self.0.state();
        state.looks += 1;
        self.0.start(state);
        Look(self.0.clone())
    }

    /// Something was moved or deleted: how much is there now?
    pub fn again(&self) {
        self.0.start(self.0.state());
    }

    /// The disks as they were last, the home's first.
    pub fn volumes(&self) -> Vec<Volume> {
        self.0.state().volumes.clone()
    }

    /// The disk that `path` is on: that of the deepest known checkout it is
    /// in, else the home's.
    pub fn of(&self, path: &Path) -> Option<Volume> {
        let state = self.0.state();
        let above = state.places.iter().filter(|(checkout, _)| path.starts_with(checkout));
        let deepest = above.max_by_key(|(checkout, _)| checkout.components().count());
        let on = deepest.and_then(|(_, id)| state.volumes.iter().find(|volume| volume.id == *id));
        on.or(state.volumes.first()).cloned()
    }

    /// The disk that `path` is on, asked now, whoever looks. For a thread that
    /// may wait.
    pub fn ask(&self, path: &Path) -> Option<Volume> {
        let made = self.0.state().made.clone();
        match made {
            Some(made) => made.into_iter().next(),
            None => self.0.files.volume(path).ok(),
        }
    }

    pub fn line(&self) -> Option<Line> {
        self.0.state().line
    }

    /// A disk that is under the line: the home's before another.
    pub fn low(&self) -> Option<(Volume, Level)> {
        let state = self.0.state();
        let line = state.line?;
        let level = |volume: &Volume| line.level(volume.space.available);
        let low = state.volumes.iter().map(|volume| (volume, level(volume)));
        let low = low.filter(|(_, level)| *level != Level::Enough);
        low.map(|(volume, level)| (volume.clone(), level)).next()
    }

    /// `Low disk: 8 GB available — the Disk page shows what could go`
    pub fn warning(&self) -> Option<String> {
        let (volume, _) = self.low()?;
        let is_homes = self.0.state().volumes.first().is_some_and(|first| first.id == volume.id);
        let on = match &volume.name {
            _ if is_homes => String::new(),
            Some(name) => format!(" on {}", text::shown(name)),
            None => " on another disk".to_owned(),
        };
        let available = text::size(volume.space.available);
        Some(format!("Low disk{on}: {available} available — the Disk page shows what could go"))
    }

    /// The disks that went under the line since this was asked last: the person
    /// is told of each once ([`notice`](crate::space::notice)).
    pub fn crossed(&self) -> Vec<Volume> {
        std::mem::take(&mut self.0.state().crossed)
    }

    /// These disks instead of the computer's, the home's first. Only in an
    /// isolated run; says whether it is one.
    pub fn make_up(&self, volumes: Vec<Volume>) -> bool {
        if self.0.is_isolated {
            let mut state = self.0.state();
            state.made = Some(volumes);
            self.0.start(state);
        }
        self.0.is_isolated
    }

    pub fn is_running(&self) -> bool {
        self.0.state().is_running
    }
}

impl fmt::Debug for Guard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let state = self.0.state();
        f.debug_struct("Guard")
            .field("looks", &state.looks)
            .field("volumes", &state.volumes)
            .finish_non_exhaustive()
    }
}

/// A window on the screen. Dropped, there is one less.
#[must_use = "nothing is watched once it is dropped"]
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
        if state.looks == 0 {
            self.0.bell.ring();
        }
    }
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads now, and again and again while somebody looks.
    fn start(self: &Arc<Self>, mut state: MutexGuard<'_, State>) {
        if state.is_running {
            self.bell.ring();
        } else if state.looks > 0 && state.line.is_some() {
            let shared = self.clone();
            let thread = thread::Builder::new().name("disk guard".to_owned());
            state.is_running = thread.spawn(move || shared.run()).is_ok();
        }
    }

    fn run(&self) {
        /// Should it panic, the next look starts another.
        struct End<'a>(&'a Shared);
        impl Drop for End<'_> {
            fn drop(&mut self) {
                if thread::panicking() {
                    self.0.state().is_running = false;
                }
            }
        }

        system::quiet();
        let _end = End(self);
        // Whoever rang before meant the thread before.
        self.bell.wait(Duration::ZERO);
        loop {
            let mut state = self.state();
            if state.looks == 0 || state.line.is_none() {
                state.is_running = false;
                return;
            }
            let (made, checkouts) = (state.made.clone(), state.checkouts.clone());
            drop(state);
            self.land(made.map_or_else(|| self.read(&checkouts), |made| (made, HashMap::new())));
            self.bell.wait(Guard::EVERY);
        }
    }

    /// Every disk, and which of them each checkout is on.
    fn read(&self, checkouts: &[PathBuf]) -> (Vec<Volume>, HashMap<PathBuf, u64>) {
        let mut volumes: Vec<Volume> = self.files.volume(&self.home).into_iter().collect();
        let mut places = HashMap::new();
        for checkout in checkouts.iter().take(Guard::MOST) {
            let Ok(look) = self.files.look_through(checkout) else { continue };
            let id = look.identity.volume;
            if !volumes.iter().any(|volume| volume.id == id) {
                let Ok(volume) = self.files.volume(checkout) else { continue };
                volumes.push(volume);
            }
            places.insert(checkout.clone(), id);
        }
        (volumes, places)
    }

    fn land(&self, (volumes, places): (Vec<Volume>, HashMap<PathBuf, u64>)) {
        let mut state = self.state();
        let Some(line) = state.line else { return };
        state.places = places;
        if state.volumes == volumes {
            return;
        }
        let mut new = state.crossings.update(&volumes, line);
        state.crossed.append(&mut new);
        state.volumes = volumes;
        drop(state);
        (self.wake)();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Instant;

    use super::*;
    use crate::made::{Disk, GB};
    use crate::space::Space;
    use crate::tree::Identity;

    const LINE: Option<Line> = Some(Line { gigabytes: 10.0 });

    fn eventually(what: &str, is_so: impl Fn() -> bool) {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn guard() -> (Arc<Disk>, Guard, Arc<AtomicUsize>) {
        let disk = Arc::new(Disk::default());
        disk.folder("/h").folder("/w/shop").folder("/data/api");
        disk.with("/data/api", |node| node.look.identity = Identity::new(7, 70));
        disk.set_space(1, 80 * GB);
        disk.set_space(7, 90 * GB);
        let woken = Arc::new(AtomicUsize::new(0));
        let count = woken.clone();
        let wake = move || {
            count.fetch_add(1, Ordering::Relaxed);
        };
        (disk.clone(), Guard::over(disk, "/h".into(), true, wake), woken)
    }

    fn all() -> Vec<PathBuf> {
        vec!["/w/shop".into(), "/data/api".into(), "/gone".into()]
    }

    fn available(guard: &Guard) -> Vec<u64> {
        guard.volumes().iter().map(|volume| volume.space.available / GB).collect()
    }

    #[test]
    fn it_reads_only_while_a_window_shows_and_disk_is_on() {
        let (disk, guard, woken) = guard();
        guard.set(LINE, all());
        assert!(!guard.is_running());
        guard.set(None, all());
        let look = guard.look();
        assert!(!guard.is_running(), "Disk is off");
        guard.set(LINE, all());
        eventually("it reads", || available(&guard) == [80, 90]);
        assert_eq!(guard.of(Path::new("/data/api/src")).unwrap().id, 7);
        assert_eq!(guard.of(Path::new("/data/other")).unwrap().id, 1, "the home's");
        disk.set_space(1, 70 * GB);
        guard.again();
        eventually("it reads again", || available(&guard) == [70, 90]);
        // The disks are there a moment before the window is told.
        eventually("it tells of both", || woken.load(Ordering::Relaxed) == 2);
        let reads =
            || disk.asked.lock().unwrap().iter().filter(|it| *it == Path::new("/h")).count();
        let before = reads();
        // As one begins, the one before is over.
        for more in 1..=2 {
            guard.again();
            eventually("it reads once more", || reads() >= before + more);
        }
        assert_eq!(woken.load(Ordering::Relaxed), 2, "only of what is new");
        let second = guard.look();
        drop(look);
        assert!(guard.is_running());
        drop(second);
        eventually("the thread ends", || !guard.is_running());
        let _look = guard.look();
        guard.set(None, all());
        eventually("the thread ends", || !guard.is_running());
        assert!(guard.volumes().is_empty());
    }

    #[test]
    fn a_disk_under_the_line_is_told_of_once() {
        let (disk, guard, _) = guard();
        guard.set(LINE, all());
        let _look = guard.look();
        eventually("it reads", || available(&guard) == [80, 90]);
        assert_eq!((guard.warning(), guard.crossed().len()), (None, 0));
        disk.set_space(7, 4 * GB);
        guard.again();
        eventually("it reads again", || available(&guard) == [80, 4]);
        let warning = guard.warning().unwrap();
        assert!(warning.starts_with("Low disk on Disk 7: 4 GB available — "), "{warning}");
        assert_eq!(guard.low().unwrap().1, Level::Critical);
        assert_eq!((guard.crossed().len(), guard.crossed().len()), (1, 0));
        disk.set_space(1, 8 * GB);
        guard.again();
        eventually("it reads again", || available(&guard) == [8, 4]);
        let warning = guard.warning().unwrap();
        assert!(warning.starts_with("Low disk: 8 GB available — "), "the home’s first: {warning}");
        assert_eq!(guard.crossed()[0].id, 1);
    }

    #[test]
    fn an_isolated_run_can_have_made_up_disks() {
        let (disk, guard, _) = guard();
        guard.set(LINE, all());
        let _look = guard.look();
        let space = Space { available: 2 * GB, total: 100 * GB, plain: None };
        assert!(guard.make_up(vec![Volume { id: 1, space, ..Volume::default() }]));
        eventually("they are taken", || available(&guard) == [2]);
        assert_eq!(guard.ask(Path::new("/data/api")).unwrap().space, space);
        let own = Guard::over(disk, "/h".into(), false, || {});
        assert!(!own.make_up(Vec::new()));
        assert_eq!(own.ask(Path::new("/data/api")).unwrap().id, 7);
        assert!(own.ask(Path::new("/nowhere")).is_none());
    }
}
