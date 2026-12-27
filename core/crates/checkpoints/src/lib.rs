//! A checkout as it was at an agent's every turn, so that a turn that went wrong is
//! undone, whatever git knows of it.
//!
//! - [`checkpoint`]: what one is, and which are kept.
//! - [`store`]: where: a repository of Overterm's own, beside the person's.
//! - [`restore`]: one put back, asked first.
//!
//! All of it takes git's time and the disk's: never on the interface's thread.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use jiff::Timestamp;
use overterm_git::program::GitError;
use overterm_git::status::{self, ChangedFile};
use overterm_platform::process::{Cancel, Environment, Processes};

pub mod checkpoint;
pub mod restore;
pub mod store;

pub use checkpoint::{Checkpoint, Limits, Reason};
pub use store::{Name, Place};

use store::{Call, Runs};

/// Why something wasn't done.
#[derive(Debug)]
pub enum Trouble {
    NoCheckout,
    /// No checkpoint was taken, for a reason that isn't a fault.
    Skipped(String),
    Git(GitError),
    Io(io::Error),
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoCheckout => f.write_str("this folder is in no git checkout"),
            Self::Skipped(why) => f.write_str(why),
            Self::Git(error) => write!(f, "{error}"),
            Self::Io(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for Trouble {}

impl From<GitError> for Trouble {
    fn from(error: GitError) -> Self {
        Self::Git(error)
    }
}

impl From<io::Error> for Trouble {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// How a checkpoint went.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken {
    New(Checkpoint),
    /// Nothing changed since the last one, which is this.
    Same(Checkpoint),
}

/// The checkpoints of every checkout, in one folder.
#[derive(Debug, Clone)]
pub struct Checkpoints {
    base: PathBuf,
    pub limits: Limits,
    pub(crate) runs: Runs,
}

/// One that is about to be kept.
pub(crate) struct New<'a> {
    pub(crate) tree: &'a str,
    pub(crate) reason: Reason,
    pub(crate) agent: Option<&'a str>,
    pub(crate) now: Timestamp,
}

/// What changed since one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Since {
    pub all: Vec<Checkpoint>,
    pub one: Checkpoint,
    /// The checkout as it is now, as a tree in the store.
    pub now: String,
    pub files: Vec<ChangedFile>,
}

impl Checkpoints {
    /// `base` is the folder for them that the running app has of `overterm-platform`: two
    /// apps have two. `None`: there is no git.
    pub fn new(
        base: impl Into<PathBuf>,
        processes: &Processes,
        environment: &Environment,
    ) -> Option<Self> {
        let runs = Runs::new(processes, environment)?;
        Some(Self { base: base.into(), limits: Limits::default(), runs })
    }

    pub(crate) fn find(&self, folder: &Path, cancel: &Cancel) -> Result<Place, Trouble> {
        Place::find(&self.runs, folder, &self.base, cancel)?.ok_or(Trouble::NoCheckout)
    }

    /// Keeps the checkout of `folder` as it is.
    pub fn take(
        &self,
        folder: &Path,
        reason: Reason,
        agent: Option<&str>,
        now: Timestamp,
        cancel: &Cancel,
    ) -> Result<Taken, Trouble> {
        let place = self.find(folder, cancel)?;
        let _held = place.hold()?;
        place.prepare(&self.runs, cancel)?;
        let tree = place.picture(&self.runs, &self.limits, cancel)?;
        if let Some(last) = self.all(&place, cancel)?.into_iter().next()
            && last.tree == tree
        {
            return Ok(Taken::Same(last));
        }
        let new = New { tree: &tree, reason, agent, now };
        self.commit(&place, &new, None, cancel).map(Taken::New)
    }

    /// The last one first.
    pub fn list(&self, folder: &Path, cancel: &Cancel) -> Result<Vec<Checkpoint>, Trouble> {
        let place = self.find(folder, cancel)?;
        if place.is_there() { self.all(&place, cancel) } else { Ok(Vec::new()) }
    }

    pub(crate) fn all(&self, place: &Place, cancel: &Cancel) -> Result<Vec<Checkpoint>, Trouble> {
        let format = format!("--format={}", checkpoint::FORMAT);
        let asked = ["for-each-ref", &format, checkpoint::REFS];
        Ok(Checkpoint::read(&place.text(&self.runs, Call::of(asked), cancel)?))
    }

