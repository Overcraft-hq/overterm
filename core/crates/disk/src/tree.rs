//! What a walk found: a folder with the size of all that is under it.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::rules::Class;
use crate::shared::Shared;

/// Smaller than this is counted, and not kept by name.
pub const KEPT_FROM: u64 = 1 << 20;
/// So many files of a folder are kept by name, the largest.
pub const FILES_OF_A_FOLDER: usize = 30;

/// What a file or folder is, whatever its path: another one put in its place
/// has another identity. Unix's device and inode, Windows' volume and file
/// number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Identity {
    pub volume: u64,
    // In two halves: a `u128` would make every one of a million 32 bytes.
    file: [u64; 2],
}

impl Identity {
    pub const fn new(volume: u64, file: u128) -> Self {
        Self { volume, file: [(file >> 64) as u64, file as u64] }
    }

    pub const fn file(self) -> u128 {
        (self.file[0] as u128) << 64 | self.file[1] as u128
    }
}

/// A file large enough to be kept by name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    pub name: OsString,
    /// On the disk; nothing where another of its names was counted.
    pub size: u64,
    /// What it was then: a file put in its place since never goes for it.
    pub identity: Identity,
}

/// What is too small to be listed, in one figure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Smaller {
    pub count: u64,
    pub size: u64,
}

/// A folder and all that is under it. Only what is worth a row is kept: a home
/// folder holds millions of files, and a node for each would take a gigabyte.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Folder {
    pub name: OsString,
    /// Bytes on the disk, a file with several names once, a clone in full.
    pub size: u64,
    pub file_count: u64,
    /// Those of [`KEPT_FROM`] and more, the largest first.
    pub folders: Vec<Self>,
    /// Its own files of that size, the largest first.
    pub files: Vec<File>,
    pub smaller: Smaller,
    /// It couldn't be listed, or not to its end.
    pub is_unreadable: bool,
    /// So many folders under it couldn't be.
    pub unreadable_below: u64,
    /// Something under it wasn't looked at: the walk came to a bound.
    pub is_cut: bool,
    /// Another disk is mounted here: not looked into.
    pub is_other_volume: bool,
    pub identity: Option<Identity>,
    /// When the newest file under it was changed, in seconds since 1970.
    pub newest: Option<i64>,
    /// Of its size, what stays on the disk when it alone goes: files with a
    /// name elsewhere, blocks that clones elsewhere share.
    pub held: u64,
    /// `None`: no rule says.
    pub class: Option<Class>,
}

impl Folder {
    /// What removing this folder and nothing else gives back, at least.
    pub fn frees(&self) -> u64 {
        self.size.saturating_sub(self.held)
    }

    /// Its size is what was seen: there is more.
    pub fn is_at_least(&self) -> bool {
        self.is_cut || self.is_unreadable || self.unreadable_below > 0
    }

    fn child(&self, name: &OsStr) -> Option<usize> {
        self.folders.iter().position(|folder| folder.name == name)
    }
}

/// One walk of a folder.
#[derive(Debug, Clone, PartialEq)]
pub struct Scan {
    pub path: PathBuf,
    pub root: Folder,
    /// So many folders and files couldn't be read.
    pub unreadable: u64,
    /// It came to a bound: every figure is at least what it says.
    pub is_partial: bool,
    pub at: Timestamp,
    /// Folders left alone because looking into them makes the system ask the
    /// person: their photos, their mail, other apps' data.
    pub passed_over: Vec<PathBuf>,
    pub shared: Shared,
    /// What lies directly in it, every one, however small.
    pub top: Vec<(OsString, u64)>,
    /// So many files and folders are in the cloud and not on this disk. They
    /// were not fetched, and count for nothing.
    pub in_the_cloud: u64,
}

impl Scan {
    /// What a folder frees can be said: all of it was seen, and all that it
    /// shares.
    pub fn is_whole(&self) -> bool {
        !self.is_partial && self.shared.is_whole()
    }

