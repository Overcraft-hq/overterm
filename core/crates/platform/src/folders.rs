//! Where the app keeps things, each system's way, and the one switch that
//! puts all of it elsewhere.
//!
//! | | macOS | Linux | Windows |
//! |---|---|---|---|
//! | [`Folder::Settings`] | `~/Library/Application Support/<Name>` | `$XDG_CONFIG_HOME/<name>` | `%APPDATA%\<Name>` |
//! | [`Folder::Support`] | the same folder | `$XDG_DATA_HOME/<name>` | `%LOCALAPPDATA%\<Name>` |
//! | [`Folder::Cache`] | `~/Library/Caches/<id>` | `$XDG_CACHE_HOME/<name>` | `%LOCALAPPDATA%\<Name>\Cache` |
//! | [`Folder::Temporary`] | `$TMPDIR/<name>-<user>` | the same under `/tmp` | `%TEMP%\<Name>` |
//! | [`Folder::Runtime`] | `$TMPDIR/<name>-<user>.run` | `$XDG_RUNTIME_DIR/<name>`, else as macOS | `%TEMP%\<Name>.run` |
//! | [`Folder::Downloads`] | `~/Downloads` | the desktop's, by `user-dirs.dirs` | where the person moved it, else `%USERPROFILE%\Downloads` |
//!
//! On macOS settings and support are one folder because the Swift app's are:
//! its `settings.json` lies beside its `session.json`.

use std::io;
use std::path::{Path, PathBuf};

use crate::private;
use crate::process::Environment;

/// An app, by the names its things are kept under.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct App {
    /// The macOS bundle id: the caches' folder, and the beginning of most of
    /// the keychain's service names.
    pub id: &'static str,
    /// As a person reads it, and as macOS and Windows name its folder.
    pub name: &'static str,
    /// As Linux names its folders: lower case, no spaces.
    pub folder: &'static str,
}

impl App {
    /// The app people have now, in Swift. A preview beside it has names of its
    /// own and only reads these.
    pub const OVERTERM: Self =
        Self { id: "io.github.overcraft-hq.overterm", name: "Overterm", folder: "overterm" };

    /// This one, while it isn't finished: beside the app people have now, it
    /// writes nothing into that one's folders or keychain items. The one place
    /// for its names: the app's, its bundle's, its folders'.
    pub const PREVIEW: Self = Self {
        id: "io.github.overcraft-hq.overterm.preview",
        name: "Overterm Preview",
        folder: "overterm-preview",
    };

    /// The scheme of the links that are its own, so that a preview is never
    /// brought the ones of the app people have.
    pub const fn scheme(&self) -> &'static str {
        self.folder
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Folder {
    /// What a person may edit: settings, key bindings.
    Settings,
    /// What the app remembers: the session, connections, snippets.
    Support,
    /// What can be made again. The system may empty it.
    Cache,
    /// Files for a while. Shared by every run of the app: each makes a folder
    /// of its own in it.
    Temporary,
    /// Sockets, by names of 30 bytes at most: a socket's whole path may be 103
    /// on macOS. Private; gone with the login on Linux.
    Runtime,
    Downloads,
    /// The person's home, where other programs keep what we read
    /// (`~/.claude`, `~/.kube`).
    Home,
}

/// One app's folders. Only paths: [`make`](Self::make) makes one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folders {
    settings: PathBuf,
    support: PathBuf,
    cache: PathBuf,
    temporary: PathBuf,
    runtime: PathBuf,
    downloads: PathBuf,
    home: PathBuf,
}

impl Folders {
    pub fn path(&self, folder: Folder) -> &Path {
        match folder {
            Folder::Settings => &self.settings,
            Folder::Support => &self.support,
            Folder::Cache => &self.cache,
            Folder::Temporary => &self.temporary,
            Folder::Runtime => &self.runtime,
            Folder::Downloads => &self.downloads,
            Folder::Home => &self.home,
        }
    }

    /// The folder, made if it isn't there, for this user's eyes alone. One in
    /// a place that others may write to (`/tmp`, `%TEMP%` where that is
    /// `C:\Temp`) is refused when it isn't ours, others may read it or it is a
    /// link: someone else may have put it there first.
    pub fn make(&self, folder: Folder) -> io::Result<PathBuf> {
        let path = self.path(folder);
        private::make(path)?;
        if matches!(folder, Folder::Temporary | Folder::Runtime) {
            private::check(path)?;
        }
        Ok(path.to_owned())
    }

