//! What changed in a folder since it was scanned before.
//!
//! Written down is only what lies in a checkout that Overterm knows, as sizes
//! by path from the scanned folder on; other folders' scans last as long as the
//! run. The file is called by a number made of the folder's path, not by it.

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use jiff::{SignedDuration, Timestamp};
use serde_json::{Value, json};

use crate::files;
use crate::tree::{Folder, Scan};

/// A smaller change is noise: caches and logs move as much in a day.
pub const THRESHOLD: u64 = 100 << 20;
/// So long a scan and a checkpoint are kept.
pub const KEPT_FOR: SignedDuration = SignedDuration::from_hours(90 * 24);
/// Compared with one of at least this age where there is one: two scans a
/// minute apart still say what grew this week.
pub(crate) const COMPARED_FROM: SignedDuration = SignedDuration::from_hours(20);
/// So many scans of a folder are kept.
const MOST: usize = 8;
/// What lies deeper shows as a change of the folder above.
const DEPTH: usize = 5;

/// The folders' sizes of one scan.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Snapshot {
    pub at: Timestamp,
    /// By path from the scan's folder on, with `/`; it itself is empty.
    sizes: BTreeMap<String, u64>,
}

fn below(path: &str, folder: &Folder) -> String {
    let name = folder.name.to_string_lossy();
    if path.is_empty() { name.into_owned() } else { format!("{path}/{name}") }
}

impl Snapshot {
    pub fn of(scan: &Scan) -> Self {
        fn visit(folder: &Folder, path: String, depth: usize, sizes: &mut BTreeMap<String, u64>) {
            if depth < DEPTH {
                for child in &folder.folders {
                    visit(child, below(&path, child), depth + 1, sizes);
                }
            }
            sizes.insert(path, folder.size);
        }
        let mut sizes = BTreeMap::new();
        visit(&scan.root, String::new(), 0, &mut sizes);
        Self { at: scan.at, sizes }
    }

    /// How much a folder changed since. `path`: from the scan's own folder on.
    /// `None`: it isn't in here, new or too small then or too deep.
    pub fn change(&self, path: &Path, size: u64) -> Option<i64> {
        let names: Vec<_> = path.iter().map(|name| name.to_string_lossy()).collect();
        self.sizes.get(&names.join("/")).map(|before| delta(size, *before))
    }

    fn json(&self) -> Value {
        json!({"date": files::time(self.at), "sizes": self.sizes})
    }

    fn read(json: &Value) -> Option<Self> {
        let sizes = json.get("sizes")?.as_object()?.iter();
        Some(Self {
            at: files::time_of(json.get("date")?)?,
            sizes: sizes
                .map(|(path, size)| Some((path.clone(), size.as_u64()?)))
                .collect::<Option<_>>()?,
        })
    }
}

/// A folder that grew or shrank.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub path: PathBuf,
    pub size: u64,
    pub delta: i64,
    /// It wasn't there, or was too small to be kept.
    pub is_new: bool,
}

fn delta(now: u64, before: u64) -> i64 {
    now.cast_signed().saturating_sub(before.cast_signed())
}

/// The folders that moved by [`THRESHOLD`] or more, where it was: a folder of
/// which one other folder explains most isn't named, or `Library +5 GB` would
/// stand before `Library/Containers/Docker +4.8 GB`. The largest growth first.
///
/// Nothing for a scan that didn't see all: what it missed would read as gone.
pub fn changes(scan: &Scan, since: &Snapshot) -> Vec<Change> {
    struct Visit<'a> {
        top: &'a Path,
        since: &'a Snapshot,
        changes: Vec<Change>,
    }
    impl Visit<'_> {
        /// How much it moved, and whether that is news of its own.
        fn folder(
            &mut self,
            folder: &Folder,
            path: String,
            depth: usize,
            is_in_new: bool,
        ) -> (i64, bool) {
            let before = self.since.sizes.get(&path);
            let is_new = before.is_none();
            let moved = delta(folder.size, before.copied().unwrap_or(0));
            // A new folder in a new folder is the same news twice.
            let is_known = is_new && is_in_new;
            let mut is_explained = false;
            if depth < DEPTH {
                for child in &folder.folders {
                    // The scan's own folder isn't one that is new.
                    let is_in_new = is_new && depth > 0;
                    let (theirs, is_news) =
                        self.folder(child, below(&path, child), depth + 1, is_in_new);
                    let (part, all) = (theirs.unsigned_abs(), moved.unsigned_abs());
                    is_explained |= is_news
                        && theirs.signum() == moved.signum()
                        && u128::from(part) * 5 >= u128::from(all) * 4;
                }
            }
            let is_told = depth > 0 && !is_explained && !is_known;
            if is_told && moved.unsigned_abs() >= THRESHOLD {
                let path = self.top.join(&path);
                self.changes.push(Change { path, size: folder.size, delta: moved, is_new });
            }
            (moved, !is_known)
        }
    }
    if scan.is_partial {
        return Vec::new();
    }
    let mut visit = Visit { top: &scan.path, since, changes: Vec::new() };
    visit.folder(&scan.root, String::new(), 0, false);
    visit.changes.sort_by_key(|change| std::cmp::Reverse(change.delta));
    visit.changes
}