    /// The folder's names from the root on, none for the root itself. `None`:
    /// it isn't under this scan.
    fn inside<'a>(&self, path: &'a Path) -> Option<impl Iterator<Item = &'a OsStr> + use<'a>> {
        path.strip_prefix(&self.path).ok().map(Path::iter)
    }

    pub fn folder(&self, path: &Path) -> Option<&Folder> {
        self.inside(path)?
            .try_fold(&self.root, |folder, name| folder.child(name).map(|at| &folder.folders[at]))
    }

    pub fn folder_mut(&mut self, path: &Path) -> Option<&mut Folder> {
        self.inside(path)?.try_fold(&mut self.root, |folder, name| {
            folder.child(name).map(|at| &mut folder.folders[at])
        })
    }

    /// The folders from the root towards `path`, as far as they were kept:
    /// the last is the one that holds it. None when it isn't under this scan.
    pub(crate) fn along(&mut self, path: &Path, mut each: impl FnMut(&mut Folder)) {
        let Some(names) = self.inside(path) else { return };
        let mut folder = &mut self.root;
        each(folder);
        for name in names {
            let Some(at) = folder.child(name) else { return };
            folder = &mut folder.folders[at];
            each(folder);
        }
    }

    /// Every kept folder with its path, each before what is in it.
    pub fn each(&self, mut of: impl FnMut(&Path, &Folder)) {
        let mut path = self.path.clone();
        each(&self.root, &mut path, &mut of);
    }

    /// The same, to change them.
    pub fn each_mut(&mut self, mut of: impl FnMut(&Path, &mut Folder)) {
        let mut path = self.path.clone();
        each_mut(&mut self.root, &mut path, &mut of);
    }

    /// Takes out what is gone from the disk, its size off every folder above
    /// it. `false`: this scan never knew it.
    pub fn remove(&mut self, path: &Path) -> bool {
        let (Some(name), Some(parent)) = (path.file_name(), path.parent()) else { return false };
        let Some(folder) = self.folder_mut(parent) else { return false };
        let (size, held, count) = if let Some(at) = folder.child(name) {
            let gone = folder.folders.remove(at);
            (gone.size, gone.held, gone.file_count)
        } else if let Some(at) = folder.files.iter().position(|file| file.name == name) {
            (folder.files.remove(at).size, 0, 1)
        } else {
            return false;
        };
        self.along(parent, |folder| {
            folder.size = folder.size.saturating_sub(size);
            folder.held = folder.held.saturating_sub(held);
            folder.file_count = folder.file_count.saturating_sub(count);
        });
        if parent == self.path {
            self.top.retain(|(top, _)| top != name);
        }
        true
    }
}

fn each(folder: &Folder, path: &mut PathBuf, of: &mut impl FnMut(&Path, &Folder)) {
    of(path, folder);
    for child in &folder.folders {
        path.push(&child.name);
        each(child, path, of);
        path.pop();
    }
}

fn each_mut(folder: &mut Folder, path: &mut PathBuf, of: &mut impl FnMut(&Path, &mut Folder)) {
    of(path, folder);
    for child in &mut folder.folders {
        path.push(&child.name);
        each_mut(child, path, of);
        path.pop();
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn folder(name: &str, size: u64, folders: Vec<Folder>) -> Folder {
        Folder { name: name.into(), size, file_count: 1, folders, ..Folder::default() }
    }

    pub(crate) fn scan(path: &str, root: Folder) -> Scan {
        Scan {
            path: path.into(),
            root,
            unreadable: 0,
            is_partial: false,
            at: Timestamp::UNIX_EPOCH,
            passed_over: Vec::new(),
            shared: Shared::default(),
            top: Vec::new(),
            in_the_cloud: 0,
        }
    }

    #[test]
    fn what_is_gone_is_off_every_folder_above_it() {
        let deep = folder("deep", 30, vec![]);
        let big = folder("big", 50, vec![deep]);
        let mut scan = scan("/w", folder("w", 100, vec![big, folder("mid", 20, vec![])]));
        scan.top = vec![("big".into(), 50), ("mid".into(), 20)];
        assert_eq!(scan.folder(Path::new("/w/big/deep")).unwrap().size, 30);
        assert!(scan.folder(Path::new("/w/bigger")).is_none());
        assert!(scan.folder(Path::new("/other")).is_none());
        assert!(scan.remove(Path::new("/w/big/deep")));
        assert_eq!((scan.root.size, scan.root.folders[0].size), (70, 20));
        assert!(!scan.remove(Path::new("/w/big/deep")), "it is gone");
        assert!(scan.remove(Path::new("/w/mid")));
        assert_eq!(scan.top, [("big".into(), 50)]);
        assert!(!scan.remove(Path::new("/w")), "never the root itself");
    }

    #[test]
    fn an_identity_keeps_all_of_a_long_number() {
        let long = u128::MAX - 5;
        assert_eq!(Identity::new(3, long).file(), long);
        assert_ne!(Identity::new(3, 7), Identity::new(4, 7));
        assert_eq!(size_of::<Identity>(), 24);
    }
}
