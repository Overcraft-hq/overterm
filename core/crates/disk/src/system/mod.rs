//! What is asked of the computer's file systems.
//!
//! - **macOS**: `getattrlistbulk` tells of a folder's files with their sizes
//!   and flags, some hundreds in one call; APFS says which files are clones.
//! - **Linux**: `getdents64` and one `statx` a file; Btrfs, XFS and bcachefs
//!   say by `FIEMAP` which of a file's blocks are shared.
//! - **Windows**: a folder's listing has sizes and file numbers. How many names
//!   a file has only the opened file tells, so it is asked where package
//!   managers link files, and of a file that is met twice.
//!
//! What is in the cloud is never fetched: the system is told so where it can
//! be, and nothing that would be fetched is opened.

use std::ffi::OsString;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use crate::space::Volume;
use crate::tree::Identity;

pub(crate) mod bell;
pub(crate) mod held;
#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod mac;
#[cfg(unix)]
mod unix;
#[cfg(any(windows, test))]
mod windows;

#[cfg(target_os = "linux")]
use linux as here;
#[cfg(target_os = "macos")]
use mac as here;
#[cfg(windows)]
use windows as here;

/// The kind of system: what differs in words and in rules.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Mac,
    Linux,
    Windows,
}

impl Os {
    pub const HERE: Self = if cfg!(target_os = "macos") {
        Self::Mac
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Linux
    };

    pub fn name(self) -> &'static str {
        match self {
            Self::Mac => "macOS",
            Self::Linux => "Linux",
            Self::Windows => "Windows",
        }
    }

    /// What the person calls the place that deleted things go to.
    pub fn trash(self) -> &'static str {
        match self {
            Self::Mac | Self::Linux => "Trash",
            Self::Windows => "Recycle Bin",
        }
    }

    /// The program that shows a folder's files.
    pub fn files(self) -> &'static str {
        match self {
            Self::Mac => "Finder",
            Self::Linux => "your file manager",
            Self::Windows => "Explorer",
        }
    }

    /// The verb that opens it.
    pub fn reveal(self) -> &'static str {
        match self {
            Self::Mac => "Reveal in Finder",
            Self::Linux => "Show in File Manager",
            Self::Windows => "Show in Explorer",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    File,
    Folder,
    /// Never followed, and never counted.
    Link,
    /// A socket, a pipe, a device.
    Other,
}

/// What is at a path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Look {
    pub kind: Kind,
    pub identity: Identity,
    /// Bytes on the disk.
    pub size: u64,
    /// How many names the file has; `None` where only the opened file tells.
    pub names: Option<u64>,
    /// In seconds since 1970.
    pub changed: i64,
    /// It, or some of it, is elsewhere and would be fetched when read.
    pub is_in_the_cloud: bool,
}

/// One entry of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: OsString,
    pub look: Look,
    /// It may share blocks with another file: [`Reader::sharing`] knows.
    pub may_share: bool,
    /// Another disk, or another part of this one, is mounted here.
    pub is_mount: bool,
}

/// What a file has of its own and what it shares.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sharing {
    /// The same number for files that share.
    pub family: u64,
    /// How many of those there are on the disk, where it is known.
    pub count: Option<u64>,
    pub own: u64,
    pub is_whole: bool,
}

/// Why a folder wasn't listed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Trouble {
    /// It went since its own folder was listed.
    Gone,
    /// Its listing would have to be fetched.
    InTheCloud,
    Refused,
}

/// Reads folders on one thread, for the length of one walk.
pub trait Reader {
    /// What lies in `folder`, some at a time, until `each` has enough, and how
    /// many of its entries couldn't be looked at. `is_top`: the folder that the
    /// person named, where a link is followed.
    fn list(
        &self,
        folder: &Path,
        is_top: bool,
        each: &mut dyn FnMut(&[Entry]) -> ControlFlow<()>,
    ) -> Result<u64, Trouble>;

    /// `None`: it shares nothing.
    fn sharing(&self, file: &Path, look: &Look) -> Option<Sharing>;

    /// How many names the file has, by opening it: for one whose [`Look`]
    /// doesn't say.
    fn names(&self, file: &Path) -> Option<u64>;

    /// Whether the disk that `folder` is on tells what its files share.
    fn tells_sharing(&self, folder: &Path) -> bool;
}

pub trait Files: Send + Sync {
    /// What is at the path itself: a link is a link.
    fn look(&self, path: &Path) -> io::Result<Look>;

    /// What a path leads to.
    fn look_through(&self, path: &Path) -> io::Result<Look>;

    /// The same place with every link on the way resolved.
    fn real(&self, path: &Path) -> io::Result<PathBuf>;

    /// A part of the same disk is mounted at the path. Another disk is known by
    /// its number.
    fn is_mount(&self, path: &Path) -> bool;

    /// The Finder shows the folder as one thing.
    fn is_package(&self, folder: &Path) -> bool;

    fn reader(&self) -> Box<dyn Reader + '_>;

    /// The disk that `path` is on and the room there is. Reads no file.
    fn volume(&self, path: &Path) -> io::Result<Volume>;
}

/// This thread's work can wait: it gives way to what the person does.
pub(crate) fn quiet() {
    here::quiet();
}

/// The computer's own.
#[derive(Debug, Clone, Copy, Default)]
pub struct Computer;

impl Files for Computer {
    fn look(&self, path: &Path) -> io::Result<Look> {
        here::look(path, false)
    }

    fn look_through(&self, path: &Path) -> io::Result<Look> {
        here::look(path, true)
    }

    fn real(&self, path: &Path) -> io::Result<PathBuf> {
        let real = path.canonicalize()?;
        #[cfg(windows)]
        let real = windows::plain(&real);
        Ok(real)
    }

    fn is_mount(&self, path: &Path) -> bool {
        here::is_mount(path)
    }

    fn is_package(&self, folder: &Path) -> bool {
        #[cfg(target_os = "macos")]
        return mac::is_package(folder);
        #[cfg(not(target_os = "macos"))]
        {
            let _ = folder;
            false
        }
    }

    fn reader(&self) -> Box<dyn Reader + '_> {
        Box::new(here::Reader::new())
    }

    fn volume(&self, path: &Path) -> io::Result<Volume> {
        here::volume(path)
    }
}
