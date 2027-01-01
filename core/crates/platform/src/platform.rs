use std::ffi::{OsStr, OsString};
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::awake::Awake;
use crate::environment;
use crate::folders::{App, Folder, Folders};
use crate::openers::Openers;
use crate::private;
use crate::process::Environment;
use crate::secrets::{MemorySecrets, SecretStore, system_secrets};
use crate::secure_input::SecureInput;
use crate::trash::Trash;
use crate::watch::Watchers;

/// Set to anything but `0`, this run is isolated: `1` in a folder of its own
/// that goes with it, or a full path in that folder, which stays. An isolated
/// run hands it to its children, so an Overterm among them is in it too.
pub const ISOLATED: &str = "OVERTERM_ISOLATED";

/// What a harness hands an isolated run, by name: where its made-up servers
/// are, the stand-ins it runs for a tool. An isolated run reaches no engine but
/// `OVERTERM_DOCKER_HOST`'s and runs no `docker` but `OVERTERM_DOCKER_CLI`'s;
/// without them it reaches none. They stay in its environment
/// ([`Platform::environment`]), taken from the program's own when it is started
/// isolated, or handed in by [`Platform::isolated_handed`]. Never read in the
/// person's run. To add one, say here what reads it. `OVERTERM_UPDATE_PORT`
/// is the port on 127.0.0.1 of a stand-in for GitHub's releases, the only one
/// the update check asks in an isolated run (the app's `updates`).
/// `OVERTERM_GH` is a stand-in for the GitHub CLI, an absolute path to a file,
/// which an isolated run runs in place of any gh (`overterm-github`'s `Gh::find`).
pub const HANDED: &[&str] = &[
    "OVERTERM_DOCKER_HOST",
    "OVERTERM_DOCKER_CLI",
    "OVERTERM_XCRUN",
    "OVERTERM_UPDATE_PORT",
    "OVERTERM_GH",
];

/// What is the person's: their folders, their secrets, their trash and their
/// environment. Or, isolated, none of it: one switch turns all of them, so a
/// test or a scenario can't reach the person's by forgetting one.
///
/// Every crate is handed this (or one of its parts) and asks nothing else:
/// not `HOME`, not `env::temp_dir()`. Clones are the same one.
#[derive(Clone)]
pub struct Platform(Arc<Inner>);

struct Inner {
    app: App,
    folders: Folders,
    secrets: OnceLock<Arc<dyn SecretStore>>,
    /// None in an isolated run, and where there is none.
    secure_input: Option<SecureInput>,
    watchers: Watchers,
    openers: Openers,
    isolated: Option<Isolated>,
}

struct Isolated {
    root: PathBuf,
    /// What its harness handed it, of [`HANDED`].
    handed: Vec<(&'static str, OsString)>,
    /// Removes `root` at the end, when it was made here.
    own: Option<tempfile::TempDir>,
}

/// Windows removes no folder that a program was started in or has a file open
/// in, and one that was told to end a moment ago takes another to be gone.
impl Drop for Isolated {
    fn drop(&mut self) {
        let Some(own) = self.own.take_if(|_| cfg!(windows)) else { return };
        let folder = own.keep();
        for _ in 0..250 {
            match std::fs::remove_dir_all(&folder) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                _ => return,
            }
        }
    }
}

impl Platform {
    /// What the app's `main` calls: isolated if [`ISOLATED`] says so, else
    /// the person's.
    pub fn from_environment(app: App) -> io::Result<Self> {
        match std::env::var_os(ISOLATED) {
            Some(value) if value == "0" || value.is_empty() => Self::the_persons(app),
            Some(value) if Path::new(&value).is_absolute() => {
                let root = Path::new(&value);
                private::make(root)?;
                Self::in_a_folder(app, root.to_owned(), None, handed_here())
            }
            Some(_) => {
                let own = tempfile::Builder::new().prefix("ot-").tempdir()?;
                let root = own.path().to_owned();
                Self::in_a_folder(app, root, Some(own), handed_here())
            }
            None => Self::the_persons(app),
        }
    }

