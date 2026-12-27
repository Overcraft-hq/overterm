//! Hearing that a folder of the tree has something else in it.
//!
//! Of the whole checkout, together with everyone else who follows it, where
//! that is one hold on one folder: macOS and Windows. Linux watches folder by
//! folder, and a person's own folder is everybody's workplace: there only the
//! folders that are open are watched, by a watcher that begins again as
//! another one opens.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use futures::channel::mpsc::UnboundedSender;
use overterm_platform::watch::{Change, Detail, Following, Reach, Watch, Watcher, Watchers};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Way {
    Whole,
    OnlyOpen,
}

impl Way {
    pub fn of(root: &Path, home: Option<&Path>) -> Self {
        let is_the_persons = home.is_some_and(|home| home.starts_with(root));
        if cfg!(target_os = "linux") || is_the_persons { Self::OnlyOpen } else { Self::Whole }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum News {
    /// Something came to these folders or went from them, by the names the
    /// tree has for them.
    Changed(Vec<PathBuf>),
    /// Nothing more is told of a part of the tree, and why.
    Lost(String),
}

/// The folders that were read, by the real paths changes are told with. Its
/// clones are the same one: the watcher's thread looks here first, so that
/// what a build writes elsewhere never comes to the interface's.
#[derive(Clone, Default)]
pub struct Read(Arc<Mutex<HashMap<PathBuf, BTreeSet<PathBuf>>>>);

impl Read {
    /// Said before the folder is read: what changes meanwhile is told. The
    /// real path, which it asks the disk for.
    pub fn add(&self, folder: &Path) -> Option<PathBuf> {
        let real = folder.canonicalize().ok()?;
        self.all().entry(real.clone()).or_default().insert(folder.to_owned());
        Some(real)
    }

    fn all(&self) -> MutexGuard<'_, HashMap<PathBuf, BTreeSet<PathBuf>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The folders these changes are about.
    fn changed(&self, changes: &[Change]) -> BTreeSet<PathBuf> {
        let all = self.all();
        let mut changed = BTreeSet::new();
        for change in changes {
            let folder = match change {
                Change::In(folder) => folder.as_path(),
                // What is written in a file is no news here.
                Change::Item(item) if !item.came_or_went() => continue,
                Change::Item(item) => match item.path.parent() {
                    Some(folder) => folder,
                    None => continue,
                },
                Change::Rescan(top)
                | Change::RootGone(top)
                | Change::Unwatched { folder: top, .. } => {
                    let below = all.iter().filter(|(real, _)| real.starts_with(top));
                    changed.extend(below.flat_map(|(_, folders)| folders.iter().cloned()));
                    continue;
                }
            };
            changed.extend(all.get(folder).into_iter().flatten().cloned());
        }
        changed
    }
}

/// Follows until it is dropped.
pub enum Follower {
    Whole { _following: Following },
    OnlyOpen { _watcher: Watcher },
}

impl Follower {
    /// Blocks: on Linux for as long as it takes to look at the open folders.
    /// `open` are the real paths of those in view.
    pub fn start(
        way: Way,
        root: &Path,
        open: HashSet<PathBuf>,
        read: Read,
        watchers: &Watchers,
        tell: UnboundedSender<News>,
    ) -> Result<Self, String> {
        let hear = move |changes: &[Change]| {
            let changed = read.changed(changes);
            if !changed.is_empty() {
                let _ = tell.unbounded_send(News::Changed(changed.into_iter().collect()));
            }
            for change in changes {
                // One that can't be read at all says that itself, in its row.
                if let Change::Unwatched { folder, why } = change
                    && folder.read_dir().is_ok()
                {
                    let _ = tell.unbounded_send(News::Lost(why.clone()));
                }
            }
        };
        let started = match way {
            Way::Whole => {
                watchers.follow(root, Reach::All, hear).map(|it| Self::Whole { _following: it })
            }
            Way::OnlyOpen => {
                let watch = Watch::new(root, Detail::Files);
                let watch = watch.skipping(move |folder| !open.contains(folder));
                Watcher::start(watch, move |changes| hear(&changes))
                    .map(|it| Self::OnlyOpen { _watcher: it })
            }
        };
        started.map_err(|error| error.to_string())
    }
}
