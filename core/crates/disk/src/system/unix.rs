//! What macOS and Linux have in common.

use std::io;
use std::os::unix::fs::MetadataExt;
use std::path::Path;

use super::{Kind, Look, Trouble};
use crate::tree::Identity;

/// The size of a file's blocks is counted in these, whatever theirs is.
pub const BLOCK: u64 = 512;

pub fn look(path: &Path, follow: bool) -> io::Result<Look> {
    let found = if follow { path.metadata()? } else { path.symlink_metadata()? };
    let kind = found.file_type();
    let kind = match () {
        () if kind.is_dir() => Kind::Folder,
        () if kind.is_file() => Kind::File,
        () if kind.is_symlink() => Kind::Link,
        () => Kind::Other,
    };
    #[cfg(target_os = "macos")]
    let is_in_the_cloud =
        std::os::macos::fs::MetadataExt::st_flags(&found) & super::mac::DATALESS != 0;
    #[cfg(not(target_os = "macos"))]
    let is_in_the_cloud = false;
    Ok(Look {
        kind,
        identity: Identity::new(found.dev(), found.ino().into()),
        size: found.blocks() * BLOCK,
        // A folder's are the folders in it.
        names: Some(if kind == Kind::Folder { 1 } else { found.nlink() }),
        changed: found.mtime(),
        is_in_the_cloud,
    })
}

/// A folder that isn't one any more was replaced since it was listed.
pub fn trouble(error: rustix::io::Errno, is_top: bool) -> Trouble {
    use rustix::io::Errno;
    match error {
        Errno::NOENT | Errno::NOTDIR | Errno::LOOP if !is_top => Trouble::Gone,
        // macOS' answer where it was told not to fetch.
        #[cfg(target_os = "macos")]
        Errno::DEADLK => Trouble::InTheCloud,
        _ => Trouble::Refused,
    }
}
