//! Watching folders: what changed in them, or each file with what happened to
//! it, from everything below the roots.
//!
//! - **macOS**: FSEvents. The system watches; a root costs the same whether
//!   it holds ten folders or a hundred thousand.
//! - **Linux**: inotify, which watches one folder at a time, so each folder
//!   below a root takes one of a number the system gives the user
//!   (`fs.inotify.max_user_watches`). Leave out what nobody asks about
//!   ([`Watch::skipping`]). When the number is used up, that is said:
//!   [`WatchError::TooManyFolders`] at the start, [`Change::Unwatched`] later.
//!   What another computer changes on a network disk isn't seen, nor is a
//!   folder above a root being renamed.
//! - **Windows**: `ReadDirectoryChangesW`, one of them a root, whatever is
//!   below it. More than it has room for between two readings is a
//!   [`Change::Rescan`]. A root, and all below it, can be renamed, deleted and
//!   replaced as if nobody watched. **No folder above it can be renamed**, by
//!   whoever tries, until shortly after the watcher is dropped: watch a
//!   worktree from its top, not a folder in it. Something moved to
//!   another folder is told as removed there and created here, and a change of
//!   attributes or permissions as modified; a folder's own aren't told.
//!
//! Those who follow the same folder share one watcher: [`Watchers`].
//!
//! A change is a hint, on every system: look at the disk for what is there
//! now. Several changes to one thing are told as one, FSEvents repeats old
//! kinds with new ones, and what came and went may be told or not.

#[cfg(target_os = "linux")]
#[path = "linux.rs"]
mod system;
#[cfg(target_os = "macos")]
#[path = "macos.rs"]
mod system;
#[cfg(windows)]
#[path = "windows.rs"]
mod system;

mod shared;

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

pub use shared::{Following, Reach, Watchers};

/// More things than this between two tellings are told as a rescan: whoever
/// listens reads the folder faster than the list.
const MOST: usize = 10_000;

type Skip = Arc<dyn Fn(&Path) -> bool + Send + Sync>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Detail {
    /// [`Change::In`]: a folder in which something changed.
    Folders,
    /// [`Change::Item`]: each file and folder that changed.
    Files,
}

/// What to watch, and how.
pub struct Watch {
    roots: Vec<PathBuf>,
    detail: Detail,
    latency: Duration,
    skip: Option<Skip>,
    /// Plays the system's limit in a test: the real one is the person's.
    #[cfg(all(test, target_os = "linux"))]
    most_folders: usize,
    /// Plays a disk that only knows the older way of telling.
    #[cfg(all(test, windows))]
    is_told_less: bool,
}

impl Watch {
    /// The folder `root` and everything below it.
    pub fn new(root: impl Into<PathBuf>, detail: Detail) -> Self {
        Self {
            roots: vec![root.into()],
            detail,
            latency: Duration::from_millis(300),
            skip: None,
            #[cfg(all(test, target_os = "linux"))]
            most_folders: usize::MAX,
            #[cfg(all(test, windows))]
            is_told_less: false,
        }
    }

    /// Another folder, told of by the same watcher.
    #[must_use]
    pub fn and(mut self, root: impl Into<PathBuf>) -> Self {
        self.roots.push(root.into());
        self
    }

    /// How long changes are gathered. The first after a quiet time is told at
    /// once. 300 ms unless said.
    #[must_use]
    pub fn latency(mut self, latency: Duration) -> Self {
        self.latency = latency;
        self
    }

    /// Leaves out every folder for which this is true, with all below it:
    /// `node_modules`, `.git/objects`. That the folder itself came or went is
    /// told, as of anything in the folder above it. It is asked with real
    /// paths, often and from the watcher's thread, so it only looks at the
    /// path.
    #[must_use]
    pub fn skipping(mut self, skip: impl Fn(&Path) -> bool + Send + Sync + 'static) -> Self {
        self.skip = Some(Arc::new(skip));
        self
    }
}

impl fmt::Debug for Watch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Watch")
            .field("roots", &self.roots)
            .field("detail", &self.detail)
            .finish_non_exhaustive()
    }
}

