//! What a folder shares with something else, and what goes when it does.
//!
//! - A file with several names is one file: its bytes count at the first name
//!   that was seen, and go only when all its names do.
//! - A clone (APFS, Btrfs, XFS) has a size of its own and shares its blocks:
//!   each counts in full, and what they share goes only with the last of them.
//!
//! Where a system doesn't tell all of it, less is promised, never more.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::tree::{Identity, Scan};

/// More shared files than this aren't kept, and then what a folder frees
/// isn't said.
const MOST: usize = 200_000;

/// A file with several names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Links {
    pub size: u64,
    /// How many names it has, seen or not.
    pub names: u64,
    /// The folder of the name that was seen first: its size counts there.
    pub first: Arc<Path>,
    /// The folders of the others that were seen.
    pub others: Vec<Arc<Path>>,
}

impl Links {
    fn folders(&self) -> impl Iterator<Item = &Arc<Path>> {
        std::iter::once(&self.first).chain(&self.others)
    }

    /// Every name it has was seen.
    fn is_all_seen(&self) -> bool {
        self.others.len() as u64 + 1 >= self.names
    }
}

/// One of a family of clones.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    pub folder: Arc<Path>,
    /// All of it, shared or not.
    pub size: u64,
    /// What removing this one alone frees.
    pub own: u64,
    /// It shares every block it has.
    pub is_whole: bool,
}

/// Clones of one file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Family {
    /// How many there are on the disk; `None` where the system doesn't say.
    pub count: Option<u64>,
    pub members: Vec<Member>,
}

impl Family {
    /// What all of it shares and frees once: only when every one was seen and
    /// none was changed since. One that was is a family of its own and still
    /// shares blocks with these.
    fn released(&self) -> Option<u64> {
        let count = self.count?;
        let is_whole = count > 1
            && self.members.len() as u64 >= count
            && self.members.iter().all(|member| member.is_whole);
        is_whole.then(|| self.members.iter().map(Member::held).min()).flatten()
    }
}

impl Member {
    fn held(&self) -> u64 {
        self.size.saturating_sub(self.own)
    }
}

/// All that a walk saw shared.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Shared {
    links: HashMap<Identity, Links>,
    families: HashMap<u64, Family>,
    is_cut: bool,
    /// The disk shares blocks and doesn't say which.
    is_unknown: bool,
}

impl Shared {
    /// It holds all that is shared: what a folder frees can be said.
    pub fn is_whole(&self) -> bool {
        !self.is_cut && !self.is_unknown
    }

    pub fn is_empty(&self) -> bool {
        self.links.is_empty() && self.families.is_empty()
    }

    pub(crate) fn unknown(&mut self) {
        self.is_unknown = true;
    }

    fn has_room(&mut self) -> bool {
        let has_room = self.links.len() + self.families.len() < MOST;
        self.is_cut |= !has_room;
        has_room
    }

    /// One name of a file that has `names`. The first that is seen is where
    /// its size counts.
    pub fn link(&mut self, file: Identity, size: u64, names: u64, folder: &Arc<Path>) {
        if let Some(known) = self.links.get_mut(&file) {
            known.others.push(folder.clone());
        } else if self.has_room() {
            let links = Links { size, names, first: folder.clone(), others: Vec::new() };
            self.links.insert(file, links);
        }
    }

    pub fn clone_of(&mut self, family: u64, count: Option<u64>, member: Member) {
        if let Some(known) = self.families.get_mut(&family) {
            known.members.push(member);
            known.count = known.count.max(count);
        } else if self.has_room() {
            self.families.insert(family, Family { count, members: vec![member] });
        }
    }