    /// The person's own. Refused in a test (`cargo test` runs programs from
    /// the build folder's `build` or `deps`), whatever crate's it is.
    pub fn the_persons(app: App) -> io::Result<Self> {
        if is_a_test() {
            return Err(io::Error::new(
                io::ErrorKind::PermissionDenied,
                "a test may not use the person's folders and secrets: Platform::isolated",
            ));
        }
        let folders = Folders::of_the_person(app)?;
        Ok(Self(Arc::new(Inner {
            app,
            folders,
            secrets: OnceLock::new(),
            secure_input: SecureInput::system(),
            watchers: Watchers::default(),
            openers: Openers::system(),
            isolated: None,
        })))
    }

    /// A folder of its own in the temporary one, removed with the last clone.
    pub fn isolated(app: App) -> io::Result<Self> {
        let own = tempfile::Builder::new().prefix("ot-").tempdir()?;
        let root = own.path().to_owned();
        Self::in_a_folder(app, root, Some(own), Vec::new())
    }

    /// In `root`, which stays: a harness prepared it, or looks into it after.
    pub fn isolated_in(app: App, root: &Path) -> io::Result<Self> {
        Self::isolated_handed(app, root, &[])
    }

    /// The same, handed where its harness's made-up servers are: names of
    /// [`HANDED`] alone, any other refused.
    pub fn isolated_handed(app: App, root: &Path, handed: &[(&str, &OsStr)]) -> io::Result<Self> {
        let mut kept = Vec::new();
        for (name, value) in handed {
            let Some(known) = HANDED.iter().find(|it| *it == name) else {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("an isolated run is handed only {HANDED:?}, not {name}"),
                ));
            };
            kept.push((*known, (*value).to_owned()));
        }
        private::make(root)?;
        Self::in_a_folder(app, root.to_owned(), None, kept)
    }

    fn in_a_folder(
        app: App,
        root: PathBuf,
        own: Option<tempfile::TempDir>,
        handed: Vec<(&'static str, OsString)>,
    ) -> io::Result<Self> {
        // The real path: what a watcher reports.
        let root = if cfg!(windows) { root } else { root.canonicalize()? };
        let folders = Folders::under(&root, app);
        private::make(folders.path(Folder::Home))?;
        Ok(Self(Arc::new(Inner {
            app,
            folders,
            secrets: OnceLock::new(),
            secure_input: None,
            watchers: Watchers::default(),
            openers: Openers::made_up(),
            isolated: Some(Isolated { root, handed, own }),
        })))
    }

    pub fn app(&self) -> App {
        self.0.app
    }

    pub fn is_isolated(&self) -> bool {
        self.0.isolated.is_some()
    }

    /// Whether a page the person allowed may have this computer's location:
    /// the web engine asks the system for it (on a Mac WebKit, through Core
    /// Location, which asks the person once for the app). An isolated run and
    /// a test never share it: the page is refused whatever was decided.
    pub fn shares_location(&self) -> bool {
        !self.is_isolated()
    }

    pub fn folders(&self) -> &Folders {
        &self.0.folders
    }

    /// Another app's, to read: the Swift app's, from a preview beside it. In
    /// an isolated run they are in its folder too.
    pub fn folders_of(&self, app: App) -> io::Result<Folders> {
        match &self.0.isolated {
            Some(isolated) => Ok(Folders::under(&isolated.root, app)),
            None => Folders::of_the_person(app),
        }
    }

    /// The system's store, or in an isolated run one in memory, empty at its
    /// start. Nothing is asked of the system before the first secret is.
    pub fn secrets(&self) -> Arc<dyn SecretStore> {
        let make = || -> Arc<dyn SecretStore> {
            if self.is_isolated() { Arc::new(MemorySecrets::new()) } else { system_secrets() }
        };
        self.0.secrets.get_or_init(make).clone()
    }

    /// What keeps typing from other programs, where the system has it. An
    /// isolated run has none: it would take the keyboard from every app the
    /// person is using.
    pub fn secure_input(&self) -> Option<&SecureInput> {
        self.0.secure_input.as_ref()
    }

    /// What keeps the computer awake, where the system has it: for the one in the app
    /// that says when. An isolated run has none.
    pub fn awake(&self) -> Option<Awake> {
        if self.is_isolated() { None } else { Awake::system() }
    }

    /// The system's clipboard, for its history, where the system lets it be
    /// watched. An isolated run has none: it never reads what the person copied.
    pub fn pasteboard(&self) -> Option<crate::pasteboard::Pasteboard> {
        if self.is_isolated() { None } else { crate::pasteboard::Pasteboard::system() }
    }

    /// What takes a key from every app. An isolated run has none: no key of
    /// the person's is taken by a test.
    pub fn hot_keys(&self) -> Option<crate::hot_key::HotKeys> {
        (!self.is_isolated()).then(crate::hot_key::HotKeys::system)
    }

    /// The watchers that whoever follows the same folder shares.
    pub fn watchers(&self) -> &Watchers {
        &self.0.watchers
    }

    /// Whether the person asked the system for less motion. None where that isn't known,
    /// and in an isolated run. It doesn't wait.
    pub fn reduces_motion(&self) -> Option<bool> {
        if self.is_isolated() { None } else { crate::motion::is_reduced() }
    }

    /// Whether the person asked the system for more contrast. None where that isn't
    /// known, and in an isolated run. It doesn't wait.
    pub fn increases_contrast(&self) -> Option<bool> {
        if self.is_isolated() { None } else { crate::motion::is_more_contrast() }
    }

    /// Whether the person asked the system to say what colour says otherwise too
    /// (macOS's Differentiate Without Colour). None where that isn't known, and in
    /// an isolated run. It doesn't wait.
    pub fn differentiates_without_colour(&self) -> Option<bool> {
        if self.is_isolated() { None } else { crate::motion::is_without_colour() }
    }

    /// The programs that open files, or in an isolated run those that a test installs.
    pub fn openers(&self) -> &Openers {
        &self.0.openers
    }

    /// The system's trash, or in an isolated run a folder of its own.
    pub fn trash(&self) -> Trash {
        match &self.0.isolated {
            Some(isolated) => Trash::folder(isolated.root.join("trash")),
            None => Trash::system(),
        }
    }

    /// The environment for a child to start from: the person's, or in an
    /// isolated run only what a program needs to run at all (`PATH`, the
    /// language, the terminal's kind, the user's name, the screen), with the
    /// home and the temporary folder the run's own. A test that needs one
    /// more variable sets it, by name: `.environment().with("KUBECONFIG", …)`.
    ///
    /// `PATH` is the person's, but a version manager's shims (mise's,
    /// rustup's) find nothing in the new home and say so: name the tool's own
    /// folder, or set the manager's variable (`MISE_DATA_DIR`).
    ///
    /// It is a start, not a sandbox: a program that asks the system rather
    /// than its environment finds the real home (OpenSSH does) or the login
    /// keychain.
    pub fn environment(&self) -> Environment {
        let start = Environment::inherited();
        let Some(isolated) = &self.0.isolated else { return environment::persons(start) };
        // A program given a TMPDIR that isn't there fails at its first file.
        let _ = self.0.folders.make(Folder::Temporary);
        let mut environment = environment::isolated(&start, &self.0.folders, &isolated.root);
        for (name, value) in &isolated.handed {
            environment.set(*name, value);
        }
        environment
    }
}

