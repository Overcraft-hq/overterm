//! The tree without a view: which folders are open, what each holds, and the
//! rows that come of it. It never asks the disk; it says what it has to be
//! told ([`Tree::missing`], [`Tree::stale`]) and is told ([`Tree::listed`]).

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::disk::{Entry, Listing};

/// The deepest a file that is to be shown lies: what is deeper isn't a
/// checkout's.
const DEEPEST: usize = 64;
/// The trees whose open folders are remembered.
const REMEMBERED: usize = 50;

/// One line of the tree.
#[derive(Clone, Debug)]
pub struct Row {
    listing: Arc<Listing>,
    index: usize,
    pub depth: usize,
    pub is_open: bool,
}

impl PartialEq for Row {
    fn eq(&self, other: &Self) -> bool {
        (self.depth, self.is_open) == (other.depth, other.is_open)
            && self.listing.folder == other.listing.folder
            && self.entry() == other.entry()
    }
}

impl Row {
    pub fn entry(&self) -> &Entry {
        match &self.listing.entries {
            Ok(entries) => &entries[self.index],
            Err(_) => unreachable!("a row of a folder that wasn't read"),
        }
    }

    pub fn folder(&self) -> &Path {
        &self.listing.folder
    }

    pub fn path(&self) -> PathBuf {
        self.listing.folder.join(&self.entry().file)
    }

    fn is(&self, path: &Path) -> bool {
        path.file_name() == Some(&self.entry().file) && path.parent() == Some(self.folder())
    }
}

#[derive(Default)]
pub struct Tree {
    root: Option<PathBuf>,
    /// Those below a closed one too: they are open again with it.
    open: BTreeSet<PathBuf>,
    /// Of the trees that were left, the last one last.
    left: Vec<(PathBuf, BTreeSet<PathBuf>)>,
    listings: HashMap<PathBuf, Arc<Listing>>,
    /// Folders in view that have to be read again.
    stale: BTreeSet<PathBuf>,
    /// Those that were given out for it, until they are listed.
    reading: BTreeSet<PathBuf>,
    rows: Vec<Row>,
    selection: Option<PathBuf>,
    /// Selected as soon as the folders on the way to it are read.
    wanted: Option<PathBuf>,
}

impl Tree {
    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    pub fn rows(&self) -> &[Row] {
        &self.rows
    }

    /// Why there is nothing to show.
    pub fn failure(&self) -> Option<&str> {
        self.listings.get(self.root.as_ref()?)?.entries.as_ref().err().map(String::as_str)
    }

    /// Whether the root was read, however that went.
    pub fn is_read(&self) -> bool {
        self.root.as_ref().is_some_and(|it| self.listings.contains_key(it))
    }

    /// Why an open folder shows nothing.
    pub fn failure_of(&self, row: &Row) -> Option<&str> {
        let listing = row.is_open.then(|| self.listings.get(&row.path()))??;
        listing.entries.as_ref().err().map(String::as_str)
    }

    /// Another tree, open as it was left.
    pub fn set_root(&mut self, root: Option<PathBuf>) {
        if root == self.root {
            return;
        }
        let open = std::mem::take(&mut self.open);
        if let Some(before) = self.root.take() {
            self.left.push((before, open));
            let more = self.left.len().saturating_sub(REMEMBERED);
            self.left.drain(..more);
        }
        if let Some(at) = self.left.iter().position(|(it, _)| Some(it) == root.as_ref()) {
            self.open = self.left.remove(at).1;
        }
        self.root = root;
        self.listings.clear();
        self.stale.clear();
        self.reading.clear();
        (self.selection, self.wanted) = (None, None);
        self.rows.clear();
    }

    /// The folders whose rows are on screen, the root first.
    pub fn in_view(&self) -> impl Iterator<Item = PathBuf> {
        let open = self.rows.iter().filter(|it| it.is_open).map(Row::path);
        self.root.clone().into_iter().chain(open)
    }

    /// Folders in view that were never read.
    pub fn missing(&self) -> Vec<PathBuf> {
        self.in_view().filter(|it| !self.listings.contains_key(it)).collect()
    }

