//! The one way that anything goes: asked about, agreed to, and looked at once
//! more, one by one, just before.
//!
//! What the person is asked about is kept with the answer, so that nothing else
//! goes for it. Then, for each: when it was listed, what may never go, that it
//! is still the same thing, what runs in it, a repository in it, its class as
//! the disk and Git have it now. Its folder is held, not found again by its
//! path; and what landed in the trash is compared with what was looked at. If
//! it is something else, it is put back and the rest stays.
//!
//! Nothing falls back to deleting. A run that isn't the person's own only
//! reaches its own folders.

use std::path::{Path, PathBuf};

use jiff::Timestamp;
use overterm_platform::trash::Trash;
use overterm_platform::{Folder, Platform};

use crate::classify::{Bounds, class_now, repositories_inside};
use crate::git::Git;
use crate::place::{Facts, Known, Place};
use crate::question::{Left, Question, left_out};
use crate::reclaim::{
    Item, LISTED_FOR, Live, Policy, READ_FOR, Source, is_fresh, live_refusal, repository_refusal,
};
use crate::review::{Row, delete_question};
use crate::system::held::{self, Held, Limits};
use crate::system::{Computer, Files, Os};
use crate::text;

/// Whether a folder that a scan listed goes on a system, a checkout's build output
/// too. The tools' caches go on all of them.
pub fn moves_folders(os: Os) -> bool {
    os == Os::Mac
}

/// What goes on in a folder now, by its path. `None`: it couldn't be read.
pub type Watch<'a> = &'a dyn Fn(&Path) -> Option<Live>;

/// What a look at a folder needs beside the disk.
#[derive(Clone, Copy)]
pub struct Around<'a> {
    pub known: &'a Known,
    pub git: &'a dyn Git,
    pub watch: Watch<'a>,
}

/// A question, with what it is about.
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Asked {
    question: Question,
    items: Vec<Item>,
    source: Source,
    is_forever: bool,
}

/// The person's yes to one [`Asked`].
#[derive(Debug, Clone, PartialEq, Eq)]
#[must_use]
pub struct Agreed(Asked);

impl Asked {
    pub fn question(&self) -> &Question {
        &self.question
    }

    /// What the question is about.
    pub fn items(&self) -> &[Item] {
        &self.items
    }

    /// Where they are from.
    pub fn source(&self) -> &Source {
        &self.source
    }

    /// The person pressed the button, and typed this where something has to
    /// be. `None`: they typed something else.
    pub fn agreed(&self, typed: &str) -> Option<Agreed> {
        let expected = self.question.typed.as_ref();
        let is_right = expected.is_none_or(|expected| expected.trim() == typed.trim());
        is_right.then(|| Agreed(self.clone()))
    }
}

/// A folder that is only partly gone.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Partly {
    pub path: PathBuf,
    pub removed: u64,
    /// What it stopped at, from the folder on.
    pub at: String,
    pub why: String,
}

/// What was done.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    /// In the trash now, or deleted: the paths they had.
    pub gone: Vec<PathBuf>,
    pub left: Vec<Left>,
    pub partly: Vec<Partly>,
    /// A folder changed while it moved, so the rest wasn't.
    pub is_swapped: bool,
}

impl Outcome {
    /// What the person reads when not everything went. Empty: it did.
    pub fn said(&self, home: &Path) -> Vec<String> {
        let partly = self.partly.iter().map(|one| {
            format!(
                "{}: partly deleted — {} removed, then it stopped at {}: {} What is left is still \
                 there; nothing past that was touched.",
                text::path(&one.path, home),
                text::count(one.removed, "item", "items"),
                one.at,
                one.why
            )
        });
        partly.chain(left_out(&self.left, home)).collect()
    }
}

/// Where a test takes a hand in it.
#[cfg(test)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// Everything was looked at.
    Checked,
    /// The folder is held; the trash is asked next.
    Held,
}

#[cfg(test)]
type Meanwhile = Box<dyn Fn(Step, &Path)>;

