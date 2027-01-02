//! The files: `settings.json` and `keybindings.json`, which the person writes, and
//! beside them what they last confirmed of the security settings.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use overterm_platform::{Folder, Platform};
use overterm_settings::store::Files;
use overterm_settings::value::Value;
use overterm_settings::{history, read};

use super::keys::Keys;
use super::words::Fault;
use crate::kept::write;

pub const FILE: &str = "settings.json";
pub const KEYS: &str = "keybindings.json";
const CONFIRMED: &str = "settings-confirmed.json";
/// In that file, beside the settings: [`Disk::unclear`]. The store passes over it.
const UNCLEAR: &str = "marks.notUnderstood";
/// Switches that only this app has. The list of settings is made from the Swift app's,
/// and has no place for them yet: the settings page can't show them.
pub(super) const OWN: [&str; 1] = [overterm_notify::SAYS_WHAT];
/// A larger one is no settings file.
const LARGEST: u64 = 4 << 20;

pub(super) struct Disk {
    platform: Platform,
    folder: PathBuf,
    /// As it was read last: what holds when it can't be read any more.
    last: RefCell<Option<String>>,
    /// Why it couldn't be, the last time.
    fault: RefCell<Option<Fault>>,
    /// It was read and made sense once, or something confirmed is kept.
    is_known: Cell<bool>,
    /// The keys as they last made sense.
    keys: RefCell<Keys>,
    /// Those of [`OWN`] that the file sets, as it last made sense.
    own: RefCell<Vec<(&'static str, Value)>>,
    /// The marks that nobody could understand, as they stood in the file. The store takes
    /// such a one for nothing, so it doesn't notice that somebody takes it away.
    unclear: RefCell<BTreeMap<String, String>>,
}

impl Disk {
    /// The app's own folder, which an isolated run has its own of.
    pub fn new(platform: &Platform) -> Self {
        let folder = platform.folders().path(Folder::Settings).to_owned();
        let (last, fault, is_known, keys, own) = Default::default();
        let kept = text(&folder.join(CONFIRMED)).ok().flatten();
        let unclear = RefCell::new(kept.map(|it| unclear_in(&it)).unwrap_or_default());
        Self { platform: platform.clone(), folder, last, fault, is_known, keys, own, unclear }
    }

    pub fn file(&self) -> PathBuf {
        self.folder.join(FILE)
    }

    pub fn fault(&self) -> Option<Fault> {
        self.fault.borrow().clone()
    }

    /// The keys the person chose, what is wrong with their file, and its text as
    /// it was read (None: there is none, or it couldn't be read).
    pub fn keys(&self) -> (Keys, Option<Fault>, Option<String>) {
        let (fault, read) = match text(&self.folder.join(KEYS)) {
            Ok(text) => {
                let (keys, fault) = Keys::read(text.as_deref().unwrap_or(""));
                if let Some(keys) = keys {
                    self.keys.replace(keys);
                }
                (fault, text)
            }
            Err(why) => (Some(Fault::unread(&why)), None),
        };
        (self.keys.borrow().clone(), fault, read)
    }

    /// keybindings.json written whole: the settings page's keys.
    pub fn write_keys(&self, text: &str) -> io::Result<()> {
        self.write(KEYS, text)
    }