    /// Folders in view to be read again, each given once.
    pub fn stale(&mut self) -> Vec<PathBuf> {
        let stale = std::mem::take(&mut self.stale);
        let is_in_view = |it: &PathBuf| self.root.as_ref() == Some(it) || self.is_in_view(it);
        let (stale, closed): (Vec<_>, Vec<_>) = stale.into_iter().partition(is_in_view);
        self.forget(&closed);
        self.reading = stale.iter().cloned().collect();
        stale
    }

    /// What a closed folder held may be another by now: it is read as it
    /// opens.
    fn forget(&mut self, folders: &[PathBuf]) {
        for folder in folders {
            self.listings.remove(folder);
        }
    }

    /// Something in the folder may be another than what is known.
    pub fn changed(&mut self, folder: &Path) {
        if self.root.as_deref() == Some(folder) || self.is_in_view(folder) {
            self.stale.insert(folder.to_owned());
        } else {
            self.listings.remove(folder);
        }
    }

    pub fn all_changed(&mut self) {
        self.stale = self.in_view().filter(|it| self.listings.contains_key(it)).collect();
        self.listings.retain(|folder, _| self.stale.contains(folder));
    }

    fn is_in_view(&self, folder: &Path) -> bool {
        self.open.contains(folder) && self.rows.iter().any(|it| it.is_open && it.is(folder))
    }

    /// What a folder holds. Whether anything is drawn otherwise now.
    pub fn listed(&mut self, listing: Listing) -> bool {
        self.reading.remove(&listing.folder);
        if self.listings.get(&listing.folder).is_some_and(|it| **it == listing) {
            return self.find_wanted();
        }
        // Of another tree, or closed meanwhile.
        let is_root = self.root.as_ref() == Some(&listing.folder);
        if !is_root && !self.is_in_view(&listing.folder) {
            self.forget(&[listing.folder]);
            return false;
        }
        // An open folder that is gone would be open when it comes back.
        if let Ok(entries) = &listing.entries {
            let folders: HashSet<&OsStr> =
                entries.iter().filter(|it| it.is_folder).map(|it| it.file.as_os_str()).collect();
            let here = |it: &PathBuf| it.parent() == Some(&listing.folder);
            let is_gone = |it: &&PathBuf| {
                here(it) && it.file_name().is_none_or(|name| !folders.contains(name))
            };
            let gone: Vec<PathBuf> = self.open.iter().filter(is_gone).cloned().collect();
            self.open.retain(|it| !gone.iter().any(|gone| it.starts_with(gone)));
            self.listings.retain(|it, _| !gone.iter().any(|gone| it.starts_with(gone)));
        }
        let at = self.selected().map(|(at, _)| at);
        self.listings.insert(listing.folder.clone(), Arc::new(listing));
        let rebuilt = self.rebuild();
        // The selected one is gone: the one that came in its place.
        if let Some(at) = at.filter(|_| self.selected().is_none()) {
            self.select_at(at.min(self.rows.len().saturating_sub(1)));
        }
        self.find_wanted() || rebuilt
    }

    /// The rows anew; whether they are others.
    fn rebuild(&mut self) -> bool {
        let mut open: HashMap<&Path, HashSet<&OsStr>> = HashMap::new();
        for folder in &self.open {
            if let (Some(above), Some(name)) = (folder.parent(), folder.file_name()) {
                open.entry(above).or_default().insert(name);
            }
        }
        let mut rows = Vec::with_capacity(self.rows.len());
        // The listings on the way down, and how far each has come.
        let mut way: Vec<(Arc<Listing>, usize)> = Vec::new();
        way.extend(
            self.root.as_ref().and_then(|it| self.listings.get(it)).map(|it| (it.clone(), 0)),
        );
        while let Some((listing, index)) = way.last_mut() {
            let entry = listing.entries.as_ref().ok().and_then(|it| it.get(*index));
            let Some(entry) = entry else {
                way.pop();
                continue;
            };
            let opened = open.get(listing.folder.as_path());
            let is_open =
                entry.is_folder && opened.is_some_and(|it| it.contains(entry.file.as_os_str()));
            let below = is_open.then(|| listing.folder.join(&entry.file));
            let row = Row { listing: listing.clone(), index: *index, depth: 0, is_open };
            *index += 1;
            let depth = way.len() - 1;
            rows.push(Row { depth, ..row });
            if let Some(below) = below.and_then(|it| self.listings.get(&it)) {
                way.push((below.clone(), 0));
            }
        }
        let is_other = rows != self.rows;
        self.rows = rows;
        is_other
    }

