use std::ffi::OsStr;
use std::fs::{self, File};
use std::io::{self, Seek};
use std::os::unix::fs::{FileExt, MetadataExt, OpenOptionsExt};
use std::path::Path;

use super::{Sealed, SealedError};

pub(super) fn read_at(file: &File, buffer: &mut [u8], at: u64) -> io::Result<usize> {
    file.read_at(buffer, at)
}

pub(super) fn take(path: &Path) -> io::Result<File> {
    let refused = |why| Err(io::Error::new(io::ErrorKind::PermissionDenied, why));
    let file = File::options().read(true).custom_flags(libc::O_NOFOLLOW).open(path)?;
    let facts = file.metadata()?;
    if !facts.is_file() || facts.uid() != rustix::process::getuid().as_raw() {
        return refused("it isn't a file of this user's");
    }
    fs::remove_file(path)?;
    // Asked after: it can't get another any more.
    if file.metadata()?.nlink() != 0 {
        return refused("it has another name, by which it can be changed");
    }
    Ok(file)
}

/// The same open file. Only the program that gets it has it beside us.
pub(super) fn lend(sealed: &Sealed, _folder: &Path) -> Result<Lent, SealedError> {
    sealed.is_what(&sealed.file)?;
    // `/dev/fd/3` is the same open file on macOS, at the same place in it.
    // Linux opens it anew.
    (&sealed.file).rewind()?;
    Ok(Lent(sealed.file.try_clone()?))
}

/// The number a program has it under.
pub(crate) const NUMBER: i32 = 3;

pub(crate) struct Lent(pub(crate) File);

impl Lent {
    pub(super) fn name(&self) -> &OsStr {
        OsStr::new("/dev/fd/3")
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn one_that_was_written_to_after_is_lent_to_nobody() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("plan");
        fs::write(&path, "as shown").unwrap();
        // Who had it open before still has.
        let mut open = File::options().append(true).open(&path).unwrap();
        let sealed = Sealed::take(&path).unwrap();
        sealed.lend(folder.path()).unwrap();
        open.write_all(b", and more").unwrap();
        assert!(matches!(sealed.lend(folder.path()), Err(SealedError::Changed)));
    }
}
