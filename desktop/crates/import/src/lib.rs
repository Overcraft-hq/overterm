//! A person who tries the preview finds what they have in the shipped app:
//! their settings, keys, snippets, layouts and connections, copied into the
//! preview's own folder as it starts.
//!
//! | Module | What |
//! |---|---|
//! | `file` | which files there are, where each lies, and what is in one |
//! | `histories` | the browser's history and the clipboard's, which are SQLite's files |
//! | `source` | the shipped app's folder, which can only be read |
//! | `tabs` | what is open in the shipped app, to be opened here too |
//! | `words` | what is said of it |
//!
//! - **Nothing is written there, ever.** What reads it has no way to.
//! - **A copy that was changed here stays.** One that wasn't follows the shipped
//!   app's: what each copy was like when it was taken is remembered by its hash.
//! - No secret is read. They are in the keychain, under the shipped app's names.

mod file;
mod histories;
mod source;
mod tabs;
#[cfg(test)]
mod tests;
mod words;

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::PathBuf;

use overterm_foundation::write_whole;
use overterm_platform::{App, Folder, Folders, Platform};
use serde_json::{Map, Value};
use sha2::{Digest as _, Sha256};

pub use file::What;
pub use histories::Wishes;
use source::Source;
pub use tabs::Tabs;

/// In the preview's own folder: the hash of each file as it was taken.
const LEDGER: &str = "taken.json";

/// What one start took.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// Nothing had been taken before.
    pub is_first: bool,
    /// Each file, and how much is in it.
    pub files: Vec<(What, usize)>,
    /// What the settings say of agents and of production, a line for each that
    /// isn't as the app has it by itself. At the first start alone: a later one
    /// is held until the person says yes, as any change from outside.
    pub guards: Vec<String>,
    /// Those that are there and can't be read, or not be written here.
    pub problems: Vec<String>,
}

/// How a file here stands to the shipped app's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
    /// The shipped app has none, or none that can be read.
    Alone,
    /// The same as there, or as it was taken: it follows.
    Follows,
    /// Changed here, or made here first. It stays, and Overterm's can be taken
    /// in its place.
    Own,
}

/// How all of them stand, of those that the shipped app has.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Standing {
    pub follow: Vec<What>,
    pub own: Vec<What>,
}

pub struct Import {
    source: Source,
    own: Folders,
    ledger: BTreeMap<String, String>,
    is_first: bool,
}

fn hash(bytes: &[u8]) -> String {
    Sha256::digest(bytes).iter().map(|it| format!("{it:02x}")).collect()
}

impl Import {
    pub fn new(platform: &Platform) -> io::Result<Self> {
        let source = Source::new(platform.folders_of(App::OVERTERM)?);
        let own = platform.folders().clone();
        let ledger = fs::read(own.path(Folder::Support).join(LEDGER));
        let is_first = matches!(&ledger, Err(error) if error.kind() == io::ErrorKind::NotFound);
        // One that can't be read says nothing was taken: then what is here stays.
        let ledger: Map<String, Value> =
            serde_json::from_slice(&ledger.unwrap_or_default()).unwrap_or_default();
        let hashes = ledger.into_iter();
        let hashes = hashes.filter_map(|(name, it)| Some((name, it.as_str()?.to_owned())));
        Ok(Self { source, own, ledger: hashes.collect(), is_first })
    }

    fn own(&self, what: What) -> PathBuf {
        what.path(&self.own)
    }

    /// Takes what is new there and wasn't changed here. It blocks: once, before
    /// anything here is read.
    pub fn at_start(&mut self) -> Taken {
        let mut taken = Taken { is_first: self.is_first, ..Taken::default() };
        for what in What::ALL {
            let theirs = match self.source.read(what) {
                Ok(Some(theirs)) => theirs,
                Ok(None) => continue,
                Err(error) => {
                    taken.problems.push(words::unread(what, &error.to_string()));
                    continue;
                }
            };
            let Some(count) = what.count(&theirs) else {
                taken.problems.push(words::unread(what, "it isn't what it should be"));
                continue;
            };
            let (known, now) = (self.ledger.get(what.name()), hash(&theirs));
            let ours = fs::read(self.own(what));
            let takes = match (&ours, known) {
                (Ok(ours), Some(known)) => hash(ours) == *known && now != *known,
                (Err(error), None) => error.kind() == io::ErrorKind::NotFound,
                // It was here first. Or it was removed here, which is a change.
                _ => false,
            };
            if !takes {
                // The same by another way.
                if ours.is_ok_and(|ours| ours == theirs) {
                    self.ledger.insert(what.name().to_owned(), now);
                }
                continue;
            }
            match write_whole(&self.own(what), &theirs, true) {
                Ok(()) => {
                    self.ledger.insert(what.name().to_owned(), now);
                    if self.is_first && what == What::Settings {
                        taken.guards = file::guards(&theirs);
                    }
                    taken.files.push((what, count));
                }
                Err(error) => taken.problems.push(words::unwritten(what, &error.to_string())),
            }
        }
        if let Err(error) = self.remember() {
            taken.problems.push(words::forgotten(&error.to_string()));
        }
        taken
    }

