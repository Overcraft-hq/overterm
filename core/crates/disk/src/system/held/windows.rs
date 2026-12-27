//! Windows: by a folder that nobody can rename while it is open.

use std::ffi::OsStr;
use std::fs;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};

use super::{Item, changed};
use crate::system::windows::{self, calls};
use crate::system::{Kind, Look, Reader};
use crate::tree::Identity;

#[derive(Debug)]
pub struct Held {
    /// As Windows takes it to the letter: what is removed is what was listed.
    path: PathBuf,
    folder: fs::File,
}

impl Held {
    /// Opens a real path.
    ///
    /// # Errors
    ///
    /// Says what is in the way: a link, or that the folder is elsewhere.
    pub fn open(real: &Path) -> io::Result<Self> {
        if !crate::classify::is_plain(real) {
            return Err(io::Error::other("its folder isn’t a plain path"));
        }
        let folder = calls::hold(real)?;
        // Through a link it is somewhere else.
        if calls::path_of(&folder)? != real {
            return Err(io::Error::other("its folder isn’t where it was looked at"));
        }
        Ok(Self { path: windows::verbatim(real), folder })
    }

    pub fn look(&self, name: &OsStr) -> io::Result<Look> {
        calls::look(&self.path.join(name), false)
    }

    pub fn open_inside(&self, name: &OsStr, identity: Identity) -> io::Result<Self> {
        let path = self.path.join(name);
        let folder = calls::hold(&path)?;
        let look = calls::look_at(&folder)?;
        if look.kind != Kind::Folder || look.identity != identity {
            return Err(changed());
        }
        Ok(Self { path, folder })
    }

    pub fn items(&self) -> io::Result<Vec<Item>> {
        let mut items = Vec::new();
        let volume = calls::look_at(&self.folder)?.identity.volume;
        let reader = calls::Reader::on(volume);
        let listed = reader.list(&self.path, false, &mut |entries| {
            items.extend(entries.iter().map(|entry| Item {
                name: entry.name.clone(),
                look: entry.look,
                is_mount: entry.is_mount,
            }));
            ControlFlow::Continue(())
        });
        match listed {
            Ok(0) => Ok(items),
            _ => Err(io::Error::other("Windows didn’t list all of it")),
        }
    }

    pub fn remove_file(&self, name: &OsStr) -> io::Result<()> {
        let path = self.path.join(name);
        // A link to a folder is a folder to Windows; only the link goes.
        if calls::is_folder(&path)? { remove_dir(&path) } else { fs::remove_file(path) }
    }

    /// `folder`, emptied, is what `name` was. Only an empty folder goes, and of
    /// a link that takes its place now the link alone.
    pub fn remove_folder(&self, name: &OsStr, folder: Self) -> io::Result<()> {
        let path = self.path.join(name);
        if folder.path != path {
            return Err(changed());
        }
        drop(folder);
        remove_dir(&path)
    }
}

/// An empty folder, or a link to one. Windows keeps one that is marked as only
/// for reading, which says nothing about what may be done in it; for files the
/// library sees to that.
fn remove_dir(path: &Path) -> io::Result<()> {
    let Err(error) = fs::remove_dir(path) else { return Ok(()) };
    let mut mark = fs::symlink_metadata(path)?.permissions();
    if error.kind() != io::ErrorKind::PermissionDenied || !mark.readonly() {
        return Err(error);
    }
    #[allow(clippy::permissions_set_readonly_false, reason = "it is one mark on Windows")]
    mark.set_readonly(false);
    fs::set_permissions(path, mark)?;
    fs::remove_dir(path)
}

/// Moves what went to the recycle bin back, but over nothing.
pub fn move_back(from: &Path, to: &Path) -> io::Result<()> {
    calls::rename_new(from, to)
}