    /// The person's, for `app`, by this process's environment.
    pub(crate) fn of_the_person(app: App) -> io::Result<Self> {
        let home = std::env::home_dir().filter(|home| home.is_absolute());
        let home =
            home.ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "there is no home folder"))?;
        let folders = Self::from(app, &home, &Environment::inherited(), &std::env::temp_dir());
        #[cfg(windows)]
        let folders = Self { downloads: known_downloads().unwrap_or(folders.downloads), ..folders };
        Ok(folders)
    }

    /// An isolated run's: all under `root`, which stands for the whole
    /// computer. `app` has a folder of its own, so a test can lay out another
    /// app's beside it.
    pub(crate) fn under(root: &Path, app: App) -> Self {
        let ours = root.join(app.folder);
        Self {
            settings: ours.join("settings"),
            support: ours.join("support"),
            cache: ours.join("cache"),
            temporary: ours.join("tmp"),
            // Not in the app's own: every byte counts for a socket.
            runtime: root.join("run"),
            downloads: root.join("home").join("Downloads"),
            home: root.join("home"),
        }
    }

    #[cfg(target_os = "macos")]
    fn from(app: App, home: &Path, _environment: &Environment, temporary: &Path) -> Self {
        let library = home.join("Library");
        let support = library.join("Application Support").join(app.name);
        let (short_lived, runtime) = in_shared_temporary(app, temporary);
        Self {
            settings: support.clone(),
            support,
            cache: library.join("Caches").join(app.id),
            temporary: short_lived,
            runtime,
            downloads: home.join("Downloads"),
            home: home.to_owned(),
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    fn from(app: App, home: &Path, environment: &Environment, temporary: &Path) -> Self {
        // The specification: a relative path is as good as none.
        let named = |variable: &str| {
            environment.get(variable).map(PathBuf::from).filter(|path| path.is_absolute())
        };
        let (short_lived, runtime) = in_shared_temporary(app, temporary);
        let config = named("XDG_CONFIG_HOME").unwrap_or_else(|| home.join(".config"));
        let data = named("XDG_DATA_HOME").unwrap_or_else(|| home.join(".local/share"));
        let cache = named("XDG_CACHE_HOME").unwrap_or_else(|| home.join(".cache"));
        let user_dirs = std::fs::read_to_string(config.join("user-dirs.dirs")).unwrap_or_default();
        Self {
            settings: config.join(app.folder),
            support: data.join(app.folder),
            cache: cache.join(app.folder),
            temporary: short_lived,
            runtime: named("XDG_RUNTIME_DIR").map_or(runtime, |run| run.join(app.folder)),
            downloads: downloads(&user_dirs, home).unwrap_or_else(|| home.join("Downloads")),
            home: home.to_owned(),
        }
    }

    #[cfg(windows)]
    fn from(app: App, home: &Path, environment: &Environment, temporary: &Path) -> Self {
        let named = |variable: &str| {
            environment.get(variable).map(PathBuf::from).filter(|path| path.is_absolute())
        };
        let roaming = named("APPDATA").unwrap_or_else(|| home.join("AppData").join("Roaming"));
        let local = named("LOCALAPPDATA").unwrap_or_else(|| home.join("AppData").join("Local"));
        Self {
            settings: roaming.join(app.name),
            support: local.join(app.name),
            cache: local.join(app.name).join("Cache"),
            temporary: temporary.join(app.name),
            runtime: temporary.join(format!("{}.run", app.name)),
            downloads: home.join("Downloads"),
            home: home.to_owned(),
        }
    }
}

/// `/tmp` is everyone's on Linux: the user's number is in the name.
#[cfg(unix)]
fn in_shared_temporary(app: App, temporary: &Path) -> (PathBuf, PathBuf) {
    let name = format!("{}-{}", app.folder, rustix::process::getuid().as_raw());
    (temporary.join(&name), temporary.join(format!("{name}.run")))
}

/// `XDG_DOWNLOAD_DIR="$HOME/İndirilenler"`, as `xdg-user-dirs` writes it: the
/// folder is named in the person's language.
#[cfg(all(unix, not(target_os = "macos")))]
fn downloads(user_dirs: &str, home: &Path) -> Option<PathBuf> {
    let value =
        user_dirs.lines().rev().find_map(|line| line.trim().strip_prefix("XDG_DOWNLOAD_DIR="))?;
    let value = value.trim().strip_prefix('"')?.strip_suffix('"')?;
    let path = match value.strip_prefix("$HOME") {
        Some(rest) => home.join(rest.trim_start_matches('/')),
        None => PathBuf::from(value),
    };
    // The home itself is how one says "none".
    (path.is_absolute() && path != home).then_some(path)
}

/// Explorer moves the folder to another disk when it is asked to: only the system knows
/// where to.
#[cfg(windows)]
#[allow(unsafe_code, reason = "Windows gives the folder by address")]
fn known_downloads() -> Option<PathBuf> {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt as _;

    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath};

    // SAFETY: the id lives as long as the program, and no token means this user. The text
    // is ours to free, once it was copied.
    let path = unsafe {
        let text = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let path = PathBuf::from(OsString::from_wide(text.as_wide()));
        CoTaskMemFree(Some(text.0.cast_const().cast()));
        path
    };
    path.is_absolute().then_some(path)
}