impl fmt::Debug for Platform {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Platform")
            .field("app", &self.0.app.name)
            .field("isolated", &self.0.isolated.as_ref().map(|isolated| &isolated.root))
            .finish_non_exhaustive()
    }
}

/// What this program was handed of [`HANDED`], started isolated.
fn handed_here() -> Vec<(&'static str, OsString)> {
    let said = |name: &&'static str| {
        let value = std::env::var_os(name).filter(|it| !it.is_empty())?;
        Some((*name, value))
    };
    HANDED.iter().filter_map(said).collect()
}

/// Whether this process is the app somebody uses, and may leave something of
/// its own on the computer: no isolated run, no test and no example.
#[cfg(windows)]
pub(crate) fn is_the_persons_app() -> bool {
    let isolated =
        std::env::var_os(ISOLATED).is_some_and(|value| value != "0" && !value.is_empty());
    let is_an_example = std::env::current_exe()
        .is_ok_and(|program| program.parent().is_some_and(|folder| folder.ends_with("examples")));
    !isolated && !is_a_test() && !is_an_example
}

/// Whether this program is a test Cargo built: they are run from the folder
/// they were compiled into, and the ones people run are not.
fn is_a_test() -> bool {
    std::env::current_exe().is_ok_and(|program| {
        let mut folders = program.ancestors().skip(1).filter_map(Path::file_name);
        match folders.next() {
            Some(name) if name == "deps" => true,
            // target/debug/build/<crate>/<hash>/out/<test>
            Some(name) if name == "out" => folders.nth(2).is_some_and(|name| name == "build"),
            _ => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::{Secret, SecretName};

    #[test]
    fn a_test_is_refused_the_persons() {
        let refused = Platform::the_persons(App::OVERTERM).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn one_switch_moves_all_of_it() {
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let home = platform.folders().path(Folder::Home).to_owned();
        let root = home.parent().unwrap().to_owned();
        assert!(root.file_name().unwrap().to_string_lossy().starts_with("ot-"));
        let every = [
            Folder::Settings,
            Folder::Support,
            Folder::Cache,
            Folder::Temporary,
            Folder::Runtime,
            Folder::Downloads,
            Folder::Home,
        ];
        let another = App { id: "test.preview", name: "Preview", folder: "preview" };
        for folders in [platform.folders().clone(), platform.folders_of(another).unwrap()] {
            for folder in every {
                assert!(folders.make(folder).unwrap().starts_with(&root), "{folder:?}");
            }
        }
        assert_ne!(
            platform.folders().path(Folder::Support),
            platform.folders_of(another).unwrap().path(Folder::Support)
        );

        let name = SecretName::new("s", "a");
        platform.secrets().write(&name, "l", &Secret::from("x".to_owned())).unwrap();
        assert!(
            platform.clone().secrets().read(&name).unwrap().is_some(),
            "one store for all its clones"
        );

        assert!(platform.secure_input().is_none());
        assert!(platform.pasteboard().is_none());
        assert!(platform.hot_keys().is_none());
        assert!(!platform.shares_location(), "no page has this computer's location");

        let file = home.join("note");
        std::fs::write(&file, "x").unwrap();
        assert!(platform.trash().put(&file).unwrap().starts_with(&root));

        let environment = platform.environment();
        assert_eq!(environment.get("HOME"), Some(home.as_os_str()));
        for name in
            ["DBUS_SESSION_BUS_ADDRESS", "SSH_AUTH_SOCK", "XDG_CONFIG_HOME", "XDG_RUNTIME_DIR"]
        {
            assert_eq!(environment.get(name), None, "{name}");
        }
        assert!(Path::new(environment.get("TMPDIR").unwrap()).is_dir());
        assert_eq!(
            environment.get(ISOLATED),
            Some(root.as_os_str()),
            "the app started from it is in it too"
        );

        drop(platform);
        assert!(!root.exists(), "its own folder goes with it");
    }

    /// The longest name that is promised.
    #[cfg(unix)]
    #[test]
    fn a_socket_fits_into_the_runtime_folder() {
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let runtime = platform.folders().make(Folder::Runtime).unwrap();
        std::os::unix::net::UnixListener::bind(runtime.join("s".repeat(30))).unwrap();
    }

    #[test]
    fn a_harness_finds_its_folder_after() {
        let given = tempfile::tempdir().unwrap();
        let root = given.path().join("run");
        drop(Platform::isolated_in(App::OVERTERM, &root).unwrap());
        assert!(root.join("home").is_dir());
    }

    #[test]
    fn a_harness_hands_where_its_fakes_are() {
        let given = tempfile::tempdir().unwrap();
        let socket = OsStr::new("unix:///made/up.sock");
        let handed = [("OVERTERM_DOCKER_HOST", socket)];
        let platform = Platform::isolated_handed(App::OVERTERM, given.path(), &handed).unwrap();
        let environment = platform.environment();
        assert_eq!(environment.get("OVERTERM_DOCKER_HOST"), Some(socket));
        assert_eq!(environment.get("OVERTERM_DOCKER_CLI"), None);
        // Nothing else is handed in: not the person's own Docker.
        let wrong = [("DOCKER_HOST", socket)];
        let refused = Platform::isolated_handed(App::OVERTERM, given.path(), &wrong).unwrap_err();
        assert_eq!(refused.kind(), io::ErrorKind::InvalidInput);
    }
}
