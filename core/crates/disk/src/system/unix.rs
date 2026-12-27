//! What macOS and Linux have in common.

use std::io;
use std::path::Path;

use rustix::fs::{AtFlags, FileType, Stat};

use super::{Kind, Look, Trouble};
use crate::tree::Identity;

/// The size of a file's blocks is counted in these, whatever theirs is.
pub const BLOCK: u64 = 512;

pub fn look(path: &Path, follow: bool) -> io::Result<Look> {
    let flags = if follow { AtFlags::empty() } else { AtFlags::SYMLINK_NOFOLLOW };
    Ok(look_of(&rustix::fs::statat(rustix::fs::CWD, path, flags)?))
}

#[allow(
    clippy::unnecessary_cast,
    clippy::useless_conversion,
    reason = "the numbers have other types on other systems"
)]
pub fn look_of(found: &Stat) -> Look {
    let kind = match FileType::from_raw_mode(found.st_mode) {
        FileType::Directory => Kind::Folder,
        FileType::RegularFile => Kind::File,
        FileType::Symlink => Kind::Link,
        _ => Kind::Other,
    };
    #[cfg(target_os = "macos")]
    let is_in_the_cloud = found.st_flags & super::mac::DATALESS != 0;
    #[cfg(not(target_os = "macos"))]
    let is_in_the_cloud = false;
    Look {
        kind,
        // Without its sign on macOS, as the standard library says it.
        identity: Identity::new(found.st_dev as u64, u64::from(found.st_ino).into()),
        size: u64::try_from(found.st_blocks).unwrap_or(0) * BLOCK,
        // A folder's are the folders in it.
        names: Some(if kind == Kind::Folder { 1 } else { found.st_nlink.into() }),
        changed: found.st_mtime as i64,
        is_in_the_cloud,
    }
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
