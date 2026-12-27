//! A made-up disk, for the calculations' tests.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use crate::space::{Space, Volume};
use crate::system::{Entry, Files, Kind, Look, Reader, Sharing, Trouble};
use crate::tree::Identity;

pub const MB: u64 = 1_000_000;
pub const GB: u64 = 1_000_000_000;

#[derive(Debug, Clone)]
pub struct Node {
    pub look: Look,
    /// A clone's family.
    pub sharing: Option<Sharing>,
    pub trouble: Option<Trouble>,
    pub is_mount: bool,
}

/// A path of this computer's kind for one that is written as `/w/shop`: on
/// Windows only one with a drive is whole.
pub fn at(path: &str) -> PathBuf {
    if cfg!(windows) { format!("C:{path}").into() } else { path.into() }
}

/// The drive, on Windows, and the rest.
fn apart(path: &Path) -> (&str, &Path) {
    let rest = path.to_str().filter(|_| cfg!(windows)).and_then(|path| path.strip_prefix("C:"));
    rest.map_or(("", path), |rest| ("C:", Path::new(rest)))
}

fn at_drive(drive: &str, path: &Path) -> PathBuf {
    if drive.is_empty() { path.to_owned() } else { format!("{drive}{}", path.display()).into() }
}

/// What lies where. Folders on the way to something are made with it. It has one
/// drive, and takes a path without it for the same.
#[derive(Debug, Default)]
pub struct Disk {
    nodes: Mutex<BTreeMap<PathBuf, Node>>,
    next: Mutex<u128>,
    hides_names: bool,
    shares_silently: bool,
    /// The room on each disk.
    space: Mutex<BTreeMap<u64, Space>>,
    /// Other names of folders, each with where it leads.
    ways: Mutex<Vec<(PathBuf, PathBuf)>>,
    /// Every folder that was listed, in order.
    pub listed: Mutex<Vec<PathBuf>>,
    /// Every path whose disk was asked about, in order.
    pub asked: Mutex<Vec<PathBuf>>,
}

