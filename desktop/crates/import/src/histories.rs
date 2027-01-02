//! The browser's history and the clipboard's: SQLite's files, which are neither read
//! nor copied as the others are. Both apps write the same tables (the stores say so),
//! and here they are written all the time, so that nothing follows: each is taken
//! once, where there is none here yet, and again only when somebody asks.
//!
//! - **Taken again, theirs comes beside what is here**, and nothing is kept aside: a
//!   copy of an old history would outlive Clear History and the days it is kept.
//! - **Only where the person keeps one here**: [`Wishes`] is what their settings say,
//!   and its limits hold for what comes, too. Copies marked secret come with their
//!   mark, and only where those are kept.
//! - It blocks for as long as the disk needs: never on the interface's thread.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use overterm_browser::history::retention_cutoff;
use overterm_browser::history_store::{self, HistoryStore};
use overterm_clipboard::ClipboardOptions;
use overterm_clipboard::store::{self as clips, ClipboardStore};
use overterm_database_sqlite::file::Connection;
use overterm_platform::{Folder, make_private};

use crate::{Import, Taken, What, words};

/// In this app's own folder, for as long as a copy is being read.
const ASIDE: &str = "Taking";

/// Which histories the person keeps here, and how much of each.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Wishes {
    /// The browser's, for so many days.
    pub pages: Option<i64>,
    /// The clipboard's, as its settings are: nothing where it is off.
    pub clips: ClipboardOptions,
}

impl Wishes {
    pub(crate) fn has(&self, what: What) -> bool {
        match what {
            What::Pages => self.pages.is_some(),
            What::Clips => self.clips.enabled,
            _ => false,
        }
    }
}

/// A folder for this user alone that is gone with this, whatever happened.
struct Aside(PathBuf);

impl Aside {
    fn new(support: &Path) -> io::Result<Self> {
        make_private(support)?;
        // By its real name: SQLite is told to follow no link.
        let aside = Self(fs::canonicalize(support)?.join(ASIDE));
        // One that an app left which ended in the middle.
        aside.clear()?;
        make_private(&aside.0)?;
        Ok(aside)
    }

    fn clear(&self) -> io::Result<()> {
        match fs::remove_dir_all(&self.0) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

impl Drop for Aside {
    fn drop(&mut self) {
        if let Err(error) = self.clear() {
            eprintln!("overterm: {} is left and can be removed: {error}", self.0.display());
        }
    }
}

impl Import {
    /// Where it is here. The shipped app has the clipboard's in a folder of its own.
    pub(crate) fn own_history(&self, what: What) -> PathBuf {
        let name = if what == What::Clips { clips::FILE } else { history_store::FILE };
        self.own.path(Folder::Support).join(name)
    }

    /// How much is in the one here.
    fn has_own(&self, what: What) -> bool {
        let file = self.own_history(what);
        file.exists()
            && match what {
                What::Clips => ClipboardStore::open(file).count(false) > 0,
                _ => HistoryStore::open(file).count() > 0,
            }
    }

    /// Takes the histories that weren't taken yet, where there is none here.
    pub fn histories(&mut self, wishes: &Wishes) -> Taken {
        let mut taken = Taken { is_first: self.is_first, ..Taken::default() };
        let left = Aside(self.own.path(Folder::Support).join(ASIDE));
        drop(left);
        let mut is_new = false;
        for what in What::HISTORIES {
            let is_known = self.ledger.contains_key(what.name());
            if is_known || !wishes.has(what) || !self.source.has(what) {
                continue;
            }
            // Here first: it stays as it is, and is asked about no more.
            if !self.has_own(what) {
                match self.take_history(what, wishes) {
                    Ok(count) => taken.files.push((what, count)),
                    Err(problem) => {
                        taken.problems.push(problem);
                        continue;
                    }
                }
            }
            self.ledger.insert(what.name().to_owned(), "taken".to_owned());
            is_new = true;
        }
        if is_new && let Err(error) = self.remember() {
            taken.problems.push(words::forgotten(&error.to_string()));
        }
        taken
    }

    /// Theirs beside what is here: how much came.
    pub fn take_history(&self, what: What, wishes: &Wishes) -> Result<usize, String> {
        let unread = |why: &str| words::unread(what, why);
        let unwritten = |why: &str| words::unwritten(what, why);
        if !wishes.has(what) {
            return Err(unread("it is off in the settings here"));
        }
        let aside = Aside::new(self.own.path(Folder::Support))
            .map_err(|error| unwritten(&error.to_string()))?;
        let copy = self
            .source
            .copy(what, &aside.0)
            .map_err(|error| unread(&error.to_string()))?
            .ok_or_else(|| unread("it is gone"))?;
        // Opened, SQLite brings the copy to where the last whole change left it.
        let tables: &[&str] = if what == What::Clips { &["clips"] } else { &["pages", "visits"] };
        if !Connection::open_existing(&copy).is_ok_and(|it| it.is_sound(tables)) {
            return Err(unread("it is damaged, or isn't what it should be"));
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let own = self.own_history(what);
        let count = match wishes.pages {
            Some(days) if what == What::Pages => {
                let since = retention_cutoff(days, now.as_secs_f64());
                HistoryStore::open(own).take(&copy, since)
            }
            _ => {
                let (store, keeps) = (ClipboardStore::open(own), &wishes.clips);
                let count = store.take(&copy, keeps.record_secrets);
                store.enforce_limits(
                    keeps.max_items,
                    keeps.retention_days,
                    now.as_secs().cast_signed(),
                );
                count
            }
        };
        count.map_err(|error| unwritten(&error))
    }
}