    /// Keeps it, and lets go of the oldest, but not of `spared`.
    pub(crate) fn commit(
        &self,
        place: &Place,
        &New { tree, reason, agent, now }: &New<'_>,
        spared: Option<&Checkpoint>,
        cancel: &Cancel,
    ) -> Result<Checkpoint, Trouble> {
        let all = self.all(place, cancel)?;
        let (number, turn) = all.first().map_or((0, 0), |last| (last.number, last.turn));
        let (number, turn) = (number + 1, turn + u32::from(reason == Reason::TurnEnded));
        let message = Checkpoint::message(reason, turn, agent);
        let at = format!("{} +0000", now.as_second());
        let mut call = Call::of(["commit-tree", tree, "-m", &message]);
        let variables = [
            ("GIT_AUTHOR_NAME", "Overterm"),
            ("GIT_AUTHOR_EMAIL", "checkpoints@overterm.invalid"),
            ("GIT_COMMITTER_NAME", "Overterm"),
            ("GIT_COMMITTER_EMAIL", "checkpoints@overterm.invalid"),
            ("GIT_AUTHOR_DATE", at.as_str()),
            ("GIT_COMMITTER_DATE", at.as_str()),
        ];
        call.variables = &variables;
        let id = place.text(&self.runs, call, cancel)?;
        let kept = Checkpoint::place(number);
        place.run(&self.runs, Call::of(["update-ref", &kept, &id]), cancel)?;
        let all = self.all(place, cancel)?;
        let new = all.iter().find(|it| it.number == number).cloned();
        let new = new.ok_or_else(|| io::Error::other("the checkpoint wasn't kept"))?;
        // It is there, whatever becomes of the old ones.
        let old = all.into_iter().filter(|it| Some(it) != spared).collect();
        let _ = self.let_go(place, old, now, cancel);
        Ok(new)
    }

    /// Those that are too many or too old, and as many as it takes for the store to be as
    /// small as it may be.
    fn let_go(
        &self,
        place: &Place,
        mut all: Vec<Checkpoint>,
        now: Timestamp,
        cancel: &Cancel,
    ) -> Result<(), Trouble> {
        let expired: Vec<Checkpoint> =
            self.limits.expired(&all, now).into_iter().cloned().collect();
        self.forget(place, &expired, cancel)?;
        all.retain(|it| !expired.contains(it));
        while self.size(place, cancel)? > self.limits.store {
            let Some(oldest) = Limits::first_to_go(&all, now).cloned() else { break };
            self.forget(place, std::slice::from_ref(&oldest), cancel)?;
            all.retain(|it| *it != oldest);
        }
        Ok(())
    }

    fn forget(&self, place: &Place, gone: &[Checkpoint], cancel: &Cancel) -> Result<(), Trouble> {
        if gone.is_empty() {
            return Ok(());
        }
        for one in gone {
            let kept = Checkpoint::place(one.number);
            place.run(&self.runs, Call::of(["update-ref", "-d", &kept]), cancel)?;
        }
        // What nothing else has: the index keeps what the checkout is now.
        place.run(&self.runs, Call::of(["prune", "--expire=now"]), cancel)?;
        Ok(())
    }

    /// What the store's own objects take, in bytes.
    fn size(&self, place: &Place, cancel: &Cancel) -> Result<u64, Trouble> {
        let said = place.text(&self.runs, Call::of(["count-objects", "-v"]), cancel)?;
        let kilobytes = said.lines().filter_map(|line| line.split_once(": "));
        let kilobytes = kilobytes.filter(|(name, _)| matches!(*name, "size" | "size-pack"));
        Ok(kilobytes.filter_map(|(_, size)| size.parse::<u64>().ok()).sum::<u64>() * 1024)
    }

    /// What changed since the one that `choose` picks of them; it is told what the checkout
    /// is now. `None`: there is none.
    pub fn since(
        &self,
        folder: &Path,
        choose: impl FnOnce(&[Checkpoint], &str) -> Option<Checkpoint>,
        cancel: &Cancel,
    ) -> Result<Option<Since>, Trouble> {
        let place = self.find(folder, cancel)?;
        if !place.is_there() {
            return Ok(None);
        }
        let _held = place.hold()?;
        place.prepare(&self.runs, cancel)?;
        let all = self.all(&place, cancel)?;
        if all.is_empty() {
            return Ok(None);
        }
        let now = place.picture(&self.runs, &self.limits, cancel)?;
        let Some(one) = choose(&all, &now) else { return Ok(None) };
        let asked = |how| ["diff-tree", "-r", "-z", how, "-M", one.tree.as_str(), now.as_str()];
        let said = place.run(&self.runs, Call::of(asked("--name-status")), cancel)?;
        let mut files = status::name_status(&String::from_utf8_lossy(&said));
        let said = place.run(&self.runs, Call::of(asked("--numstat")), cancel)?;
        let counts = status::numstat(&String::from_utf8_lossy(&said));
        for file in &mut files {
            (file.added, file.removed) = counts.get(&file.path).copied().unwrap_or_default();
        }
        Ok(Some(Since { all, one, now, files }))
    }

    /// What changed in one file.
    pub fn diff(
        &self,
        folder: &Path,
        since: &Since,
        file: &ChangedFile,
        cancel: &Cancel,
    ) -> Result<String, Trouble> {
        let place = self.find(folder, cancel)?;
        let mut asked = vec!["--literal-pathspecs", "diff", "--no-color", "--no-ext-diff"];
        asked.extend(["--default-prefix", "-M", &since.one.tree, &since.now, "--"]);
        asked.extend(file.original.as_deref());
        asked.push(&file.path);
        let said = place.run(&self.runs, Call::of(asked), cancel)?;
        Ok(String::from_utf8_lossy(&said).into_owned())
    }

    /// The checkpoints of checkouts that somebody deleted
    /// ([`overterm_platform::is_deleted`]) go with them.
    pub fn forget_deleted(&self, is_deleted: impl Fn(&Path) -> bool) -> io::Result<()> {
        store::forget_deleted(&self.base, is_deleted)
    }
}
