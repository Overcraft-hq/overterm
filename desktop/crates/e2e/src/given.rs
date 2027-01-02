//! What a scenario sets up before the app opens: its made-up servers, and the
//! files the app finds at its start.
//!
//! The runner makes the isolated run's folder first and hands it to the
//! scenario's [`Scenario::given`]: a fake listens in it (a socket in its
//! runtime folder) or on the loopback, a settings file or a kubeconfig is
//! written in its home, and what the app has to be told — where the engine is
//! — is [`Given::hand`]ed, by a name of [`overterm_platform::HANDED`]. Then the
//! app opens in that folder with those, so it reaches the fakes and nothing of
//! the person's. The fakes are kept until the app has gone, and a scenario's
//! steps read them back ([`crate::Run::fake`]): what the engine was asked.
//!
//! [`Scenario::given`]: crate::Scenario::given

use std::any::Any;
use std::ffi::{OsStr, OsString};
use std::path::Path;

use overterm_platform::{App, HANDED, Platform};

/// One scenario's ground, made before its app.
pub struct Given {
    /// The folder the app will be isolated in, removed after it unless it was
    /// lent: held for that alone.
    _folder: Folder,
    /// Its path as the app is given it ([`Given::root`]).
    root: std::path::PathBuf,
    /// The same folders as the app's, for a fake to listen in and files to go.
    platform: Platform,
    handed: Vec<(&'static str, OsString)>,
    kept: Vec<Box<dyn Any + Send>>,
}

impl Given {
    /// A fresh folder, nothing in it yet, removed with this.
    pub fn new() -> Result<Given, String> {
        let folder = tempfile::Builder::new()
            .prefix("ot-e2e-")
            .tempdir()
            .map_err(|error| format!("no folder for the run: {error}"))?;
        Given::made(Folder::Own(folder))
    }

    /// In `root`, an empty folder whoever made it removes once the app has
    /// gone: a scenario's app in a process of its own outlives what it is
    /// handed by a moment, and writes its last files then.
    pub fn lent(root: &Path) -> Result<Given, String> {
        Given::made(Folder::Lent(root.to_owned()))
    }

    fn made(folder: Folder) -> Result<Given, String> {
        let path = folder.path();
        // The real path: the app's own folders are, and a socket's has to fit.
        let root = path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let platform = Platform::isolated_in(App::PREVIEW, &root)
            .map_err(|error| format!("no isolated run: {error}"))?;
        let root = given_root(path, &root);
        Ok(Given { _folder: folder, root, platform, handed: Vec::new(), kept: Vec::new() })
    }

    /// The run's folders, as the app will have them: [`overterm_platform::Folder`]'s
    /// home, settings, runtime.
    pub fn platform(&self) -> &Platform {
        &self.platform
    }

    /// The folder the app is isolated in.
    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Tells the app `name` is `value`: where a fake is. Only a name of
    /// [`HANDED`]; any other is refused when the app opens.
    pub fn hand(&mut self, name: &'static str, value: impl Into<OsString>) -> Result<(), String> {
        if !HANDED.contains(&name) {
            return Err(format!("an isolated run is handed only {HANDED:?}, not {name}"));
        }
        self.handed.retain(|(it, _)| *it != name);
        self.handed.push((name, value.into()));
        Ok(())
    }

    /// What the app is handed, for whoever opens it.
    pub fn handed(&self) -> Vec<(&'static str, &OsStr)> {
        self.handed.iter().map(|(name, value)| (*name, value.as_os_str())).collect()
    }

    /// Keeps `fake` serving until the app has gone, for the steps to read. Sent
    /// with the scenario to the thread it runs on, in a real window.
    pub fn keep<T: Any + Send>(&mut self, fake: T) {
        self.kept.push(Box::new(fake));
    }

    /// The kept one of this type, the first.
    pub fn fake<T: Any>(&self) -> Option<&T> {
        self.kept.iter().find_map(|it| it.downcast_ref::<T>())
    }
}

enum Folder {
    Own(tempfile::TempDir),
    Lent(std::path::PathBuf),
}

/// The folder as the app is given it. On Windows its real path, the long
/// names and no `\\?\` in front: the temporary folder is a short name there
/// (`C:\Users\RUNNER~1`), and a shell says where it is in long ones, so a
/// panel that follows the tab's folder saw it move once the shell had started,
/// and dropped what it was in the middle of (Overgit's question). Elsewhere it
/// stays as it was made.
fn given_root(made: &Path, real: &Path) -> std::path::PathBuf {
    if cfg!(windows) {
        let text = real.to_string_lossy();
        let plain = text.strip_prefix(r"\\?\").filter(|it| it.as_bytes().get(1) == Some(&b':'));
        if let Some(plain) = plain {
            return plain.into();
        }
        return real.to_owned();
    }
    made.to_owned()
}

impl Folder {
    fn path(&self) -> &Path {
        match self {
            Folder::Own(own) => own.path(),
            Folder::Lent(path) => path,
        }
    }
}