    /// Of the size of these folders, what stays when they go together: they
    /// are one here, never one and one.
    pub fn held(&self, folders: &[PathBuf]) -> u64 {
        // A folder holds many of them, and asking a path takes longest.
        let mut known: HashMap<*const Path, bool> = HashMap::new();
        let mut is_inside = |folder: &Arc<Path>| {
            *known
                .entry(Arc::as_ptr(folder))
                .or_insert_with(|| folders.iter().any(|root| folder.starts_with(root)))
        };
        let mut held = 0;
        for links in self.links.values() {
            if is_inside(&links.first)
                && !(links.is_all_seen() && links.others.iter().all(&mut is_inside))
            {
                held += links.size;
            }
        }
        for family in self.families.values() {
            let here: u64 = (family.members.iter())
                .filter(|member| is_inside(&member.folder))
                .map(Member::held)
                .sum();
            let is_all = here > 0 && family.members.iter().all(|member| is_inside(&member.folder));
            let released = family.released().filter(|_| is_all).unwrap_or(0);
            held += here - released.min(here);
        }
        held
    }

    /// What these folders, `size` together, free when they go together.
    pub fn frees(&self, folders: &[PathBuf], size: u64) -> u64 {
        size.saturating_sub(self.held(folders))
    }
}

/// Says of every folder of the scan what it holds back: the same answer as
/// [`Shared::held`] gives for each one alone, in one pass.
pub(crate) fn annotate(scan: &mut Scan) {
    if scan.shared.is_empty() {
        return;
    }
    // By folder first: a store's thousands of files lie in few of them.
    let mut by_folder: HashMap<Arc<Path>, i64> = HashMap::new();
    let mut by_common: HashMap<PathBuf, i64> = HashMap::new();
    for links in scan.shared.links.values() {
        *by_folder.entry(links.first.clone()).or_default() += signed(links.size);
        if links.is_all_seen() {
            *by_common.entry(common(links.folders())).or_default() -= signed(links.size);
        }
    }
    for family in scan.shared.families.values() {
        for member in &family.members {
            *by_folder.entry(member.folder.clone()).or_default() += signed(member.held());
        }
        if let Some(released) = family.released() {
            let common = common(family.members.iter().map(|member| &member.folder));
            *by_common.entry(common).or_default() -= signed(released);
        }
    }
    // Held in a folder and in all those above it, up to the first that has
    // all of it.
    let mut held: HashMap<PathBuf, i64> = HashMap::new();
    let mut path = scan.path.clone();
    let parts = by_folder.iter().map(|(folder, bytes)| (&**folder, *bytes));
    for (folder, bytes) in parts.chain(by_common.iter().map(|(folder, bytes)| (&**folder, *bytes)))
    {
        path.clone_from(&scan.path);
        let mut is_root = true;
        scan.along(folder, |each| {
            if !std::mem::take(&mut is_root) {
                path.push(&each.name);
            }
            if let Some(known) = held.get_mut(&path) {
                *known += bytes;
            } else {
                held.insert(path.clone(), bytes);
            }
        });
    }
    scan.each_mut(|path, folder| {
        let held = held.get(path).copied().unwrap_or(0);
        folder.held = u64::try_from(held).unwrap_or(0).min(folder.size);
    });
}

fn signed(bytes: u64) -> i64 {
    i64::try_from(bytes).unwrap_or(i64::MAX)
}