    /// What the file sets of [`OWN`], and what is wrong with that.
    pub fn own(&self) -> (Vec<(&'static str, Value)>, Vec<String>) {
        let text = self.last.borrow();
        let mut wrong = Vec::new();
        if let Ok(object) = read::object(text.as_deref().unwrap_or("")) {
            let set = OWN.iter().filter_map(|key| {
                let value = Value::from_json(object.get(*key)?);
                let value = value.filter(|it| it.as_bool().is_some());
                if value.is_none() {
                    wrong.push(format!("\"{key}\" must be true or false; its default applies."));
                }
                Some((*key, value?))
            });
            let set = set.collect();
            self.own.replace(set);
        }
        (self.own.borrow().clone(), wrong)
    }

    pub fn is_known(&self) -> bool {
        self.is_known.get()
    }

    /// The file as it was read last.
    pub fn last(&self) -> Option<String> {
        self.last.borrow().clone()
    }

    /// The marks that nobody could understand, until the person has said what holds in
    /// their place, by [`Settings::set`](super::Settings::set) or by Keep. That the app has
    /// written the file says nothing: a file of one line is made anew from what holds.
    pub fn unclear(&self) -> BTreeMap<String, String> {
        self.unclear.borrow().clone()
    }

    /// Keeps them for the next start too.
    pub fn set_unclear(&self, unclear: BTreeMap<String, String>) {
        if *self.unclear.borrow() == unclear {
            return;
        }
        self.unclear.replace(unclear);
        self.keep(&text(&self.folder.join(CONFIRMED)).ok().flatten().unwrap_or_default());
    }

    /// What is confirmed, and beside it what couldn't be understood.
    fn keep(&self, confirmed: &str) {
        // Of a file that couldn't be read nothing is confirmed. Written down it
        // would say, the next time, that nothing had been marked.
        if !self.is_known() {
            return;
        }
        let mut object = read::object(confirmed).unwrap_or_default();
        object.remove(UNCLEAR);
        let unclear = self.unclear.borrow();
        if !unclear.is_empty() {
            object.insert(UNCLEAR.to_owned(), serde_json::json!(*unclear));
        }
        let written = serde_json::to_string_pretty(&object).map_err(io::Error::from);
        if let Err(error) = written.and_then(|text| self.write(CONFIRMED, &(text + "\n"))) {
            eprintln!("overterm: {CONFIRMED} couldn't be written: {error}");
        }
    }

    pub fn is_whole(&self) -> bool {
        read::object(self.last.borrow().as_deref().unwrap_or("")).is_ok()
    }

    /// Where a change to the files is heard of: their folder, and those of what they
    /// are links to, as with a person's dotfiles. Made, to be listened to.
    pub fn folders(&self) -> BTreeSet<PathBuf> {
        let _ = self.platform.folders().make(Folder::Settings);
        let real = [FILE, KEYS].into_iter().filter_map(|name| {
            let file = self.folder.join(name).canonicalize().ok()?;
            Some(file.parent()?.to_owned())
        });
        let home = self.platform.folders().path(Folder::Home).canonicalize().ok();
        // Never home itself nor what it is in: everything happens there.
        let is_home = |it: &PathBuf| home.as_ref().is_some_and(|home| home.starts_with(it));
        let own = self.folder.canonicalize().ok();
        own.into_iter().chain(real.filter(|it| !is_home(it))).collect()
    }

    /// The whole of it or nothing. A link stays one, and who may read the file
    /// stays who could.
    fn write(&self, name: &str, text: &str) -> io::Result<()> {
        self.platform.folders().make(Folder::Settings)?;
        let file = self.folder.join(name);
        let file = file.canonicalize().unwrap_or(file);
        let may = fs::metadata(&file).ok().map(|it| it.permissions());
        write(&file, |new| {
            new.write_all(text.as_bytes())?;
            may.map_or(Ok(()), |may| new.set_permissions(may))
        })
    }
}

fn unclear_in(confirmed: &str) -> BTreeMap<String, String> {
    let object = read::object(confirmed).unwrap_or_default();
    let all = object.get(UNCLEAR).and_then(|it| it.as_object()).into_iter().flatten();
    all.filter_map(|(key, text)| Some((key.clone(), text.as_str()?.to_owned()))).collect()
}

/// A setting as it stands in `text`. `Err` where that is no settings file.
pub(super) fn stands(text: &str, key: &str) -> Result<Option<String>, ()> {
    read::object(text).map(|it| it.get(key).map(ToString::to_string)).map_err(|_| ())
}

/// None where there is none.
fn text(file: &Path) -> Result<Option<String>, String> {
    let failed = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => Ok(None),
        _ => Err(format!("it can't be read: {error}")),
    };
    // Before it is opened: a pipe would be waited for.
    match fs::metadata(file) {
        Ok(it) if !it.is_file() => return Err("it is no file".into()),
        Ok(it) if it.len() > LARGEST => return Err("it is larger than 4 MB".into()),
        Ok(_) => {}
        Err(error) => return failed(error),
    }
    let mut bytes = Vec::new();
    match File::open(file).and_then(|file| file.take(LARGEST).read_to_end(&mut bytes)) {
        Ok(_) => String::from_utf8(bytes).map(Some).map_err(|_| "it isn't UTF-8".into()),
        Err(error) => failed(error),
    }
}

impl Files for Disk {
    fn settings(&self) -> Option<String> {
        match text(&self.file()) {
            Ok(text) => {
                self.fault.take();
                if read::object(text.as_deref().unwrap_or("")).is_ok() {
                    self.is_known.set(true);
                }
                self.last.replace(text);
            }
            Err(why) => {
                self.fault.replace(Some(Fault::unread(&why)));
            }
        }
        self.last.borrow().clone()
    }

    fn write_settings(&mut self, text: &str) -> bool {
        if let Err(error) = self.write(FILE, text) {
            self.fault.replace(Some(Fault::unwritten(&error.to_string())));
            return false;
        }
        self.last.replace(Some(text.to_owned()));
        true
    }

    fn confirmed(&self) -> Option<String> {
        let text = text(&self.folder.join(CONFIRMED)).ok().flatten()?;
        if read::object(&text).is_ok() {
            self.is_known.set(true);
        }
        Some(text)
    }

    fn write_confirmed(&mut self, text: &str) {
        self.keep(text);
    }

    fn add_history(&mut self, events: &[history::Event]) {
        let file = self.folder.join(history::FILE);
        let existing = match text(&file) {
            Ok(text) => text.unwrap_or_default(),
            // What can't be read isn't written over.
            Err(why) => return eprintln!("overterm: {} couldn't be read: {why}", history::FILE),
        };
        let text = history::appended(&existing, events, history::LIMIT);
        // Made anew for the user alone, as the Swift app makes it.
        let made = self.platform.folders().make(Folder::Settings);
        let written = made.and_then(|_| write(&file, |new| new.write_all(text.as_bytes())));
        if let Err(error) = written {
            eprintln!("overterm: {} couldn't be written: {error}", history::FILE);
        }
    }
}

/// The security settings' history as it is now, read beside the interface.
pub(super) fn history(folder: &Path) -> history::Reading {
    match text(&folder.join(history::FILE)) {
        Ok(text) => history::read(Ok(text.as_deref())),
        Err(_) => history::read(Err(())),
    }
}
