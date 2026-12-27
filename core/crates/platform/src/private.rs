//! Folders and files that are this user's alone.

#[cfg_attr(unix, path = "private/unix.rs")]
#[cfg_attr(windows, path = "private/windows.rs")]
mod system;

use std::io;
use std::path::Path;

/// Makes `path` and what is missing above it, each for this user alone,
/// whatever others may do in the folder it is made in.
pub(crate) fn make(path: &Path) -> io::Result<()> {
    system::make(path)
}

/// Makes a file that isn't there yet, for this user alone whatever its folder hands down,
/// and that nobody else can open until this handle is closed. Elsewhere a file is made with
/// its rights (`mode`).
#[cfg(windows)]
pub(crate) fn create_file(
    path: &Path,
    attributes: windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES,
) -> io::Result<std::fs::File> {
    system::create_file(path, attributes)
}

/// An error unless `path` is a folder and no link, this user's, and nobody
/// else may do anything with it. Somebody who may change the folder above may
/// have laid it there.
pub(crate) fn check(path: &Path) -> io::Result<()> {
    if system::is_ours(path)? {
        return Ok(());
    }
    Err(io::Error::new(
        io::ErrorKind::PermissionDenied,
        format!("{} is not this user's own private folder", path.display()),
    ))
}