pub struct Cleaner {
    os: Os,
    trash: Trash,
    /// The only folders that a run of its own reaches; `None`: the person's.
    own: Option<Vec<PathBuf>>,
    /// Whether what a scan listed goes.
    moves_folders: bool,
    #[cfg(test)]
    meanwhile: Option<Meanwhile>,
}

enum Stopped {
    Left(String),
    /// Something else moved in its place: no more of this batch.
    Swapped(String),
}

impl Cleaner {
    pub fn new(platform: &Platform) -> Self {
        let own = |folder| {
            let path = platform.folders().path(folder);
            Computer.real(path).unwrap_or_else(|_| path.to_owned())
        };
        let own = || vec![own(Folder::Home), own(Folder::Support)];
        Self {
            os: Os::HERE,
            trash: platform.trash(),
            own: platform.is_isolated().then(own),
            moves_folders: moves_folders(Os::HERE),
            #[cfg(test)]
            meanwhile: None,
        }
    }

    /// On every system, for a test: it only reaches the test's own folders.
    #[cfg(test)]
    pub(crate) fn switched_on(platform: &Platform) -> Self {
        assert!(platform.is_isolated());
        Self { moves_folders: true, ..Self::new(platform) }
    }

    /// Why a folder that a scan listed stays, whatever it is; `None`: it may go.
    pub fn folders_stay(&self) -> Option<String> {
        (!self.moves_folders).then(|| {
            format!(
                "On {} Overterm cleans only the tools’ caches so far: folders stay.",
                self.os.name()
            )
        })
    }

    fn is_off(&self, source: &Source) -> Option<String> {
        match source {
            Source::Caches => None,
            Source::Folders { .. } => self.folders_stay(),
        }
    }

    /// Why a row isn't offered to be moved, or deleted for good: what doesn't
    /// change while it is shown. Quick, and no permission: Git, what runs in it
    /// and what it is now are asked when the question is.
    pub fn refusal(
        &self,
        item: &Item,
        source: &Source,
        known: &Known,
        is_forever: bool,
    ) -> Option<String> {
        let policy = Policy { os: self.os, known, source };
        let facts = Facts::read(&Computer, &item.path, &known.home);
        let refusal = if is_forever { Policy::delete_refusal } else { Policy::refusal };
        self.is_off(source).or_else(|| refusal(&policy, item, &facts))
    }

    /// Looks at each again and puts the question about those that may go, in
    /// `words`' words: it is given them with where they are, and what is left
    /// out.
    ///
    /// # Errors
    ///
    /// Why each is left out, when none may go.
    pub fn ask_to_move(
        &self,
        items: Vec<Item>,
        source: &Source,
        around: Around<'_>,
        words: impl FnOnce(&[(Item, Place)], &[Left]) -> Question,
    ) -> Result<Asked, Vec<Left>> {
        let mut may = Vec::new();
        let mut left = Vec::new();
        for item in items {
            match self.look_at(&item, source, around, false) {
                Ok(facts) => {
                    let place = around.known.place(&item.path, &facts);
                    may.push((item, place));
                }
                Err(why) => left.push(Left { path: item.path, why }),
            }
        }
        if may.is_empty() {
            return Err(left);
        }
        let question = words(&may, &left);
        let items = may.into_iter().map(|(item, _)| item).collect();
        Ok(Asked { question, items, source: source.clone(), is_forever: false })
    }

    /// The same before one folder is deleted for good.
    ///
    /// # Errors
    ///
    /// Why it isn't.
    pub fn ask_to_delete(
        &self,
        row: &Row,
        source: &Source,
        around: Around<'_>,
    ) -> Result<Asked, Left> {
        self.look_at(&row.item, source, around, true)
            .map_err(|why| Left::new(&row.item.path, why))?;
        let question = delete_question(row, (self.os, &around.known.home));
        let items = vec![row.item.clone()];
        Ok(Asked { question, items, source: source.clone(), is_forever: true })
    }

