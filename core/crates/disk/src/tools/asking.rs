//! Who answers agents: the app's one reading of each checkout, waited for a
//! few seconds, and the room that the space guard reads.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use jiff::Timestamp;

use super::About;
use super::answers::{Answer, ForAgents};
use crate::census::{Census, How, Latest};
use crate::checkout::Checkout;
use crate::cleaner::Cleaner;
use crate::git::Git;
use crate::guard::Guard;
use crate::reclaim::Live;

/// What the windows know, read when it is asked, on the server's thread.
pub trait Scene: Send + Sync {
    /// Every checkout of every window.
    fn checkouts(&self) -> Vec<Checkout>;

    /// Those that the person marked as production.
    fn production(&self) -> HashSet<PathBuf>;

    /// What runs in a folder, mounts it or writes its checkout. `None`: it
    /// couldn't be read.
    fn live(&self, folder: &Path) -> Option<Live>;
}

/// Who calls.
#[derive(Debug, Clone, Copy)]
pub struct Caller<'a> {
    pub pane: &'a str,
    /// The checkout that its tab works in, as [`Scene::checkouts`] has it.
    pub checkout: Option<&'a Path>,
    /// What its tab says of a command that failed for want of room.
    pub note: Option<&'a str>,
}

/// Each call takes the server's thread for as long as its answer takes.
pub struct Agents {
    pub(super) census: Census,
    pub(super) guard: Guard,
    pub(super) git: Option<Arc<dyn Git>>,
    pub(super) cleaner: Cleaner,
    pub(super) scene: Box<dyn Scene>,
    pub(super) out: ForAgents,
    pub(super) patience: Duration,
    state: Mutex<State>,
}

#[derive(Default)]
pub(super) struct State {
    /// When the person was last asked for a pane.
    pub(super) asked: HashMap<String, Instant>,
    /// Panes that ask no more: a folder changed while theirs moved.
    pub(super) barred: HashSet<String>,
}

impl Agents {
    /// So long an answer waits for a reading.
    pub const PATIENCE: Duration = Duration::from_secs(10);
    /// So many worktrees that nobody has read are read for one answer.
    const READ: usize = 8;

    /// `hide`: any text with the credentials in it hidden; every answer goes
    /// through it.
    pub fn new(
        (census, guard): (Census, Guard),
        git: Option<Arc<dyn Git>>,
        cleaner: Cleaner,
        scene: impl Scene + 'static,
        home: &Path,
        hide: impl Fn(&str) -> String + Send + Sync + 'static,
    ) -> Self {
        let out = ForAgents { hide: Box::new(hide), home: home.to_owned() };
        let (scene, state) = (Box::new(scene), Mutex::default());
        Self { census, guard, git, cleaner, scene, out, patience: Self::PATIENCE, state }
    }

    pub(super) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether folders go anywhere on this system: without it no agent hears of `disk_trash`.
    pub fn may_move(&self) -> bool {
        self.cleaner.folders_stay().is_none()
    }

    /// Why a call is refused, as the agent reads it.
    pub fn refused(&self, why: &str) -> Answer {
        self.out.refused(why)
    }

    /// The pane that calls is in no window any more.
    pub fn for_no_pane(&self) -> Answer {
        self.out.for_no_pane()
    }

    pub fn answer(&self, about: &About, caller: &Caller<'_>) -> Answer {
        let known = || self.scene.checkouts();
        match (about, caller.checkout) {
            (About::Room, at) => {
                let volume = self.guard.ask(at.unwrap_or(&self.out.home));
                self.out.room(volume.as_ref(), self.guard.line(), caller.note)
            }
            (_, None) => self.out.not_in_a_checkout(),
            (About::Checkout { inside, limit }, Some(checkout)) => {
                let (latest, is_reading) = self.reading(checkout);
                let reading = latest.as_ref().map(|latest| &*latest.reading);
                self.out.checkout(checkout, reading, &known(), (inside, *limit), is_reading)
            }
            (About::Worktrees, Some(checkout)) => self.worktrees(checkout, &known()),
        }
    }

    /// The reading of a checkout, a young one if it comes in time; and whether
    /// it is still being made. The walk goes on to its end, for the next call.
    pub(super) fn reading(&self, checkout: &Path) -> (Option<Latest>, bool) {
        let want = self.census.want(checkout, How::checkout(checkout));
        let is_there = want.wait(self.patience).is_some();
        let is_reading = !is_there && !self.census.has_failed(checkout);
        want.finish();
        (self.census.latest(checkout), is_reading)
    }

    /// What was read before is good enough for a list; of the others, the first
    /// few are read, for as long as one answer waits.
    fn worktrees(&self, yours: &Path, known: &[Checkout]) -> Answer {
        let mine = known.iter().find(|one| one.path == yours);
        let repository = mine.map_or(yours, |one| &one.repository);
        let rows: Vec<&Checkout> =
            known.iter().filter(|one| one.repository == repository).collect();
        let paths: Vec<PathBuf> = known.iter().map(|one| one.path.clone()).collect();
        let is_unread = |one: &&&Checkout| self.census.latest(&one.path).is_none();
        let wants: Vec<_> = rows
            .iter()
            .filter(is_unread)
            .take(Self::READ)
            .map(|one| self.census.want(&one.path, How::checkout(&one.path)))
            .collect();
        let started = Instant::now();
        for want in wants {
            let _ = want.wait(self.patience.saturating_sub(started.elapsed()));
            want.finish();
        }
        let with_figures = |one: &Checkout| {
            let latest = self.census.latest(&one.path)?;
            Some(latest.reading.figures(&paths, latest.is_stale))
        };
        let rows: Vec<_> = rows.into_iter().map(|one| (one, with_figures(one))).collect();
        self.out.worktrees(&crate::text::name(repository), &rows, yours, Timestamp::now())
    }
}