/// Of `list`, the oldest first, the one that is compared with: the newest that
/// is a day old, else the oldest.
pub(crate) fn baseline<T>(list: &[T], at: impl Fn(&T) -> Timestamp, now: Timestamp) -> Option<&T> {
    list.iter().rfind(|one| now.duration_since(at(one)) >= COMPARED_FROM).or(list.first())
}

/// One folder's scans, the oldest first.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct History {
    snapshots: Vec<Snapshot>,
}

impl History {
    pub fn baseline(&self, now: Timestamp) -> Option<&Snapshot> {
        baseline(&self.snapshots, |one| one.at, now)
    }

    /// What changed since the scan that this one is compared with; and this one
    /// is kept for the next. `None`: it didn't see all, or it is the first.
    pub fn compare(&mut self, scan: &Scan) -> Option<(Snapshot, Vec<Change>)> {
        // Shown again, it isn't compared with itself.
        self.snapshots.retain(|one| one.at != scan.at);
        let before = self.baseline(scan.at).filter(|_| !scan.is_partial).cloned();
        self.add(scan);
        before.map(|before| {
            let changes = changes(scan, &before);
            (before, changes)
        })
    }

    /// A scan that didn't see all is no measure for the next one.
    pub fn add(&mut self, scan: &Scan) {
        if !scan.is_partial {
            self.snapshots.push(Snapshot::of(scan));
            self.snapshots.sort_by_key(|one| one.at);
            self.snapshots.drain(..self.snapshots.len().saturating_sub(MOST));
        }
    }

    pub fn load(folder: &Path, scanned: &Path, now: Timestamp) -> Self {
        let mut snapshots = files::list(&file(folder, scanned), Snapshot::read);
        snapshots.retain(|one| now.duration_since(one.at) <= KEPT_FOR);
        snapshots.sort_by_key(|one| one.at);
        Self { snapshots }
    }

    pub fn save(&self, folder: &Path, scanned: &Path) -> io::Result<()> {
        let list = self.snapshots.iter().map(Snapshot::json).collect();
        files::write(&file(folder, scanned), list)
    }
}

const PREFIX: &str = "bigfiles-";
const ENDING: &str = ".json";

/// The file of the folder that was scanned: FNV-1a of its path.
fn file(folder: &Path, scanned: &Path) -> PathBuf {
    let hash = scanned
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x100_0000_01b3)
        });
    folder.join(format!("{PREFIX}{hash:x}{ENDING}"))
}