fn lock<T>(what: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    what.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Disk {
    /// One whose listings don't say how many names a file has, as on Windows.
    pub fn hiding_names(hides_names: bool) -> Self {
        Self { hides_names, ..Self::default() }
    }

    /// One that shares blocks and doesn't say which.
    pub fn sharing_silently() -> Self {
        Self { shares_silently: true, ..Self::default() }
    }

    fn node(&self, kind: Kind, size: u64, volume: u64) -> Node {
        let mut next = lock(&self.next);
        *next += 1;
        let look = Look {
            kind,
            identity: Identity::new(volume, *next),
            size,
            names: Some(1),
            changed: 1_000,
            is_in_the_cloud: false,
        };
        Node { look, sharing: None, trouble: None, is_mount: false }
    }

    /// Another name for the folder at `to`, as a link is or a short name.
    pub fn way(&self, from: &str, to: &str) -> &Self {
        lock(&self.ways).push((from.into(), to.into()));
        self
    }

    /// Where a path leads, without the drive.
    fn led(&self, path: &Path) -> PathBuf {
        let path = apart(path).1;
        let ways = lock(&self.ways);
        let led = |(from, to): &(PathBuf, PathBuf)| {
            let rest = path.strip_prefix(from).ok()?;
            Some(to.join(rest).components().collect())
        };
        ways.iter().find_map(led).unwrap_or_else(|| path.to_owned())
    }

    fn put(&self, path: &Path, node: Node) {
        let path = &*self.led(path);
        let volume = node.look.identity.volume;
        lock(&self.nodes).insert(path.to_owned(), node);
        for parent in path.ancestors().skip(1) {
            if !lock(&self.nodes).contains_key(parent) {
                let folder = self.node(Kind::Folder, 0, volume);
                lock(&self.nodes).insert(parent.to_owned(), folder);
            }
        }
    }

    pub fn file(&self, path: &str, size: u64) -> &Self {
        self.put(Path::new(path), self.node(Kind::File, size, 1));
        self
    }

    pub fn folder(&self, path: &str) -> &Self {
        self.put(Path::new(path), self.node(Kind::Folder, 0, 1));
        self
    }

    pub fn link(&self, path: &str) -> &Self {
        self.put(Path::new(path), self.node(Kind::Link, 0, 1));
        self
    }

    /// Changes what is there.
    pub fn with(&self, path: &str, change: impl FnOnce(&mut Node)) -> &Self {
        change(lock(&self.nodes).get_mut(&self.led(Path::new(path))).unwrap());
        self
    }

    /// The same file under all these names, and under `more` that nobody sees.
    pub fn names(&self, paths: &[&str], size: u64, more: u64) -> &Self {
        let mut node = self.node(Kind::File, size, 1);
        node.look.names = Some(paths.len() as u64 + more);
        for path in paths {
            self.put(Path::new(path), node.clone());
        }
        self
    }

    /// Another file that shares all its blocks with these.
    pub fn clones(&self, paths: &[&str], size: u64, more: u64) -> &Self {
        let family = lock(&self.next).cast_signed().cast_unsigned() as u64 + 1_000_000;
        let count = Some(paths.len() as u64 + more);
        for path in paths {
            let mut node = self.node(Kind::File, size, 1);
            node.sharing = Some(Sharing { family, count, own: 0, is_whole: true });
            self.put(Path::new(path), node);
        }
        self
    }

    pub fn remove(&self, path: &Path) {
        let path = self.led(path);
        lock(&self.nodes).retain(|one, _| !one.starts_with(&path));
    }

    pub fn set_space(&self, volume: u64, available: u64) {
        let space = Space { available, total: 500 * GB, plain: None };
        lock(&self.space).insert(volume, space);
    }

    fn find(&self, path: &Path) -> io::Result<Node> {
        lock(&self.nodes)
            .get(&self.led(path))
            .cloned()
            .ok_or_else(|| io::ErrorKind::NotFound.into())
    }
}

impl Files for Disk {
    fn look(&self, path: &Path) -> io::Result<Look> {
        self.find(path).map(|node| node.look)
    }

    fn look_through(&self, path: &Path) -> io::Result<Look> {
        self.look(path)
    }

    fn real(&self, path: &Path) -> io::Result<PathBuf> {
        let led = self.led(path);
        let real = at_drive(apart(path).0, &led);
        self.find(path).map(|_| real)
    }

    fn is_mount(&self, path: &Path) -> bool {
        self.find(path).is_ok_and(|node| node.is_mount)
    }

    fn is_package(&self, _: &Path) -> bool {
        false
    }

    fn reader(&self) -> Box<dyn Reader + '_> {
        Box::new(self)
    }

    fn volume(&self, path: &Path) -> io::Result<Volume> {
        lock(&self.asked).push(path.to_owned());
        let id = self.look(path)?.identity.volume;
        let space = lock(&self.space).get(&id).copied();
        let space = space.ok_or(io::ErrorKind::Unsupported)?;
        Ok(Volume { id, name: Some(format!("Disk {id}")), space, patient: None })
    }
}

impl Reader for &Disk {
    fn list(
        &self,
        folder: &Path,
        _: bool,
        each: &mut dyn FnMut(&[Entry]) -> ControlFlow<()>,
    ) -> Result<u64, Trouble> {
        lock(&self.listed).push(folder.to_owned());
        let node = self.find(folder).map_err(|_| Trouble::Gone)?;
        if let Some(trouble) = node.trouble {
            return Err(trouble);
        }
        let entry = |(path, node): (&PathBuf, &Node)| {
            let mut look = node.look;
            if self.hides_names && look.kind == Kind::File {
                look.names = None;
            }
            let name: OsString = path.file_name().unwrap().to_owned();
            Entry { name, look, may_share: node.sharing.is_some(), is_mount: node.is_mount }
        };
        let folder = self.led(folder);
        let is_in = |(path, _): &(&PathBuf, &Node)| path.parent() == Some(&folder);
        let entries: Vec<Entry> = lock(&self.nodes).iter().filter(is_in).map(entry).collect();
        for some in entries.chunks(3) {
            if each(some).is_break() {
                break;
            }
        }
        Ok(0)
    }

    fn sharing(&self, file: &Path, _: &Look) -> Option<Sharing> {
        self.find(file).ok()?.sharing
    }

    fn names(&self, file: &Path) -> Option<u64> {
        self.find(file).ok()?.look.names
    }

    fn tells_sharing(&self, _: &Path) -> bool {
        !self.shares_silently
    }
}

/// The paths of a list, for a comparison.
pub fn paths(paths: &[&str]) -> Vec<PathBuf> {
    paths.iter().map(PathBuf::from).collect()
}
