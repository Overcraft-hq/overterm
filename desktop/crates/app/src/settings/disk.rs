//! The two files: `settings.json`, which the person writes too, and beside it
//! what they last confirmed of the security settings.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::{Path, PathBuf};

use overterm_platform::{Folder, Platform};
use overterm_settings::read;
use overterm_settings::store::Files;

use super::words::Fault;
use crate::kept::write;

const FILE: &str = "settings.json";
const CONFIRMED: &str = "settings-confirmed.json";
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
}

impl Disk {
    /// The app's own folder, which an isolated run has its own of.
    pub fn new(platform: &Platform) -> Self {
        let folder = platform.folders().path(Folder::Settings).to_owned();
        let (last, fault) = Default::default();
        Self { platform: platform.clone(), folder, last, fault, is_known: Cell::new(false) }
    }

    pub fn file(&self) -> PathBuf {
        self.folder.join(FILE)
    }

    pub fn fault(&self) -> Option<Fault> {
        self.fault.borrow().clone()
    }

    pub fn is_known(&self) -> bool {
        self.is_known.get()
    }

    /// Where a change to the file is heard of: its folder, and that of what it
    /// is a link to, as with a person's dotfiles. Made, to be listened to.
    pub fn folders(&self) -> BTreeSet<PathBuf> {
        let _ = self.platform.folders().make(Folder::Settings);
        let real = self.file().canonicalize().ok();
        let real = real.and_then(|file| file.parent().map(Path::to_owned));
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
        let written = self.write(FILE, text);
        if let Err(error) = &written {
            self.fault.replace(Some(Fault::unwritten(&error.to_string())));
        }
        written.is_ok()
    }

    fn confirmed(&self) -> Option<String> {
        let text = text(&self.folder.join(CONFIRMED)).ok().flatten()?;
        if read::object(&text).is_ok() {
            self.is_known.set(true);
        }
        Some(text)
    }

    fn write_confirmed(&mut self, text: &str) {
        // Of a file that couldn't be read nothing is confirmed. Written down it
        // would say, the next time, that nothing had been marked.
        if !self.is_known() {
            return;
        }
        if let Err(error) = self.write(CONFIRMED, text) {
            eprintln!("overterm: {CONFIRMED} couldn't be written: {error}");
        }
    }
}
