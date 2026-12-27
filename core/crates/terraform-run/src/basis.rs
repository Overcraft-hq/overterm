//! What a plan stands on beside its own file: the program that made it, the lock file that
//! names the providers, and the code. It is applied only while all are what they were.

use std::fs::{self, File};
use std::io::Read as _;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use overterm_terraform::disk::{Contents, contents_at};

const LOCK_FILE: &str = ".terraform.lock.hcl";
/// Real ones have some hundred lines.
const LARGEST: u64 = 4 << 20;

/// Where it is looked for.
#[derive(Clone, Debug)]
pub(crate) struct Ground {
    pub(crate) program: PathBuf,
    pub(crate) folder: PathBuf,
    pub(crate) home: PathBuf,
}

/// As it was once.
#[derive(Clone, Debug)]
pub struct Basis {
    lock: LockFile,
    /// How large the program is and when it was written, links followed. A version
    /// manager's stand-in stays the same whichever it starts, so the version is asked too.
    program: Option<(u64, SystemTime)>,
    /// Of the root and its modules. `None` where they can't be looked at.
    files: Option<Contents>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum LockFile {
    None,
    /// All of it: it is small, and has no secret.
    Is(Vec<u8>),
    /// It is none that can be compared.
    Unread,
}

/// What is another than it was.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    LockFile,
    Program,
    Files,
}

impl Ground {
    pub(crate) fn now(&self) -> Basis {
        let program = fs::metadata(&self.program).ok();
        Basis {
            lock: lock_file(&self.folder.join(LOCK_FILE)),
            program: program.and_then(|file| Some((file.len(), file.modified().ok()?))),
            files: contents_at(&self.folder, &self.home),
        }
    }
}

fn lock_file(path: &Path) -> LockFile {
    match fs::metadata(path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return LockFile::None,
        // Nothing else is opened: a pipe would wait for a writer.
        Ok(file) if file.is_file() && file.len() <= LARGEST => {}
        _ => return LockFile::Unread,
    }
    let mut bytes = Vec::new();
    let read = File::open(path).and_then(|file| file.take(LARGEST + 1).read_to_end(&mut bytes));
    match read {
        Ok(_) if bytes.len() as u64 <= LARGEST => LockFile::Is(bytes),
        _ => LockFile::Unread,
    }
}

impl Basis {
    /// What of `now` isn't as here. What couldn't be read is never the same.
    pub(crate) fn differs(&self, now: &Self) -> Option<Part> {
        if self.lock != now.lock || self.lock == LockFile::Unread {
            return Some(Part::LockFile);
        }
        if self.program.is_none() || self.program != now.program {
            return Some(Part::Program);
        }
        (self.files.is_none() || self.files != now.files).then_some(Part::Files)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_goes_or_changes_is_noticed() {
        let desk = tempfile::tempdir().unwrap();
        let program = desk.path().join("terraform");
        fs::write(&program, "one").unwrap();
        // Not in it: a folder that has the home in it isn't looked at.
        let home = tempfile::tempdir().unwrap().path().to_owned();
        let ground = Ground { program: program.clone(), folder: desk.path().to_owned(), home };
        let lock = desk.path().join(LOCK_FILE);
        let none = ground.now();
        assert_eq!(none.differs(&ground.now()), None);
        fs::write(&lock, "a").unwrap();
        let first = ground.now();
        assert_eq!(none.differs(&first), Some(Part::LockFile));
        assert_eq!(first.differs(&none), Some(Part::LockFile));
        // Of the same length.
        fs::write(&lock, "b").unwrap();
        assert_eq!(first.differs(&ground.now()), Some(Part::LockFile));
        fs::remove_file(&lock).unwrap();
        fs::create_dir(&lock).unwrap();
        let unread = ground.now();
        assert_eq!(unread.differs(&unread.clone()), Some(Part::LockFile));
        fs::remove_dir(&lock).unwrap();

        fs::write(desk.path().join("main.tf"), "").unwrap();
        assert_eq!(none.differs(&ground.now()), Some(Part::Files));
        fs::remove_file(desk.path().join("main.tf")).unwrap();
        assert_eq!(none.differs(&ground.now()), None);

        fs::write(&program, "another").unwrap();
        assert_eq!(none.differs(&ground.now()), Some(Part::Program));
        fs::remove_file(&program).unwrap();
        let gone = ground.now();
        assert_eq!(gone.differs(&gone.clone()), Some(Part::Program));
    }
}
