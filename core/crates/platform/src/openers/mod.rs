//! The programs on this computer that open a file: which there are, and one of them
//! started with it.
//!
//! - **macOS**: Launch Services; `open` starts one.
//! - **Linux**: the desktop entries of freedesktop.org and what `mimeapps.list` says of
//!   them, read here. One that needs a terminal isn't among them.
//! - **Windows**: its own "Open with" dialog, which has the list and remembers what
//!   was chosen ([`Openers::ask_the_system`]). There is no list of ours.
//!
//! A program that is started so is the person's: it isn't ended with the app. An
//! isolated run knows only what a test gives it, and starts nothing.
//!
//! All of it blocks.

#[cfg(any(target_os = "linux", all(test, unix)))]
#[cfg_attr(not(target_os = "linux"), allow(dead_code, reason = "its tests run elsewhere too"))]
mod freedesktop;
#[cfg(target_os = "macos")]
mod macos;

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

/// A program that opens files.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opener {
    /// What the system knows it by, wherever it is: `dev.zed.Zed`.
    pub id: String,
    /// As its own people call it.
    pub name: String,
    /// The app on a Mac, its desktop entry on Linux.
    pub place: PathBuf,
}

/// Those for a file, in the order to show them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Offered {
    pub all: Vec<Opener>,
    /// The one of them that the system would take.
    pub default: Option<String>,
}

#[derive(Debug, thiserror::Error)]
#[error("{name} couldn't be started: {why}")]
pub struct NotOpened {
    pub name: String,
    pub why: String,
}

/// Editors of code come first where they are installed, in this order, whether or not
/// they say that a file's kind is theirs: a `Makefile` is still code.
const EDITORS: &[&str] = &[
    "com.microsoft.VSCode",
    "com.microsoft.VSCodeInsiders",
    // Cursor's.
    "com.todesktop.230313mzl4w4u92",
    "com.exafunction.windsurf",
    "com.google.antigravity",
    "dev.zed.Zed",
    "com.apple.dt.Xcode",
    "com.sublimetext.4",
    "com.panic.Nova",
    "com.barebones.bbedit",
    "com.jetbrains.intellij",
    "com.jetbrains.intellij.ce",
    "com.jetbrains.WebStorm",
    "com.jetbrains.pycharm",
    "com.jetbrains.pycharm.ce",
    "com.jetbrains.goland",
    "com.jetbrains.CLion",
    "com.jetbrains.rider",
    "com.jetbrains.PhpStorm",
    "com.jetbrains.rustrover",
    "com.jetbrains.datagrip",
    // On Linux.
    "code.desktop",
    "code-insiders.desktop",
    "cursor.desktop",
    "windsurf.desktop",
    "dev.zed.Zed.desktop",
    "sublime_text.desktop",
    "org.gnome.TextEditor.desktop",
    "org.gnome.gedit.desktop",
    "org.kde.kate.desktop",
];

/// What shows a file in its folder, as the system calls it.
pub const REVEALS: &str = if cfg!(target_os = "macos") {
    "Finder"
} else if cfg!(windows) {
    "File Explorer"
} else {
    "the file manager"
};

/// From [`Platform::openers`](crate::Platform::openers). Clones are the same one.
#[derive(Clone, Debug)]
pub struct Openers(Where);

#[derive(Clone, Debug)]
enum Where {
    System,
    MadeUp(Arc<Mutex<MadeUp>>),
}

/// What an isolated run has in their place.
#[derive(Debug, Default)]
struct MadeUp {
    offered: Offered,
    opened: Vec<(PathBuf, String)>,
    revealed: Vec<PathBuf>,
}

impl Openers {
    pub(crate) fn system() -> Self {
        Self(Where::System)
    }

    pub(crate) fn made_up() -> Self {
        Self(Where::MadeUp(Arc::default()))
    }