/// The deepest folder that all of them are in.
fn common<'a>(folders: impl IntoIterator<Item = &'a Arc<Path>>) -> PathBuf {
    let distinct: HashSet<&Path> = folders.into_iter().map(|folder| &**folder).collect();
    let mut folders = distinct.into_iter();
    let mut common = folders.next().unwrap_or(Path::new("")).to_owned();
    for folder in folders {
        while !folder.starts_with(&common) && common.pop() {}
    }
    common
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tree::Folder;
    use crate::tree::tests::{folder, scan};

    fn at(path: &str) -> Arc<Path> {
        Path::new(path).into()
    }

    fn paths(paths: &[&str]) -> Vec<PathBuf> {
        paths.iter().map(PathBuf::from).collect()
    }

    fn file(number: u128) -> Identity {
        Identity::new(1, number)
    }

    /// `/w` with `a`, `b` and `b/deep`.
    fn tree(shared: Shared) -> Scan {
        let b = folder("b", 500, vec![folder("deep", 200, vec![])]);
        let mut scan = scan("/w", folder("w", 1_000, vec![folder("a", 500, vec![]), b]));
        scan.shared = shared;
        scan
    }

    /// Annotated, every folder says what the question for it alone does.
    fn check(shared: Shared) -> Vec<(String, u64)> {
        let mut scan = tree(shared);
        annotate(&mut scan);
        let mut held = Vec::new();
        scan.each(|path, folder: &Folder| {
            assert_eq!(folder.held, scan.shared.held(&[path.to_owned()]).min(folder.size));
            held.push((path.display().to_string(), folder.held));
        });
        held
    }

    #[test]
    fn a_file_with_a_name_elsewhere_stays() {
        let mut shared = Shared::default();
        // Both names under /w, one outside, one seen of two.
        shared.link(file(1), 100, 2, &at("/w/a"));
        shared.link(file(1), 100, 2, &at("/w/b/deep"));
        shared.link(file(2), 30, 2, &at("/w/b/deep"));
        assert_eq!(shared.held(&paths(&["/w"])), 30);
        assert_eq!(shared.held(&paths(&["/w/a"])), 100);
        assert_eq!(shared.held(&paths(&["/w/b"])), 30, "it counts at its first name, in a");
        assert_eq!(shared.held(&paths(&["/w/a", "/w/b"])), 30, "both go: it goes");
        assert_eq!(shared.held(&paths(&["/w/a/x"])), 0);
        let held = check(shared);
        assert_eq!(held.iter().map(|(_, held)| *held).collect::<Vec<_>>(), [30, 100, 30, 30]);
    }

    #[test]
    fn clones_free_what_they_share_only_together() {
        let member =
            |folder: &str, own, is_whole| Member { folder: at(folder), size: 100, own, is_whole };
        let mut shared = Shared::default();
        shared.clone_of(7, Some(2), member("/w/a", 0, true));
        shared.clone_of(7, Some(2), member("/w/b", 0, true));
        assert_eq!(shared.held(&paths(&["/w/a"])), 100, "the other one keeps all of it");
        assert_eq!(shared.held(&paths(&["/w"])), 100, "200 counted, 100 on the disk");
        check(shared.clone());
        // A third that was never seen.
        shared.clone_of(7, Some(3), member("/w/b", 0, true));
        shared.families.get_mut(&7).unwrap().members.pop();
        assert_eq!(shared.held(&paths(&["/w"])), 200);

        let mut changed = Shared::default();
        changed.clone_of(8, Some(2), member("/w/a", 40, false));
        changed.clone_of(8, Some(2), member("/w/b", 40, true));
        assert_eq!(changed.held(&paths(&["/w"])), 120, "one changed since: only what is its own");
        check(changed);

        let mut uncounted = Shared::default();
        uncounted.clone_of(9, None, member("/w/a", 10, true));
        assert_eq!(uncounted.held(&paths(&["/w"])), 90);
        check(uncounted);
    }

    #[test]
    fn past_its_bound_nothing_is_said() {
        let mut shared = Shared::default();
        let folder = at("/w/a");
        for number in 0..MOST as u128 {
            shared.link(file(number), 1, 2, &folder);
        }
        assert!(shared.is_whole());
        shared.link(file(0), 1, 2, &folder);
        assert!(shared.is_whole(), "one it knows");
        shared.link(file(u128::MAX), 1, 2, &folder);
        assert!(!shared.is_whole());
        let mut unknown = Shared::default();
        unknown.unknown();
        assert!(!unknown.is_whole());
    }

    #[test]
    fn the_folder_that_has_them_all() {
        let folders = ["/w/a/b", "/w/a/c/d", "/w/a"].map(at);
        assert_eq!(common(&folders), Path::new("/w/a"));
        assert_eq!(common(&["/w/ab", "/w/a"].map(at)), Path::new("/w"));
        assert_eq!(common(&["/x", "/w/a"].map(at)), Path::new("/"));
    }
}