    // Opening and closing.

    pub fn toggle(&mut self, folder: &Path) {
        if !self.open.remove(folder) {
            self.open.insert(folder.to_owned());
        }
        self.rebuild();
    }

    pub fn close_all(&mut self) {
        self.open.clear();
        self.rebuild();
        // What was in one of them is behind its folder now.
        let shown = |it: &PathBuf| self.rows.iter().any(|row| row.is(it));
        self.selection = self.selection.take().filter(shown);
    }

    // The selection.

    pub fn selection(&self) -> Option<&Path> {
        self.selection.as_deref()
    }

    pub fn select(&mut self, path: PathBuf) {
        (self.selection, self.wanted) = (Some(path), None);
    }

    /// The selected row and its place, if it is in view.
    pub fn selected(&self) -> Option<(usize, &Row)> {
        let selection = self.selection.as_deref()?;
        self.rows.iter().enumerate().find(|(_, it)| it.is(selection))
    }

    fn select_at(&mut self, at: usize) {
        if let Some(row) = self.rows.get(at) {
            self.select(row.path());
        }
    }

    /// The row so many further on; the first or the last when none is
    /// selected.
    pub fn step(&mut self, by: isize) {
        let last = self.rows.len().saturating_sub(1);
        let at = match self.selected() {
            Some((at, _)) => at.saturating_add_signed(by).min(last),
            None if by > 0 => 0,
            None => last,
        };
        self.select_at(at);
    }

    /// →: a closed folder opens; of an open one the first in it is selected.
    pub fn step_in(&mut self) {
        let Some((at, row)) = self.selected().filter(|(_, it)| it.entry().is_folder) else {
            return;
        };
        if !row.is_open {
            let folder = row.path();
            self.toggle(&folder);
        } else if self.rows.get(at + 1).is_some_and(|it| it.depth > row.depth) {
            self.select_at(at + 1);
        }
    }

    /// ←: an open folder closes; of anything else the folder is selected.
    pub fn step_out(&mut self) {
        let Some((at, row)) = self.selected() else { return };
        if row.is_open {
            let folder = row.path();
            self.toggle(&folder);
        } else if let Some(above) = self.rows[..at].iter().rposition(|it| it.depth < row.depth) {
            self.select_at(above);
        }
    }

    /// Opens the folders down to a file and selects it, as they are read.
    pub fn reveal(&mut self, path: &Path) -> bool {
        let below = self.root.as_ref().and_then(|root| path.strip_prefix(root).ok());
        self.wanted = below
            .filter(|it| (1..=DEEPEST).contains(&it.components().count()))
            .map(|_| path.to_owned());
        self.find_wanted()
    }

    /// Goes as far to what is wanted as what was read says.
    fn find_wanted(&mut self) -> bool {
        let (Some(root), Some(wanted)) = (self.root.clone(), self.wanted.clone()) else {
            return false;
        };
        let below = wanted.strip_prefix(&root).map(Path::to_owned).unwrap_or_default();
        let (mut folder, mut has_opened) = (root, false);
        for name in &below {
            let Some(listing) = self.listings.get(&folder) else {
                // It is read next, and this goes on.
                return has_opened && self.rebuild();
            };
            let entries = listing.entries.as_deref().unwrap_or_default();
            let Some(entry) = entries.iter().find(|it| it.file == name) else {
                // Not one that a tree shows, unless it came just now.
                if !self.stale.contains(&folder) && !self.reading.contains(&folder) {
                    self.wanted = None;
                }
                return has_opened && self.rebuild();
            };
            let (path, is_folder) = (folder.join(name), entry.is_folder);
            if path == wanted {
                if has_opened {
                    self.rebuild();
                }
                self.select(wanted);
                return true;
            }
            if !is_folder {
                self.wanted = None;
                return has_opened && self.rebuild();
            }
            has_opened |= self.open.insert(path.clone());
            folder = path;
        }
        false
    }
}
