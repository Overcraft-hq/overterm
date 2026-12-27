//! Whether a file was written again. This is the editor's way of today, a
//! watcher for each pane: once the app has one watcher for a checkout, both
//! are to ask that one, and this file goes.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use futures::channel::mpsc;
use overterm_platform::watch::{Change, Detail, Watch, Watcher};

/// How often a file is looked at that the system doesn't watch for us, while
/// its window is the one in use.
pub const POLL: Duration = Duration::from_secs(2);

/// More than so many files of a folder that is a document aren't looked at.
const INSIDE: usize = 1000;

/// What tells one state of a file from another.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stamp {
    written: Option<SystemTime>,
    bytes: u64,
}

impl Stamp {
    /// None where there is no file. A folder that is one document is as new as
    /// the newest of what lies in it.
    pub fn of(path: &Path) -> Option<Self> {
        let about = std::fs::metadata(path).ok()?;
        let mut stamp = Self { written: about.modified().ok(), bytes: about.len() };
        if about.is_dir() {
            stamp.bytes = 0;
            for about in std::fs::read_dir(path).ok()?.take(INSIDE).flatten() {
                let Ok(about) = about.metadata() else { continue };
                stamp.written = stamp.written.max(about.modified().ok());
                stamp.bytes += about.len();
            }
        }
        Some(stamp)
    }

    pub fn bytes(&self) -> u64 {
        self.bytes
    }
}

/// The folders to watch for a file: its own, the one a link leads to, and the
/// file itself where it is a folder.
/// Never home nor what home is in: everything a person does happens there.
fn folders(file: &Path, home: Option<&Path>) -> (BTreeSet<PathBuf>, bool) {
    let home = home.and_then(|home| home.canonicalize().ok());
    let is_home = |folder: &PathBuf| home.as_ref().is_some_and(|home| home.starts_with(folder));
    let all: BTreeSet<PathBuf> = [Some(file.to_owned()), file.canonicalize().ok()]
        .into_iter()
        .flatten()
        .filter_map(|file| file.parent()?.canonicalize().ok())
        .chain(file.canonicalize().ok().filter(|file| file.is_dir()))
        .collect();
    let count = all.len();
    let watched: BTreeSet<PathBuf> = all.into_iter().filter(|folder| !is_home(folder)).collect();
    let is_whole = watched.len() == count && count > 0;
    (watched, is_whole)
}

/// Tells of every change near the file: true, or false once it can't any
/// more. Also whether all is watched: else the file has to be asked. Blocks.
pub fn watch(
    file: &Path,
    home: Option<&Path>,
    told: mpsc::UnboundedSender<bool>,
) -> (Option<Watcher>, bool) {
    let (all, is_whole) = folders(file, home);
    let mut roots = all.iter();
    let Some(first) = roots.next() else { return (None, false) };
    let watch = roots.fold(Watch::new(first, Detail::Folders), |watch, root| watch.and(root));
    let own = all.clone();
    // Only the folders themselves: below them is somebody else's.
    let watch = watch.skipping(move |folder| !own.contains(folder));
    let watcher = Watcher::start(watch, move |changes| {
        let lost =
            |change: &Change| matches!(change, Change::Unwatched { .. } | Change::RootGone(_));
        let _ = told.unbounded_send(!changes.iter().any(lost));
    });
    match watcher {
        Ok(watcher) => (Some(watcher), is_whole),
        Err(_) => (None, false),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn home_itself_is_asked_and_not_watched() {
        let home = tempfile::tempdir().unwrap();
        let inside = home.path().join("work");
        std::fs::create_dir(&inside).unwrap();
        for name in ["a.png", "work/a.png"] {
            std::fs::write(home.path().join(name), "").unwrap();
        }
        let (watched, is_whole) = folders(&home.path().join("a.png"), Some(home.path()));
        assert!(watched.is_empty() && !is_whole);
        let (watched, is_whole) = folders(&inside.join("a.png"), Some(home.path()));
        assert_eq!(watched, BTreeSet::from([inside.canonicalize().unwrap()]));
        assert!(is_whole);
        // One document, to whoever wrote it.
        let letter = inside.join("a.rtfd");
        std::fs::create_dir(&letter).unwrap();
        let (watched, _) = folders(&letter, Some(home.path()));
        assert!(watched.contains(&letter.canonicalize().unwrap()) && watched.len() == 2);
    }
}
