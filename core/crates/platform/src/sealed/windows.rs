//! Windows has no open file without a name that another program could be handed
//! and find by a name. So the app's own is opened such that nobody else can
//! open it and the system deletes it as it is closed; and a program gets a copy.
//!
//! The copy is opened to be shared for reading alone, and only then read and
//! compared. From there on nobody can change it, rename it or delete it, and
//! the program inherits that same handle, so this stays so without the app too.
//! It can't be one that deletes the file as it closes: to have the right to
//! delete is to need everybody's leave for it, and programs in Go open files
//! without giving that.
//!
//! Nor can a folder above it be renamed while it is open (`tests/sealed.rs`
//! tries that): the path that the program is told leads to it.

use std::ffi::OsStr;
use std::fs::{self, File};
use std::io;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::path::Path;
use std::time::{Duration, Instant};

use tempfile::TempPath;
use windows::Win32::Foundation::{ERROR_SHARING_VIOLATION, GENERIC_READ};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ATTRIBUTE_NOT_CONTENT_INDEXED, FILE_ATTRIBUTE_TEMPORARY,
    FILE_FLAG_DELETE_ON_CLOSE, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_NONE, FILE_SHARE_READ,
};

use super::{Sealed, SealedError};
use crate::private;

/// How long somebody else may have a file open: what looks at each new one, for
/// viruses or for a search, has it for a moment.
const PATIENCE: Duration = Duration::from_secs(2);

fn patiently<T>(mut attempt: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let deadline = Instant::now() + PATIENCE;
    let in_use = Some(ERROR_SHARING_VIOLATION.0.cast_signed());
    loop {
        match attempt() {
            Err(error) if error.raw_os_error() == in_use && Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
}

pub(super) fn read_at(file: &File, buffer: &mut [u8], at: u64) -> io::Result<usize> {
    file.seek_read(buffer, at)
}

pub(super) fn take(path: &Path) -> io::Result<File> {
    let refused = || io::Error::new(io::ErrorKind::PermissionDenied, "it isn't a file");
    // Before it is opened: from then on it goes with the handle.
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(refused());
    }
    let flags = FILE_FLAG_DELETE_ON_CLOSE | FILE_FLAG_OPEN_REPARSE_POINT;
    let mut how = File::options();
    how.access_mode(GENERIC_READ.0 | DELETE.0).share_mode(FILE_SHARE_NONE.0).custom_flags(flags.0);
    let file = patiently(|| how.open(path))?;
    if file.metadata()?.is_file() { Ok(file) } else { Err(refused()) }
}

pub(super) fn lend(sealed: &Sealed, folder: &Path) -> Result<Lent, SealedError> {
    // Kept in memory while there is room for it, and out of the system's search.
    let attributes = FILE_ATTRIBUTE_TEMPORARY | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
    // This user's, whatever the folder hands down: every secret of the plan is in it.
    let copy = tempfile::Builder::new()
        .prefix("lent-")
        .make_in(folder, |path| private::create_file(path, attributes))?;
    let (mut file, path) = copy.into_parts();
    io::copy(&mut sealed.reader(), &mut file)?;
    drop(file);
    let mut lent = Lent { file: None, path, is_left: false };
    let mut how = File::options();
    how.read(true).share_mode(FILE_SHARE_READ.0);
    let file = patiently(|| how.open(&lent.path))?;
    sealed.is_what(&file)?;
    lent.file = Some(file);
    Ok(lent)
}

/// Deletes a program's copy. Whoever had it open may have it for a moment yet.
pub(crate) fn remove(path: &Path) -> io::Result<()> {
    patiently(|| fs::remove_file(path))
}

/// A copy, deleted with this: once the program has ended.
pub(crate) struct Lent {
    file: Option<File>,
    path: TempPath,
    /// Somebody else deletes it.
    is_left: bool,
}

impl Lent {
    pub(super) fn name(&self) -> &OsStr {
        self.path.as_os_str()
    }

    /// Leaves it to a launcher, which has it open and deletes it.
    pub(crate) fn leave(mut self) {
        self.is_left = true;
        self.path.disable_cleanup(true);
    }

    /// What the program is to keep open.
    pub(crate) fn file(&self) -> Option<&File> {
        self.file.as_ref()
    }
}

impl Drop for Lent {
    fn drop(&mut self) {
        // The first who may not have it open is this.
        self.file = None;
        // What can't be deleted now is there until somebody empties the run's
        // folder; `path` has a last try.
        if !self.is_left {
            let _ = remove(&self.path);
        }
    }
}
