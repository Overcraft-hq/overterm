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
    /// The folder the app will be isolated in, removed after it.
    folder: tempfile::TempDir,
    /// The same folders as the app's, for a fake to listen in and files to go.
    platform: Platform,
    handed: Vec<(&'static str, OsString)>,
    kept: Vec<Box<dyn Any>>,
}

impl Given {
    /// A fresh folder, nothing in it yet.
    pub fn new() -> Result<Given, String> {
        let folder = tempfile::Builder::new()
            .prefix("ot-e2e-")
            .tempdir()
            .map_err(|error| format!("no folder for the run: {error}"))?;
        // The real path: the app's own folders are, and a socket's has to fit.
        let root = folder.path().canonicalize().unwrap_or_else(|_| folder.path().to_owned());
        let platform = Platform::isolated_in(App::PREVIEW, &root)
            .map_err(|error| format!("no isolated run: {error}"))?;
        Ok(Given { folder, platform, handed: Vec::new(), kept: Vec::new() })
    }

    /// The run's folders, as the app will have them: [`overterm_platform::Folder`]'s
    /// home, settings, runtime.
    pub fn platform(&self) -> &Platform {
        &self.platform
    }

    /// The folder the app is isolated in.
    pub fn root(&self) -> &Path {
        self.folder.path()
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

    /// Keeps `fake` serving until the app has gone, for the steps to read.
    pub fn keep<T: Any>(&mut self, fake: T) {
        self.kept.push(Box::new(fake));
    }

    /// The kept one of this type, the first.
    pub fn fake<T: Any>(&self) -> Option<&T> {
        self.kept.iter().find_map(|it| it.downcast_ref::<T>())
    }
}