    /// Does what the person agreed to, one after the other, each looked at
    /// again just before. Blocks for as long as it takes.
    pub fn go(&self, agreed: Agreed, around: Around<'_>) -> Outcome {
        self.go_unless(agreed, around, |_| None)
    }

    /// The same, where something may have come up since the question: why one
    /// of them stays after all.
    pub(crate) fn go_unless(
        &self,
        agreed: Agreed,
        around: Around<'_>,
        stays: impl Fn(&Item) -> Option<String>,
    ) -> Outcome {
        let Agreed(Asked { items, source, is_forever, .. }) = agreed;
        let mut outcome = Outcome::default();
        let mut items = items.into_iter();
        for item in items.by_ref() {
            let done = if let Some(why) = stays(&item) {
                Err(Stopped::Left(why))
            } else if is_forever {
                self.delete(&item, &source, around)
            } else {
                self.put(&item, &source, around).map(|()| None)
            };
            match done {
                Ok(None) => outcome.gone.push(item.path),
                Ok(Some(partly)) => outcome.partly.push(partly),
                Err(Stopped::Left(why)) => outcome.left.push(Left { path: item.path, why }),
                Err(Stopped::Swapped(why)) => {
                    outcome.left.push(Left { path: item.path, why });
                    outcome.is_swapped = true;
                    break;
                }
            }
        }
        const REST: &str = "Not moved: the batch stopped when a folder changed while it moved.";
        outcome.left.extend(items.map(|item| Left::new(&item.path, REST)));
        outcome
    }

    /// Everything about one of them, read now.
    fn look_at(
        &self,
        item: &Item,
        source: &Source,
        Around { known, git, watch }: Around<'_>,
        is_forever: bool,
    ) -> Result<Facts, String> {
        if let Some(why) = self.is_off(source) {
            return Err(why);
        }
        if !is_fresh(item.listed, Timestamp::now(), LISTED_FOR) {
            return Err("The scan that listed it is older than 10 minutes: Measure Again.".into());
        }
        let policy = Policy { os: self.os, known, source };
        let facts = Facts::read(&Computer, &item.path, &known.home);
        let refusal = if is_forever { Policy::delete_refusal } else { Policy::refusal };
        let name = item.name();
        let live = watch(&item.path);
        if let Some(why) = refusal(&policy, item, &facts)
            .or_else(|| live_refusal(&name, live.as_ref()))
            .or_else(|| self.of_another_run(&item.path, &facts))
        {
            return Err(why);
        }
        if facts.identity() != Some(item.identity) {
            return Err(CHANGED.into());
        }
        // The tools keep repositories of their own in their caches.
        if facts.is_folder() && *source != Source::Caches {
            let inside = repositories_inside(&Computer, &item.path, Bounds::default());
            if let Some(why) = repository_refusal(&name, &inside, self.os) {
                return Err(why);
            }
        }
        if let (Source::Folders { .. }, Some(checkout)) =
            (source, known.place(&item.path, &facts).checkout())
        {
            let now = class_now(&Computer, git, &item.path, checkout)?;
            let as_now =
                Item { class: Some(now.class), is_ruled: now.comes_back.is_some(), ..item.clone() };
            if let Some(why) = policy.class_refusal(&as_now, &facts, checkout) {
                return Err(format!("Read again now: {why}"));
            }
            if Some(now.class) != item.class {
                return Err("Its class changed since the scan: Measure Again.".into());
            }
        }
        // The rest took a while.
        let is_new = |live: &Live| is_fresh(live.at, Timestamp::now(), READ_FOR);
        if !live.as_ref().is_some_and(is_new) {
            return Err("What runs in it was read too long ago for this one: try again.".into());
        }
        Ok(facts)
    }

    /// A test or a scenario moves and deletes nothing of the person's.
    fn of_another_run(&self, path: &Path, facts: &Facts) -> Option<String> {
        let own = self.own.as_ref()?;
        let real = facts.real(path)?;
        let is_own = own.iter().any(|own| real != *own && real.starts_with(own));
        (!is_own).then(|| "A test run reaches only what is in its own folders.".to_owned())
    }

