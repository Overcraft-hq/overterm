use std::fs::{self, File, Metadata};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, SystemTime};

use overterm_platform::{Folder, Folders};

use crate::What;

/// More than any of them is. A larger file isn't one of ours.
const LARGEST: u64 = 16 << 20;

/// So much a history may be, with what SQLite has beside it: the clipboard's has
/// pictures in it.
const LARGEST_HISTORY: u64 = 1 << 30;

/// What SQLite writes beside a file is called so. `-shm` isn't among them: it is made
/// anew from `-wal`.
const PARTS: [&str; 3] = ["", "-wal", "-journal"];

/// A file that was written to this lately may be written to again within the same tick
/// of the disk's clock, which would show nowhere.
const SETTLES: Duration = Duration::from_millis(50);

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

    /// Whether there is a history with anything in it.
    pub fn has(&self, what: What) -> bool {
        fs::symlink_metadata(what.path(&self.0)).is_ok_and(|it| it.is_file() && it.len() > 0)
    }

    /// A history's file as it was at one moment, copied into `folder`, which is for this
    /// user alone. None where there is no such file.
    ///
    /// It is copied by its bytes, as SQLite can't be let near it. Its backup and `VACUUM
    /// INTO` open the file they copy, and who opens one with a `-wal`, even only to read,
    /// makes or writes the `-shm` beside it, takes locks that the shipped app then waits
    /// for, and may bring the `-wal` in as it closes. With `immutable=1` it does none of
    /// that and doesn't see the `-wal` either, where the latest pages are.
    ///
    /// So the file is copied with its `-wal` and its `-journal`, and all three are looked
    /// at before and after: where nothing came, went or changed meanwhile, the copies are
    /// what a computer that lost its power at that moment has on its disk. SQLite is made
    /// to bring that in order, a change that was only half written too, and does so when
    /// the copy is opened. Otherwise it is tried again, and then given up.
    pub fn copy(&self, what: What, folder: &Path) -> io::Result<Option<PathBuf>> {
        let path = what.path(&self.0);
        let copy = folder.join("copy.sqlite");
        for _ in 0..40 {
            let before = parts(&path)?;
            if before[0].is_none() {
                return Ok(None);
            }
            let size: u64 = before.iter().flatten().map(|it| it.size).sum();
            if size > LARGEST_HISTORY {
                return Err(io::Error::other("it is too large"));
            }
            let now = SystemTime::now();
            let is_fresh = |it: &Part| now.duration_since(it.changed).is_ok_and(|it| it < SETTLES);
            if before.iter().flatten().any(is_fresh) {
                sleep(SETTLES);
                continue;
            }
            let mut is_whole = true;
            for (name, part) in PARTS.iter().zip(&before) {
                let to = beside(&copy, name);
                match fs::remove_file(&to) {
                    Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                    _ => {}
                }
                let Some(part) = part else { continue };
                let from = match File::open(beside(&path, name)) {
                    Ok(from) => from,
                    // Gone since.
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {
                        is_whole = false;
                        break;
                    }
                    Err(error) => return Err(error),
                };
                is_whole &= io::copy(&mut from.take(part.size), &mut private(&to)?)? == part.size;
            }
            if is_whole && parts(&path)? == before {
                return Ok(Some(copy));
            }
        }
        Err(io::Error::other("it is being written"))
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

/// What tells a file from what it was a moment ago.
#[derive(Debug, PartialEq, Eq)]
struct Part {
    size: u64,
    changed: SystemTime,
    /// Which file it is, and when anything about it changed: nobody can set that back.
    #[cfg(unix)]
    is: (u64, u64, i64, i64),
}

impl Part {
    fn of(it: &Metadata) -> io::Result<Self> {
        #[cfg(unix)]
        use std::os::unix::fs::MetadataExt as _;
        Ok(Self {
            size: it.len(),
            changed: it.modified()?,
            #[cfg(unix)]
            is: (it.dev(), it.ino(), it.ctime(), it.ctime_nsec()),
        })
    }
}

fn beside(path: &Path, name: &str) -> PathBuf {
    let mut path = path.as_os_str().to_owned();
    path.push(name);
    path.into()
}

/// The file and what is beside it. The shipped app follows no link to them.
fn parts(path: &Path) -> io::Result<[Option<Part>; 3]> {
    let part = |name| match fs::symlink_metadata(beside(path, name)) {
        Ok(it) if it.is_file() => Part::of(&it).map(Some),
        Ok(_) => Err(io::Error::other("it is no file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    };
    Ok([part(PARTS[0])?, part(PARTS[1])?, part(PARTS[2])?])
}

/// A new file that only this user can read, from its first byte.
fn private(path: &Path) -> io::Result<File> {
    let mut options = File::options();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}