    /// Those that open `file`: the editors, the system's own choice, and the others by
    /// their names. `own` is the app that asks, which isn't offered.
    pub fn of(&self, file: &Path, own: &str) -> Offered {
        let (editors, offered) = match &self.0 {
            Where::MadeUp(made_up) => (Vec::new(), lock(made_up).offered.clone()),
            Where::System => system::of(file, EDITORS),
        };
        ordered(editors, offered, own)
    }

    /// The one that is called so, if it is still here.
    pub fn named(&self, id: &str) -> Option<Opener> {
        match &self.0 {
            Where::MadeUp(made_up) => {
                lock(made_up).offered.all.iter().find(|it| it.id == id).cloned()
            }
            Where::System => system::named(id),
        }
    }

    /// The one at a place that the person chose, a Mac's `Zed.app`.
    pub fn at(&self, place: &Path) -> Option<Opener> {
        match &self.0 {
            Where::MadeUp(made_up) => {
                lock(made_up).offered.all.iter().find(|it| it.place == place).cloned()
            }
            Where::System => system::at(place),
        }
    }

    /// Starts it with the file, or has it open that if it runs.
    pub fn open(&self, file: &Path, with: &Opener) -> Result<(), NotOpened> {
        match &self.0 {
            Where::MadeUp(made_up) => {
                lock(made_up).opened.push((file.to_owned(), with.id.clone()));
                Ok(())
            }
            Where::System => {
                system::open(file, with).map_err(|why| NotOpened { name: with.name.clone(), why })
            }
        }
    }

    /// Shows the file selected in the system's file manager: Finder, Explorer, or the
    /// desktop's own (its `FileManager1`, else the folder opened).
    pub fn reveal(&self, file: &Path) -> Result<(), NotOpened> {
        match &self.0 {
            Where::MadeUp(made_up) => {
                lock(made_up).revealed.push(file.to_owned());
                Ok(())
            }
            Where::System => {
                system::reveal(file).map_err(|why| NotOpened { name: REVEALS.into(), why })
            }
        }
    }

    /// In an isolated run: what would have been shown in the file manager.
    ///
    /// # Panics
    /// With the person's own.
    pub fn revealed(&self) -> Vec<PathBuf> {
        lock(self.of_the_run()).revealed.clone()
    }

    /// Whether the system asks itself which one it is to be, and there is no list.
    pub fn asks_itself(&self) -> bool {
        cfg!(windows) && matches!(self.0, Where::System)
    }

    /// Has the system ask, where it does.
    pub fn ask_the_system(&self, file: &Path) -> Result<(), NotOpened> {
        let failed = |why: String| NotOpened { name: "Open with".into(), why };
        match &self.0 {
            Where::MadeUp(_) => Ok(()),
            Where::System => system::ask(file).map_err(failed),
        }
    }

    /// In an isolated run: what is installed here.
    ///
    /// # Panics
    /// With the person's own.
    pub fn install(&self, offered: Offered) {
        lock(self.of_the_run()).offered = offered;
    }

    /// In an isolated run: what would have been opened with what, by its id.
    ///
    /// # Panics
    /// With the person's own.
    pub fn opened(&self) -> Vec<(PathBuf, String)> {
        lock(self.of_the_run()).opened.clone()
    }

    fn of_the_run(&self) -> &Mutex<MadeUp> {
        match &self.0 {
            Where::MadeUp(made_up) => made_up,
            Where::System => panic!("only an isolated run is given its programs"),
        }
    }
}

fn lock(made_up: &Mutex<MadeUp>) -> std::sync::MutexGuard<'_, MadeUp> {
    made_up.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One of each, the first that was found: two copies of a program are one.
fn ordered(editors: Vec<Opener>, offered: Offered, own: &str) -> Offered {
    let Offered { mut all, default } = offered;
    all.sort_by_key(|it| (default.as_ref() != Some(&it.id), it.name.to_lowercase()));
    let mut seen: HashSet<String> = [own.to_owned()].into();
    let all: Vec<_> =
        editors.into_iter().chain(all).filter(|it| seen.insert(it.id.clone())).collect();
    let default = default.filter(|id| all.iter().any(|it| it.id == *id));
    Offered { all, default }
}