    /// Holds the folder that it is in, and finds the same thing there.
    fn hold(&self, item: &Item, facts: &Facts) -> Result<(Held, PathBuf), String> {
        #[cfg(test)]
        self.at(Step::Checked, &item.path);
        let folder = facts.folder.as_ref();
        let (Some(folder), Some(name)) = (folder, item.path.file_name()) else {
            return Err("It couldn’t be read just before: Scan Again.".into());
        };
        let held =
            Held::open(folder).map_err(|error| format!("Not touched: {error}. Scan Again."))?;
        if held.look(name).ok().map(|look| look.identity) != Some(item.identity) {
            return Err(CHANGED.into());
        }
        Ok((held, folder.join(name)))
    }

    fn put(&self, item: &Item, source: &Source, around: Around<'_>) -> Result<(), Stopped> {
        let facts = self.look_at(item, source, around, false).map_err(Stopped::Left)?;
        let (held, path) = self.hold(item, &facts).map_err(Stopped::Left)?;
        #[cfg(test)]
        self.at(Step::Held, &path);
        let landed = self.trash.put(&path).map_err(|error| Stopped::Left(format!("{error}.")))?;
        drop(held);
        if Computer.look(&landed).is_ok_and(|look| look.identity == item.identity) {
            return Ok(());
        }
        // The trash finds it by its path, and that led elsewhere.
        const SWAPPED: &str = "It changed while it moved — a folder above it was swapped";
        let trash = self.os.trash();
        Err(Stopped::Swapped(match held::move_back(&landed, &path) {
            Ok(()) => {
                forget(&landed);
                format!(
                    "{SWAPPED} — and what went to the {trash} was put back. Nothing else is moved \
                     this time."
                )
            }
            Err(error) => format!(
                "{SWAPPED}. What went to the {trash} couldn’t be put back ({error}): it is at \
                 “{}”; it came from “{}”. Take it back out if it is yours.",
                text::shown(&landed.to_string_lossy()),
                text::shown(&path.to_string_lossy())
            ),
        }))
    }

    fn delete(
        &self,
        item: &Item,
        source: &Source,
        around: Around<'_>,
    ) -> Result<Option<Partly>, Stopped> {
        let facts = self.look_at(item, source, around, true).map_err(Stopped::Left)?;
        let (held, path) = self.hold(item, &facts).map_err(Stopped::Left)?;
        #[cfg(test)]
        self.at(Step::Held, &path);
        let name = path.file_name().unwrap_or_default();
        let removal = held::remove(&held, name, item.identity, Limits::default());
        match removal.stop {
            None => Ok(None),
            Some(stop) if removal.removed == 0 => {
                Err(Stopped::Left(format!("Not deleted: {}", stop.why)))
            }
            Some(held::Stop { at, why }) => {
                Ok(Some(Partly { path: item.path.clone(), removed: removal.removed, at, why }))
            }
        }
    }

    #[cfg(test)]
    fn at(&self, step: Step, path: &Path) {
        if let Some(meanwhile) = &self.meanwhile {
            meanwhile(step, path);
        }
    }
}

const CHANGED: &str =
    "It changed since it was listed — something else is at that path now: Scan Again.";

/// The trash's note about something that was put back.
fn forget(landed: &Path) {
    let (Some(folder), Some(name)) = (landed.parent(), landed.file_name()) else { return };
    let name = name.to_string_lossy();
    let note = if cfg!(target_os = "linux") && folder.ends_with("files") {
        folder.with_file_name("info").join(format!("{name}.trashinfo"))
    } else if let Some(rest) = name.strip_prefix("$R").filter(|_| cfg!(windows)) {
        folder.join(format!("$I{rest}"))
    } else {
        return;
    };
    // Without it the trash would show something that isn't there.
    let _ = std::fs::remove_file(note);
}

#[cfg(test)]
mod tests;