/// Paths are real ones, every link on the way resolved (`/private/var` on
/// macOS, `\\\\?\\C:\\` on Windows): compare them with
/// [`std::fs::canonicalize`]'s.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Something directly in this folder changed. Only with [`Detail::Folders`].
    In(PathBuf),
    /// Only with [`Detail::Files`].
    Item(Item),
    /// Changes were lost, or too many: read this folder again, and all below.
    Rescan(PathBuf),
    /// This folder is not watched, or no longer, nor what is below it. The
    /// person should hear of it.
    Unwatched { folder: PathBuf, why: String },
    /// A root was deleted, renamed or replaced: nothing more is told of it.
    /// Watch it again once it is back.
    RootGone(PathBuf),
}

/// What a [`Change`] says of one file or folder; of several, the greatest
/// counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Concern {
    /// Nothing.
    None,
    /// Something was lost: it may have changed. Whoever asks looks at its date
    /// before others hear of it.
    Perhaps,
    /// It changed, or what it is in was moved, deleted or replaced.
    Itself,
    /// Nothing more is told of it.
    Lost,
}

impl Change {
    /// What this says of `path`, a real path like those told of. What changed
    /// inside a folder is not said of the folder.
    pub fn concerns(&self, path: &Path) -> Concern {
        let (changed, says) = match self {
            // A folder is modified as well when something in it comes or goes.
            Self::Item(item) if item.path != path && !item.came_or_went() => {
                return Concern::None;
            }
            Self::Item(item) => (&item.path, Concern::Itself),
            Self::In(folder) | Self::Rescan(folder) => (folder, Concern::Perhaps),
            Self::Unwatched { folder, .. } | Self::RootGone(folder) => (folder, Concern::Lost),
        };
        if is_at_or_in(path, changed) { says } else { Concern::None }
    }
}

/// `path.starts_with(folder)`, asked of ten thousand at a time: by the bytes,
/// as both are written alike.
fn is_at_or_in(path: &Path, folder: &Path) -> bool {
    let (path, folder) = (path.as_os_str().as_encoded_bytes(), folder.as_os_str());
    path.strip_prefix(folder.as_encoded_bytes()).is_some_and(|rest| {
        let is_parted = |byte: u8| std::path::is_separator(char::from(byte));
        rest.first().is_none_or(|byte| is_parted(*byte))
            || folder.as_encoded_bytes().last().is_some_and(|byte| is_parted(*byte))
    })
}

/// What happened to a file or a folder since it was last told of; several at
/// once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub is_folder: bool,
    pub created: bool,
    pub removed: bool,
    pub modified: bool,
    /// This is one of the names, the old or the new; the other is another item
    /// if it is watched.
    pub renamed: bool,
    /// Its permissions, owner or attributes.
    pub metadata: bool,
}

impl Item {
    /// It is there and wasn't, or the other way round.
    pub fn came_or_went(&self) -> bool {
        self.created || self.removed || self.renamed
    }

    fn new(path: PathBuf, is_folder: bool) -> Self {
        Self {
            path,
            is_folder,
            created: false,
            removed: false,
            modified: false,
            renamed: false,
            metadata: false,
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum WatchError {
    #[error("{} can't be watched: {why}", root.display())]
    Root { root: PathBuf, why: String },
    /// Linux: more folders than the user may watch, other programs' counted.
    #[error(
        "{} has more folders than this system lets a user watch{}: \
         raise fs.inotify.max_user_watches",
        root.display(),
        limit.map(|limit| format!(" ({limit})")).unwrap_or_default()
    )]
    TooManyFolders { root: PathBuf, limit: Option<u64> },
    /// Linux: more watchers than the user may have.
    #[error(
        "this system lets a user have no more file watchers: raise fs.inotify.max_user_instances"
    )]
    TooManyWatchers,
    #[error("folders can't be watched: {0}")]
    Failed(String),
}

/// Watches until it is dropped.
pub struct Watcher {
    _system: system::System,
}

