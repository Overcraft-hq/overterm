//! The files that this crate keeps, each a JSON text in the support folder.

use std::io;
use std::path::PathBuf;

use jiff::{Timestamp, tz::TimeZone};
use overterm_platform::kept;
use serde_json::Value;

/// Nobody writes so much by hand, nor begins so many tasks.
const MOST: u64 = 32 << 20;

/// One of them: read once, and written whole at each change.
#[derive(Debug)]
pub(crate) struct Kept {
    path: PathBuf,
    /// Something is there that couldn't be looked at, or laid aside.
    is_locked: bool,
    note: Option<String>,
}

impl Kept {
    /// What is in it, if `is_right` says that it is of the kind that this version knows.
    /// Anything else is laid aside: the next one written would take its place, with all
    /// that the person has in it. `what` is that, for him.
    pub(crate) fn open(
        path: PathBuf,
        what: &str,
        is_right: impl FnOnce(&Value) -> bool,
    ) -> (Self, Option<Value>) {
        let mut it = Self { path, is_locked: false, note: None };
        let bytes = match kept::read(&it.path, MOST) {
            Ok(None) => return (it, None),
            Ok(Some(bytes)) => bytes,
            Err(error) => {
                it.lock(what, &error);
                return (it, None);
            }
        };
        let found = serde_json::from_slice(&bytes).ok().filter(is_right);
        if found.is_none() {
            it.lay_aside(what);
        }
        (it, found)
    }

    fn lay_aside(&mut self, what: &str) {
        let now = Timestamp::now().to_zoned_datetime(TimeZone::system());
        match kept::set_aside(&self.path, now.strftime("%Y-%m-%d-%H%M%S")) {
            Ok(aside) => {
                self.note = Some(format!(
                    "{} couldn't be read. It is kept as {}, and the {what} in it aren't shown.",
                    self.path.display(),
                    aside.file_name().unwrap_or_default().display(),
                ));
            }
            Err(error) => self.lock(what, &error),
        }
    }

    fn lock(&mut self, what: &str, error: &io::Error) {
        self.is_locked = true;
        let path = self.path.display();
        self.note = Some(format!(
            "{path} couldn't be read, so it isn't written over, and new {what} are gone when \
             Overterm is closed: {error}"
        ));
    }

    /// What the person should know of it.
    pub(crate) fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    pub(crate) fn write(&self, all: &Value) -> io::Result<()> {
        if self.is_locked {
            return Err(io::Error::other(self.note().unwrap_or_default().to_owned()));
        }
        let mut bytes = serde_json::to_vec_pretty(all)?;
        bytes.push(b'\n');
        kept::write(&self.path, &bytes)
    }
}
