//! A file of the checkout's, opened without following a link.

#[cfg(not(unix))]
use std::fs;
use std::fs::File;
use std::io;
use std::path::Path;

/// The system's words for an error, without Rust's "(os error N)".
pub(crate) fn said(error: &io::Error) -> String {
    let text = error.to_string();
    match text.find(" (os error ") {
        Some(at) => text[..at].to_string(),
        None => text,
    }
}

/// Whether opening without following failed because the name is a link.
#[cfg(unix)]
pub(crate) fn is_link_refusal(error: &io::Error, _: &Path) -> bool {
    error.raw_os_error() == Some(rustix::io::Errno::LOOP.raw_os_error())
}

#[cfg(not(unix))]
pub(crate) fn is_link_refusal(_: &io::Error, path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|it| it.is_symlink())
}

/// Opens `path` without following a link at its last name, and without
/// waiting on what only looks like a file (a FIFO).
pub(crate) fn open_no_follow(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.read(true);
    #[cfg(unix)]
    {
        use rustix::fs::OFlags;
        let flags = (OFlags::NOFOLLOW | OFlags::NONBLOCK).bits();
        std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, flags as i32);
    }
    #[cfg(not(unix))]
    if fs::symlink_metadata(path).is_ok_and(|it| it.is_symlink()) {
        return Err(io::Error::other("a link"));
    }
    options.open(path)
}