impl Watcher {
    /// Starts watching. What changes after this returns is told; on Linux it
    /// has walked every folder by then, so it blocks for as long.
    ///
    /// `tell` is called on a thread of the watcher's own, one call at a time.
    /// The watcher may be dropped inside it. Once it is dropped no call
    /// begins; one that is under way ends.
    pub fn start(
        watch: Watch,
        tell: impl FnMut(Vec<Change>) + Send + 'static,
    ) -> Result<Self, WatchError> {
        let roots = roots(&watch.roots)?;
        Ok(Self { _system: system::System::start(roots, &watch, Box::new(tell))? })
    }
}

impl fmt::Debug for Watcher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Watcher")
    }
}

/// The roots' real paths, without those inside another.
fn roots(given: &[PathBuf]) -> Result<Vec<PathBuf>, WatchError> {
    let mut roots: Vec<PathBuf> = Vec::new();
    for root in given {
        let failed = |why: String| WatchError::Root { root: root.clone(), why };
        let real = root.canonicalize().map_err(|error| failed(error.to_string()))?;
        if !real.is_dir() {
            return Err(failed("it isn't a folder".to_owned()));
        }
        roots.push(real);
    }
    // A folder sorts before what is in it.
    roots.sort();
    roots.dedup_by(|later, kept| later.starts_with(&*kept));
    Ok(roots)
}

/// What is to be told.
#[derive(Default)]
struct Pending {
    folders: BTreeSet<PathBuf>,
    items: BTreeMap<PathBuf, Item>,
    rescans: BTreeSet<PathBuf>,
    unwatched: BTreeMap<PathBuf, String>,
    gone: BTreeSet<PathBuf>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.folders.is_empty()
            && self.items.is_empty()
            && self.rescans.is_empty()
            && self.unwatched.is_empty()
            && self.gone.is_empty()
    }

    /// `item` happened, below one of `roots`.
    fn add(&mut self, detail: Detail, item: Item, roots: &[PathBuf]) {
        if self.folders.len() + self.items.len() >= MOST {
            self.folders.clear();
            self.items.clear();
            self.rescans.extend(roots.iter().cloned());
        }
        match detail {
            Detail::Folders => {
                if let Some(folder) = item.path.parent()
                    && !self.is_rescanned(folder)
                {
                    self.folders.insert(folder.to_owned());
                }
            }
            Detail::Files => {
                if self.is_rescanned(&item.path) {
                    return;
                }
                match self.items.get_mut(&item.path) {
                    Some(told) => {
                        told.is_folder = item.is_folder;
                        told.created |= item.created;
                        told.removed |= item.removed;
                        told.modified |= item.modified;
                        told.renamed |= item.renamed;
                        told.metadata |= item.metadata;
                    }
                    None => {
                        self.items.insert(item.path.clone(), item);
                    }
                }
            }
        }
    }

    fn is_rescanned(&self, path: &Path) -> bool {
        !self.rescans.is_empty() && path.ancestors().any(|above| self.rescans.contains(above))
    }

    fn take(&mut self) -> Vec<Change> {
        let taken = std::mem::take(self);
        let is_covered =
            |path: &Path| path.ancestors().skip(1).any(|above| taken.rescans.contains(above));
        let mut changes: Vec<Change> = Vec::new();
        changes.extend(taken.gone.iter().cloned().map(Change::RootGone));
        changes.extend(
            taken.unwatched.iter().map(|(folder, why)| Change::Unwatched {
                folder: folder.clone(),
                why: why.clone(),
            }),
        );
        changes.extend(
            taken.rescans.iter().filter(|path| !is_covered(path)).cloned().map(Change::Rescan),
        );
        let is_rescanned = |path: &Path| is_covered(path) || taken.rescans.contains(path);
        changes.extend(
            taken.folders.iter().filter(|path| !is_rescanned(path)).cloned().map(Change::In),
        );
        let items = taken.items.values().filter(|item| !is_rescanned(&item.path));
        changes.extend(items.cloned().map(Change::Item));
        changes
    }
}

#[cfg(test)]
mod tests;