    /// Nothing is there to remember before the shipped app was ever seen: it may
    /// come later.
    fn remember(&mut self) -> io::Result<()> {
        if self.ledger.is_empty() {
            return Ok(());
        }
        let ledger = serde_json::to_vec_pretty(&self.ledger)?;
        write_whole(&self.own.path(Folder::Support).join(LEDGER), &ledger, true)
    }

    /// What is open in the shipped app, as it wrote it down last. None where it
    /// has written nothing. This isn't kept here: it is asked for.
    pub fn tabs(&self) -> Result<Option<Tabs>, String> {
        let session = self.source.session().map_err(|error| words::untold(&error.to_string()))?;
        let Some(session) = session else { return Ok(None) };
        let tabs = Tabs::of(&session).ok_or_else(|| words::untold("it isn't what it should be"))?;
        Ok(Some(tabs))
    }

    /// Where "Take Overterm's Again" has something to do.
    pub fn stands(&self, what: What) -> Stands {
        let theirs = self.source.read(what).ok().flatten();
        let Some(theirs) = theirs.filter(|it| what.count(it).is_some()) else {
            return Stands::Alone;
        };
        let Ok(ours) = fs::read(self.own(what)) else { return Stands::Own };
        let follows = ours == theirs || self.ledger.get(what.name()) == Some(&hash(&ours));
        if follows { Stands::Follows } else { Stands::Own }
    }

    /// The histories are here only where the person keeps one, and never follow.
    pub fn standing(&self, wishes: &Wishes) -> Standing {
        let mut standing = Standing::default();
        for what in What::ALL {
            match self.stands(what) {
                Stands::Alone => {}
                Stands::Follows => standing.follow.push(what),
                Stands::Own => standing.own.push(what),
            }
        }
        let histories = What::HISTORIES.into_iter();
        standing.own.extend(histories.filter(|it| wishes.has(*it) && self.source.has(*it)));
        standing
    }

    /// Overterm's in the place of the one here, which is kept beside it: where. A
    /// history is taken by [`Import::take_history`].
    pub fn take_again(&mut self, what: What) -> Result<Option<PathBuf>, String> {
        let unread = |why: &str| words::unread(what, why);
        let theirs = self.source.read(what).map_err(|error| unread(&error.to_string()))?;
        let theirs = theirs.ok_or_else(|| unread("it is gone"))?;
        what.count(&theirs).ok_or_else(|| unread("it isn't what it should be"))?;
        let own = self.own(what);
        let unwritten = |error: io::Error| words::unwritten(what, &error.to_string());
        let aside = match fs::read(&own) {
            Ok(ours) => {
                let aside = beside(&own);
                write_whole(&aside, &ours, true).map_err(unwritten)?;
                Some(aside)
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(unwritten(error)),
        };
        write_whole(&own, &theirs, true).map_err(unwritten)?;
        self.ledger.insert(what.name().to_owned(), hash(&theirs));
        self.remember().map_err(|error| words::forgotten(&error.to_string()))?;
        Ok(aside)
    }
}

/// `settings.json` → `settings.before-2026-12-27-163005.json`, a name that is
/// free.
fn beside(file: &std::path::Path) -> PathBuf {
    let stamp = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d-%H%M%S")
        .to_string();
    let stem = file.file_stem().unwrap_or_default().to_string_lossy();
    let name = |more: String| file.with_file_name(format!("{stem}.before-{stamp}{more}.json"));
    let mut names =
        std::iter::once(name(String::new())).chain((2..100).map(|it| name(format!("-{it}"))));
    names.find(|it| !it.exists()).unwrap_or_else(|| name("-100".to_owned()))
}
