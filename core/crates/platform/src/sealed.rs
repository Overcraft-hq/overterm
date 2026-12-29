//! A file that one program wrote and another is to read, kept so that the
//! second reads what was looked at in between. Terraform's plan is one: it
//! holds secrets in the clear, and what is applied has to be what was shown.
//!
//! | | macOS, Linux | Windows |
//! |---|---|---|
//! | kept as | an open file without a name | a file nobody else can open, gone when it is closed, however the app goes |
//! | a run has | descriptor 3 | a copy in a folder of the run's, which nobody can change while the program runs |
//! | the program is told | `/dev/fd/3` | the copy's path |
//!
//! ```no_run
//! # use overterm_platform::process::{Command, Environment};
//! # use overterm_platform::sealed::Sealed;
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! # let (run, environment) = (std::path::Path::new("/run"), Environment::empty());
//! let plan = Sealed::take(&run.join("plan"))?;
//! let lent = plan.lend(run)?;
//! let command = Command::new("/bin/terraform", environment)
//!     .args(["show", "-json"])
//!     .arg(lent.name())
//!     .reading(lent);
//! # Ok(())
//! # }
//! ```

#[cfg_attr(unix, path = "sealed/unix.rs")]
#[cfg_attr(windows, path = "sealed/windows.rs")]
mod system;

#[cfg(unix)]
pub(crate) use system::NUMBER;
#[cfg(windows)]
pub(crate) use system::remove;

use std::ffi::OsStr;
use std::fmt;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use sha2::{Digest, Sha256};
use zeroize::Zeroizing;

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum SealedError {
    /// Its bytes are others than when it was taken: whoever had it open before
    /// wrote to it. It is good for nothing any more.
    #[error("the file is no longer what it was when it was read")]
    Changed,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// The file, taken. It goes with the last of what holds it, this and the
/// programs it was [lent](Self::lend) to.
pub struct Sealed {
    file: File,
    sha256: [u8; 32],
    size: u64,
}

impl Sealed {
    /// Takes `path`, which a program has written and closed: from here on
    /// nobody finds it by that name. Its folder is this user's alone (one in
    /// [`Folder::Temporary`](crate::Folder::Temporary)): until now the file was
    /// as safe as that.
    ///
    /// An error where it is a link or no file; when it is known by another name
    /// too, by which it could be changed (Windows lets nobody do that while it
    /// is open here); and on Windows when somebody has it open for more than two
    /// seconds.
    pub fn take(path: &Path) -> io::Result<Self> {
        let file = system::take(path)?;
        let (sha256, size) = sum(&file)?;
        Ok(Self { file, sha256, size })
    }

    /// Of all its bytes, as they were when it was taken.
    pub fn sha256(&self) -> &[u8; 32] {
        &self.sha256
    }

    /// In bytes.
    pub fn size(&self) -> u64 {
        self.size
    }

    /// Reads it, from its beginning, at a place of its own: on macOS a program
    /// it was lent to shares the file's.
    pub fn reader(&self) -> Reader<'_> {
        Reader { sealed: self, at: 0 }
    }

    /// For one run of a program, which gets it by
    /// [`Command::reading`](crate::process::Command::reading). It is read and
    /// compared first, on Windows the copy that the program will have. That is
    /// written into `folder`, the run's own and this user's alone.
    ///
    /// One run at a time: on macOS all of them read at the file's one place,
    /// which is set to its beginning here.
    pub fn lend(&self, folder: &Path) -> Result<Lent, SealedError> {
        system::lend(self, folder).map(Lent)
    }

    fn is_what(&self, file: &File) -> Result<(), SealedError> {
        if sum(file)? == (self.sha256, self.size) { Ok(()) } else { Err(SealedError::Changed) }
    }
}

impl fmt::Debug for Sealed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sealed({} bytes)", self.size)
    }
}

/// The number of what is in `file`, and how much that is.
/// A digest of some text, in letters: what tells later whether it is still the same, where
/// the text itself isn't to be kept.
pub fn digest(text: &str) -> String {
    Sha256::digest(text).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn sum(file: &File) -> io::Result<([u8; 32], u64)> {
    let mut buffer = Zeroizing::new(vec![0; 64 << 10]);
    let (mut sum, mut size) = (Sha256::new(), 0);
    loop {
        match system::read_at(file, &mut buffer, size) {
            Ok(0) => return Ok((sum.finalize().into(), size)),
            Ok(count) => {
                sum.update(&buffer[..count]);
                size += count as u64;
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => return Err(error),
        }
    }
}

/// Reads a [`Sealed`] file, as a zip's reader wants it.
#[derive(Debug)]
pub struct Reader<'a> {
    sealed: &'a Sealed,
    at: u64,
}

impl Read for Reader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let count = system::read_at(&self.sealed.file, buffer, self.at)?;
        self.at += count as u64;
        Ok(count)
    }
}

impl Seek for Reader<'_> {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let place = match to {
            SeekFrom::Start(place) => Some(place),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.sealed.size.checked_add_signed(by),
        };
        self.at = place.ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "a place before the file's beginning")
        })?;
        Ok(self.at)
    }
}

/// A [`Sealed`] file for one run.
pub struct Lent(pub(crate) system::Lent);

impl Lent {
    /// What the program is told for the file's path.
    pub fn name(&self) -> &OsStr {
        self.0.name()
    }
}

impl fmt::Debug for Lent {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Lent({})", self.name().display())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::PathBuf;

    use super::*;

    fn written(folder: &Path, text: &str) -> PathBuf {
        let path = folder.join("plan");
        fs::write(&path, text).unwrap();
        path
    }

    #[test]
    fn what_was_taken_is_found_by_nobody_and_read_from_any_place() {
        let folder = tempfile::tempdir().unwrap();
        let path = written(folder.path(), "abc");
        let sealed = Sealed::take(&path).unwrap();
        assert!(fs::read(&path).is_err());
        let sum: String = sealed.sha256().iter().map(|byte| format!("{byte:02x}")).collect();
        // The standard's own example.
        assert_eq!(sum, "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert_eq!(sealed.size(), 3);
        for _ in 0..2 {
            let mut text = String::new();
            sealed.reader().read_to_string(&mut text).unwrap();
            assert_eq!(text, "abc", "each from its beginning");
        }
        let mut reader = sealed.reader();
        let mut rest = String::new();
        assert_eq!(reader.seek(SeekFrom::End(-2)).unwrap(), 1);
        reader.read_to_string(&mut rest).unwrap();
        assert_eq!(rest, "bc");
        assert!(reader.seek(SeekFrom::Current(-4)).is_err());
        assert!(!format!("{sealed:?}").contains("abc"));
        drop(sealed);
        assert!(!path.exists());
    }

    #[test]
    fn what_is_no_file_of_its_own_is_refused() {
        let folder = tempfile::tempdir().unwrap();
        assert!(Sealed::take(folder.path()).is_err());
        assert!(Sealed::take(&folder.path().join("missing")).is_err());
        assert!(folder.path().is_dir());
        #[cfg(unix)]
        {
            let path = written(folder.path(), "abc");
            let link = folder.path().join("link");
            std::os::unix::fs::symlink(&path, &link).unwrap();
            assert!(Sealed::take(&link).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), "abc");
            let other = folder.path().join("other");
            fs::hard_link(&path, &other).unwrap();
            assert!(Sealed::take(&path).is_err(), "it could be changed by its other name");
        }
    }
}