/// Takes away the files of folders that weren't scanned for long, or `all`
/// where the person wants none kept. Says how many went.
pub fn sweep(folder: &Path, all: bool, now: SystemTime) -> usize {
    let Ok(entries) = std::fs::read_dir(folder) else { return 0 };
    let mut gone = 0;
    for entry in entries.flatten() {
        let name = entry.file_name();
        let is_own = name.to_str().is_some_and(|name| {
            let number = name.strip_prefix(PREFIX).and_then(|rest| rest.strip_suffix(ENDING));
            number.is_some_and(|number| u64::from_str_radix(number, 16).is_ok())
        });
        let Some(found) = entry.metadata().ok().filter(|found| is_own && found.is_file()) else {
            continue;
        };
        let age = found.modified().ok().and_then(|at| now.duration_since(at).ok());
        let is_old = age.is_some_and(|age| age > KEPT_FOR.unsigned_abs());
        if (all || is_old) && std::fs::remove_file(entry.path()).is_ok() {
            gone += 1;
        }
    }
    gone
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::tree::tests::{folder, scan};

    const G: u64 = 1 << 30;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn before(sizes: &[(&str, u64)]) -> Snapshot {
        let sizes = sizes.iter().map(|&(path, size)| (path.to_owned(), size)).collect();
        Snapshot { at: Timestamp::UNIX_EPOCH, sizes }
    }

    fn said(changes: &[Change]) -> Vec<(String, i64, bool)> {
        let said = |change: &Change| {
            let path = change.path.to_str().unwrap().replace('\\', "/");
            (path, change.delta, change.is_new)
        };
        changes.iter().map(said).collect()
    }

    #[test]
    fn the_folder_that_grew_is_named_where_it_grew() {
        let docker = folder("Docker", 11 * G, vec![]);
        let library = folder("Library", 15 * G, vec![folder("Containers", 12 * G, vec![docker])]);
        let logs = folder("logs", G, vec![]);
        let new = folder("new", 2 * G, vec![folder("inside", 2 * G, vec![])]);
        let now = scan("/h", folder("h", 20 * G, vec![library, logs, new]));
        let then = before(&[
            ("", 13 * G),
            ("Library", 10 * G),
            ("Library/Containers", 7 * G + G / 2),
            ("Library/Containers/Docker", 6 * G + G / 2),
            ("logs", 3 * G),
        ]);
        let g = G.cast_signed();
        assert_eq!(
            said(&changes(&now, &then)),
            [
                ("/h/Library/Containers/Docker".to_owned(), 4 * g + g / 2, false),
                ("/h/new".to_owned(), 2 * g, true),
                ("/h/logs".to_owned(), -2 * g, false),
            ]
        );
    }

    #[test]
    fn a_new_folder_in_a_new_folder_is_told_once() {
        let children = vec![folder("a", G, vec![]), folder("b", G, vec![])];
        let now = scan("/h", folder("h", 2 * G, vec![folder("new", 2 * G, children)]));
        let changes = changes(&now, &before(&[("", 0)]));
        assert_eq!(said(&changes), [("/h/new".to_owned(), 2 * G.cast_signed(), true)]);
    }

    #[test]
    fn a_small_change_and_one_of_a_scan_cut_short_arent_told() {
        let mut now = scan("/h", folder("h", 2 * G, vec![folder("a", THRESHOLD - 1, vec![])]));
        assert!(changes(&now, &before(&[])).is_empty());
        now.root.folders[0].size = THRESHOLD;
        assert_eq!(changes(&now, &before(&[])).len(), 1);
        now.is_partial = true;
        assert!(changes(&now, &before(&[])).is_empty());
    }

    #[test]
    fn scans_are_kept_by_folder_and_the_last_few() {
        let kept = tempfile::tempdir().unwrap();
        let mut one = scan("/w/shop", folder("shop", 7, vec![folder("çöp", 5, vec![])]));
        let mut history = History::default();
        for day in 1..=20 {
            one.at = at(&format!("2026-12-{day:02}T10:00:00Z"));
            history.add(&one);
        }
        one.is_partial = true;
        history.add(&one);
        assert_eq!(history.snapshots.len(), MOST);
        history.save(kept.path(), &one.path).unwrap();
        let load = |path: &str, now| History::load(kept.path(), Path::new(path), at(now));
        let loaded = load("/w/shop", "2026-12-21T10:00:00Z");
        assert_eq!(loaded, history);
        let baseline = |now| loaded.baseline(at(now)).unwrap().at;
        assert_eq!(baseline("2026-12-20T11:00:00Z"), at("2026-12-19T10:00:00Z"));
        assert_eq!(baseline("2026-12-21T11:00:00Z"), at("2026-12-20T10:00:00Z"));
        assert_eq!(baseline("2026-12-13T11:00:00Z"), at("2026-12-13T10:00:00Z"));
        assert_eq!(load("/w/other", "2026-12-21T10:00:00Z"), History::default());
        assert_eq!(load("/w/shop", "2027-03-16T11:00:00Z").snapshots.len(), 4);
        // The person's own path isn't in the name.
        let name = file(Path::new(""), Path::new("/w/shop"));
        assert!(!name.to_str().unwrap().contains("shop"));
    }

    #[test]
    fn a_scan_is_compared_with_the_one_before_and_kept_for_the_next() {
        let mut history = History::default();
        let mut one = scan("/w", folder("w", G, vec![folder("a", G, vec![])]));
        one.at = at("2026-12-20T10:00:00Z");
        assert_eq!(history.compare(&one), None, "the first");
        assert_eq!(history.compare(&one), None, "the same again");
        one.at = at("2026-12-20T11:00:00Z");
        one.root.folders[0].size = 2 * G;
        let (before, changes) = history.compare(&one).unwrap();
        assert_eq!((before.at, changes.len()), (at("2026-12-20T10:00:00Z"), 1));
        assert_eq!(before.change(Path::new("a"), 3), Some(3 - G.cast_signed()));
        assert_eq!(before.change(Path::new("a/b"), 3), None);
        one.is_partial = true;
        one.at = at("2026-12-20T12:00:00Z");
        assert_eq!((history.compare(&one), history.snapshots.len()), (None, 2));
    }

    #[test]
    fn only_its_own_files_go() {
        let kept = tempfile::tempdir().unwrap();
        for path in ["/a", "/b"] {
            History::default().save(kept.path(), Path::new(path)).unwrap();
        }
        for name in ["other.json", "bigfiles-notes.json", "checkpoints.json"] {
            std::fs::write(kept.path().join(name), "[]").unwrap();
        }
        let now = SystemTime::now();
        assert_eq!(sweep(kept.path(), false, now), 0);
        let later = now + Duration::from_secs(91 * 86_400);
        let old = file(kept.path(), Path::new("/a"));
        std::fs::File::options().append(true).open(old).unwrap().set_modified(later).unwrap();
        assert_eq!(sweep(kept.path(), false, later), 1);
        assert_eq!(sweep(kept.path(), true, now), 1);
        assert_eq!(std::fs::read_dir(kept.path()).unwrap().count(), 3);
    }
}
