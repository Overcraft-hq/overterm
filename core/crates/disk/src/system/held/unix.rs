//! macOS and Linux: by the open folder.

use std::ffi::OsStr;
use std::fs::File;
use std::io;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Component, Path, PathBuf};

use rustix::fs::{AtFlags, CWD, Mode, OFlags, RenameFlags};

use super::{Item, changed};
use crate::classify::is_plain;
use crate::system::unix::look_of;
use crate::system::{Kind, Look};
use crate::tree::Identity;

/// To name what is in a folder, and no more: a folder on the way may be one
/// that this user can pass through and not list.
#[cfg(target_os = "macos")]
const PASS: OFlags = OFlags::from_bits_retain(libc::O_SEARCH as _);
#[cfg(target_os = "linux")]
const PASS: OFlags = OFlags::PATH;

#[derive(Debug)]
pub struct Held(OwnedFd);

impl Held {
    /// Opens a real path.
    ///
    /// # Errors
    ///
    /// Says what is in the way: a link, or that the folder is elsewhere.
    pub fn open(real: &Path) -> io::Result<Self> {
        let flags = PASS | OFlags::DIRECTORY | OFlags::CLOEXEC;
        if !is_plain(real) || real.components().count() > 256 {
            return Err(io::Error::other("its folder isn’t a plain path"));
        }
        let mut folder = rustix::fs::open("/", flags, Mode::empty())?;
        for part in real.components() {
            let Component::Normal(name) = part else { continue };
            let next = rustix::fs::openat(&folder, name, flags | OFlags::NOFOLLOW, Mode::empty());
            folder = next.map_err(|_| {
                let name = crate::text::shown(&name.to_string_lossy());
                io::Error::other(format!("a folder above it, “{name}”, is a link now or gone"))
            })?;
        }
        if path_of(&folder)? != real {
            return Err(io::Error::other("its folder isn’t where it was looked at"));
        }
        Ok(Self(folder))
    }

    pub fn look(&self, name: &OsStr) -> io::Result<Look> {
        Ok(look_of(&rustix::fs::statat(&self.0, name, AtFlags::SYMLINK_NOFOLLOW)?))
    }

    pub fn open_inside(&self, name: &OsStr, identity: Identity) -> io::Result<Self> {
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let folder = rustix::fs::openat(&self.0, name, flags, Mode::empty())?;
        if look_of(&rustix::fs::fstat(&folder)?).identity != identity {
            return Err(changed());
        }
        Ok(Self(folder))
    }

    pub fn items(&self) -> io::Result<Vec<Item>> {
        let mut items = Vec::new();
        for entry in rustix::fs::Dir::read_from(&self.0)? {
            let entry = entry?;
            let name = OsStr::from_bytes(entry.file_name().to_bytes());
            if name == "." || name == ".." {
                continue;
            }
            let look = self.look(name)?;
            let is_mount = look.kind == Kind::Folder && is_mount(self.0.as_fd(), name);
            items.push(Item { name: name.to_owned(), look, is_mount });
        }
        Ok(items)
    }

    pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
        Ok(rustix::fs::unlinkat(&self.0, name, AtFlags::empty())?)
    }

    /// `folder`, emptied, is what `name` was. Only an empty folder goes.
    pub fn remove_folder(&self, name: &OsStr, folder: Self) -> io::Result<()> {
        let was = look_of(&rustix::fs::fstat(&folder.0)?).identity;
        if self.look(name)?.identity != was {
            return Err(changed());
        }
        Ok(rustix::fs::unlinkat(&self.0, name, AtFlags::REMOVEDIR)?)
    }
}

#[cfg(target_os = "linux")]
fn is_mount(folder: std::os::fd::BorrowedFd<'_>, name: &OsStr) -> bool {
    crate::system::linux::is_mount_in(folder, name)
}

#[cfg(target_os = "macos")]
fn is_mount(_: std::os::fd::BorrowedFd<'_>, _: &OsStr) -> bool {
    false
}

#[cfg(target_os = "macos")]
fn path_of(folder: &OwnedFd) -> io::Result<PathBuf> {
    let path = rustix::fs::getpath(folder)?;
    Ok(OsStr::from_bytes(path.as_bytes()).into())
}

#[cfg(target_os = "linux")]
fn path_of(folder: &OwnedFd) -> io::Result<PathBuf> {
    use std::os::fd::AsRawFd;
    std::fs::read_link(format!("/proc/self/fd/{}", folder.as_raw_fd()))
}

/// Moves what went to the trash back, but over nothing.
pub fn move_back(from: &Path, to: &Path) -> io::Result<()> {
    rustix::fs::renameat_with(CWD, from, CWD, to, RenameFlags::NOREPLACE)?;
    // Its place is written down before anybody is told.
    let _ = to.parent().map(File::open);
    Ok(())
}
