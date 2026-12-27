use std::fs::{self, File};
use std::io::{self, Read as _};
use std::path::Path;

use overterm_platform::{Folder, Folders};

use crate::What;

/// More than any of them is. A larger file isn't one of ours.
const LARGEST: u64 = 16 << 20;

/// The shipped app's folder. This is all that the crate has of it, and it can
/// only read.
pub struct Source(Folders);

impl Source {
    pub fn new(folders: Folders) -> Self {
        Self(folders)
    }

    /// None where there is no such file. The shipped app may be writing it at
    /// this moment, or a person's editor, which writes over it in place: then it
    /// is read once more.
    pub fn read(&self, what: What) -> io::Result<Option<Vec<u8>>> {
        Self::whole(&what.path(&self.0))
    }

    /// What is open, which is no file that is kept here.
    pub fn session(&self) -> io::Result<Option<Vec<u8>>> {
        Self::whole(&self.0.path(Folder::Support).join("session.json"))
    }

    fn whole(path: &Path) -> io::Result<Option<Vec<u8>>> {
        for _ in 0..3 {
            // Where a link leads: people keep their settings elsewhere. What is
            // no file isn't opened, as a pipe would never answer.
            let before = match fs::metadata(path) {
                Ok(before) if before.is_file() => before,
                Ok(_) => return Err(io::Error::other("it is no file")),
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
                Err(error) => return Err(error),
            };
            if before.len() > LARGEST {
                return Err(io::Error::other("it is too large"));
            }
            let mut bytes = Vec::new();
            File::open(path)?.take(LARGEST).read_to_end(&mut bytes)?;
            let after = fs::metadata(path)?;
            let is_whole = bytes.len() as u64 == before.len() && after.len() == before.len();
            if is_whole && after.modified()? == before.modified()? {
                return Ok(Some(bytes));
            }
        }
        Err(io::Error::other("it is being written"))
    }
}