#[cfg(all(test, unix))]
mod tests {
    use std::fs;

    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn the_swift_apps_folders_are_named_as_it_names_them() {
        let folders = Folders::from(
            App::OVERTERM,
            Path::new("/Users/me"),
            &Environment::empty(),
            Path::new("/tmp/t"),
        );
        assert_eq!(
            folders.path(Folder::Settings),
            Path::new("/Users/me/Library/Application Support/Overterm")
        );
        assert_eq!(folders.path(Folder::Support), folders.path(Folder::Settings));
        assert_eq!(
            folders.path(Folder::Cache),
            Path::new("/Users/me/Library/Caches/io.github.overcraft-hq.overterm")
        );
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_desktops_variables_are_followed() {
        let (home, temporary) = (Path::new("/home/me"), Path::new("/tmp"));
        let plain = Folders::from(App::OVERTERM, home, &Environment::empty(), temporary);
        assert_eq!(plain.path(Folder::Settings), Path::new("/home/me/.config/overterm"));
        assert_eq!(plain.path(Folder::Support), Path::new("/home/me/.local/share/overterm"));
        assert_eq!(plain.path(Folder::Cache), Path::new("/home/me/.cache/overterm"));
        assert!(plain.path(Folder::Runtime).starts_with("/tmp"));
        let set = Environment::empty()
            .with("XDG_CONFIG_HOME", "/c")
            .with("XDG_DATA_HOME", "relative")
            .with("XDG_RUNTIME_DIR", "/run/user/1000");
        let set = Folders::from(App::OVERTERM, home, &set, temporary);
        assert_eq!(set.path(Folder::Settings), Path::new("/c/overterm"));
        assert_eq!(
            set.path(Folder::Support),
            Path::new("/home/me/.local/share/overterm"),
            "a relative one is none"
        );
        assert_eq!(set.path(Folder::Runtime), Path::new("/run/user/1000/overterm"));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn downloads_is_the_desktops_own() {
        let home = Path::new("/home/me");
        let named =
            "# c\nXDG_DESKTOP_DIR=\"$HOME/Masaüstü\"\nXDG_DOWNLOAD_DIR=\"$HOME/İndirilenler\"\n";
        assert_eq!(downloads(named, home), Some("/home/me/İndirilenler".into()));
        assert_eq!(downloads("XDG_DOWNLOAD_DIR=\"/data/dl\"", home), Some("/data/dl".into()));
        assert_eq!(downloads("XDG_DOWNLOAD_DIR=\"$HOME/\"", home), None);
        assert_eq!(downloads("", home), None);
    }

    #[test]
    fn a_folder_is_private_and_someone_elses_is_refused() {
        use std::os::unix::fs::{PermissionsExt, symlink};
        let root = tempfile::tempdir().unwrap();
        let folders = Folders::under(root.path(), App::OVERTERM);
        let made = folders.make(Folder::Runtime).unwrap();
        assert_eq!(fs::metadata(&made).unwrap().permissions().mode() & 0o777, 0o700);
        // Open to others: not one we would have made.
        fs::set_permissions(&made, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(folders.make(Folder::Runtime).is_err());
        fs::remove_dir(&made).unwrap();
        symlink(root.path(), &made).unwrap();
        assert!(folders.make(Folder::Runtime).is_err(), "a link that someone laid there");
    }
}