#[cfg(target_os = "linux")]
use freedesktop as system;
#[cfg(target_os = "macos")]
use macos as system;

#[cfg(windows)]
mod system {
    use std::ffi::OsString;
    use std::os::windows::process::CommandExt as _;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use super::{Offered, Opener};
    use crate::win32::plain;

    pub fn of(_: &Path, _: &[&str]) -> (Vec<Opener>, Offered) {
        (Vec::new(), Offered::default())
    }

    pub fn named(_: &str) -> Option<Opener> {
        None
    }

    pub fn at(_: &Path) -> Option<Opener> {
        None
    }

    pub fn open(_: &Path, _: &Opener) -> Result<(), String> {
        Err("Windows is asked for one".into())
    }

    /// Explorer reads `/select,` and the path as one argument of its own line.
    pub fn reveal(file: &Path) -> Result<(), String> {
        let windows = std::env::var_os("SystemRoot").map_or("C:\\Windows".into(), PathBuf::from);
        let mut line = OsString::from("/select,\"");
        line.push(plain(file));
        line.push("\"");
        let started = Command::new(windows.join("explorer.exe"))
            .raw_arg(line)
            .spawn()
            .map_err(|error| error.to_string());
        started.map(drop)
    }

    /// `rundll32` hands on the rest of its line as it is, so the path stands in it
    /// without quotes, also one with spaces.
    pub fn ask(file: &Path) -> Result<(), String> {
        let windows = std::env::var_os("SystemRoot").map_or("C:\\Windows".into(), PathBuf::from);
        let mut line = OsString::from("shell32.dll,OpenAs_RunDLL ");
        line.push(plain(file));
        let started = Command::new(windows.join("System32").join("rundll32.exe"))
            .raw_arg(line)
            .spawn()
            .map_err(|error| error.to_string());
        started.map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn one(id: &str, name: &str) -> Opener {
        Opener { id: id.into(), name: name.into(), place: format!("/apps/{id}").into() }
    }

    fn ids(offered: &Offered) -> Vec<&str> {
        offered.all.iter().map(|it| &*it.id).collect()
    }

    #[test]
    fn editors_first_then_the_systems_then_by_name() {
        let (zed, code) = (one("dev.zed.Zed", "Zed"), one("com.microsoft.VSCode", "Code"));
        let others = [
            one("b", "beta"),
            one("a", "Alpha"),
            zed.clone(),
            one("own", "Overterm"),
            one("d", "Delta"),
        ];
        let offered = Offered { all: others.into(), default: Some("d".into()) };
        let editors = vec![code, zed];
        let offered = ordered(editors, offered, "own");
        let expected = ["com.microsoft.VSCode", "dev.zed.Zed", "d", "a", "b"];
        assert_eq!((ids(&offered), offered.default.as_deref()), (expected.into(), Some("d")));
        // The app itself is the system's: it is none.
        let own = Offered { all: vec![one("own", "Overterm")], default: Some("own".into()) };
        assert_eq!(ordered(Vec::new(), own, "own"), Offered::default());
    }

    #[test]
    fn an_isolated_run_starts_nothing() {
        let openers = Openers::made_up();
        let file = Path::new("/work/a.rs");
        assert_eq!(openers.of(file, "own"), Offered::default());
        let zed = one("dev.zed.Zed", "Zed");
        openers.install(Offered { all: vec![zed.clone()], default: None });
        assert_eq!(openers.named("dev.zed.Zed"), Some(zed.clone()));
        assert_eq!(openers.at(&zed.place), Some(zed.clone()));
        openers.open(file, &zed).unwrap();
        assert_eq!(openers.opened(), [(file.to_owned(), "dev.zed.Zed".to_owned())]);
        openers.ask_the_system(file).unwrap();
        assert!(!openers.asks_itself());
        openers.reveal(file).unwrap();
        assert_eq!(openers.revealed(), [file.to_owned()]);
    }
}
