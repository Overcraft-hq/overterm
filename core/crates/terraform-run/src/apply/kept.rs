//! What is written down of an apply, for whoever looks after it when this app is gone.
//!
//! | where | what | until |
//! |---|---|---|
//! | among what the app remembers | the marker, how it ended, that it was asked to stop | its end was shown |
//! | among what is kept for a while | what it says, on Windows its copy of the plan | the same; the copy until terraform has ended |
//!
//! The first survive a restart of the computer, the second needn't. There is no secret in
//! the first: no value, no variable, not even a variable's name. What it says may have
//! one, so its folder is this user's alone.
//!
//! **The marker's name says whose it is**: `<apply>@<app>.json`. To take one over from an
//! app that is gone is to rename it, and of two that try only one can.

use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use overterm_platform::process::ProcessId;
use overterm_platform::{Folder, Folders};
use overterm_terraform::backend::Identity;
use serde::{Deserialize, Serialize};

/// The folder of all applies, in both places.
const APPLIES: &str = "terraform-applies";
/// Of a file that a marker belonged to, before it is deleted.
const STRAY: Duration = Duration::from_secs(60 * 60);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Marker {
    /// Its launcher ([`ProcessId`]), which has terraform's exit code in the end.
    pub(crate) launcher: String,
    /// Which run of the computer it is in, where the system says so.
    pub(crate) boot: Option<String>,
    pub(crate) checkout: PathBuf,
    pub(crate) root: String,
    pub(crate) workspace: String,
    /// The root's, where terraform runs.
    pub(crate) folder: PathBuf,
    /// Which state it writes, where that is known.
    pub(crate) backend: Option<String>,
    pub(crate) location: Option<String>,
    pub(crate) is_production: bool,
    /// In seconds since 1970.
    pub(crate) began: u64,
    pub(crate) outlives_the_app: bool,
}

impl Marker {
    pub(crate) fn identity(&self) -> Option<Identity> {
        let (backend, location) = (self.backend.clone()?, self.location.clone()?);
        Some(Identity { backend, location })
    }

    pub(crate) fn began(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(self.began)
    }
}

/// One apply's files.
#[derive(Clone, Debug)]
pub(crate) struct Kept {
    /// Among what the app remembers.
    folder: PathBuf,
    name: String,
    app: String,
    /// The folder of what it says.
    streams: PathBuf,
}

fn own() -> io::Result<String> {
    let own = ProcessId::of(std::process::id());
    let own =
        own.ok_or_else(|| io::Error::other("the system doesn't say when Overterm was started"))?;
    Ok(own.to_string())
}

impl Kept {
    /// Places for a new one, and the folder of what it says.
    pub(crate) fn make(folders: &Folders) -> io::Result<Self> {
        let app = own()?;
        let folder = folders.make(Folder::Support)?.join(APPLIES);
        let all = folders.make(Folder::Temporary)?.join(APPLIES);
        fs::create_dir_all(&folder)?;
        fs::create_dir_all(&all)?;
        let prefix = format!("{app}-");
        let mut builder = tempfile::Builder::new();
        builder.prefix(&prefix).rand_bytes(12);
        // The folder above keeps others out too, on Windows it alone.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            builder.permissions(fs::Permissions::from_mode(0o700));
        }
        let streams = builder.tempdir_in(all)?.keep();
        let name = streams.file_name().and_then(|name| name.to_str()?.strip_prefix(&prefix));
        let name = name.ok_or_else(|| io::Error::other("a folder with another name"))?.to_owned();
        Ok(Self { folder, name, app, streams })
    }

    pub(crate) fn streams(&self) -> &Path {
        &self.streams
    }

    pub(crate) fn out(&self) -> PathBuf {
        self.streams.join("stdout")
    }

    pub(crate) fn errors(&self) -> PathBuf {
        self.streams.join("stderr")
    }

    /// Where the launcher writes how it ended.
    pub(crate) fn outcome(&self) -> PathBuf {
        self.folder.join(format!("{}.outcome", self.name))
    }

    fn stopped(&self) -> PathBuf {
        self.folder.join(format!("{}.stopped", self.name))
    }

    fn marker(&self) -> PathBuf {
        self.folder.join(format!("{}@{}.json", self.name, self.app))
    }

    /// Of what it says, for its own program to write to.
    pub(crate) fn create(&self, path: &Path) -> io::Result<File> {
        let mut how = File::options();
        how.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
        how.open(path)
    }

    /// There whole or not at all, also when the computer goes down.
    pub(crate) fn write(&self, marker: &Marker) -> io::Result<()> {
        let mut file = tempfile::Builder::new().prefix(".marker-").tempfile_in(&self.folder)?;
        file.write_all(&serde_json::to_vec(marker)?)?;
        file.as_file().sync_all()?;
        file.persist(self.marker()).map_err(|error| error.error)?;
        Ok(())
    }

    /// Writes down that it was asked to stop, before it is. `false` where that stands
    /// there already: a second interrupt is something else, whichever app sends it.
    pub(crate) fn note_stop(&self) -> io::Result<bool> {
        match File::options().write(true).create_new(true).open(self.stopped()) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(error),
        }
    }

    pub(crate) fn was_stopped(&self) -> bool {
        self.stopped().exists()
    }

    /// Nobody heard it.
    pub(crate) fn forget_stop(&self) {
        let _ = fs::remove_file(self.stopped());
    }

    /// Deletes the copy of the plan that Windows' terraform reads, which its launcher does
    /// unless it was killed. `true` where terraform has it open, so it may still run:
    /// nothing else tells of it then. Elsewhere there never is one.
    pub(crate) fn plan_is_in_use(&self) -> bool {
        /// `ERROR_SHARING_VIOLATION`
        const IN_USE: i32 = 32;
        let Ok(entries) = fs::read_dir(&self.streams) else { return false };
        let copies =
            entries.flatten().filter(|it| it.file_name().to_string_lossy().starts_with("lent-"));
        let results = copies.map(|copy| fs::remove_file(copy.path())).collect::<Vec<_>>();
        cfg!(windows)
            && results.iter().any(|result| {
                result.as_ref().is_err_and(|error| error.raw_os_error() == Some(IN_USE))
            })
    }

    /// All of it. The marker goes first: without its other files it would say of an apply
    /// that nobody knows how it ended.
    pub(crate) fn remove(&self) {
        let _ = fs::remove_file(self.marker());
        for file in [self.outcome(), self.stopped()] {
            let _ = fs::remove_file(file);
        }
        let _ = fs::remove_dir_all(&self.streams);
    }

    /// Those whose app is gone, taken over, each with its marker; and what is nobody's any
    /// more deleted. An Overterm that runs keeps its own. A marker that can't be read is
    /// left where it is.
    pub(crate) fn take_over(folders: &Folders) -> io::Result<Vec<(Self, Marker)>> {
        let folder = folders.path(Folder::Support).join(APPLIES);
        let all = folders.path(Folder::Temporary).join(APPLIES);
        let own = own()?;
        let mut found = Vec::new();
        for file in names(&folder)? {
            let Some((name, app)) = file.strip_suffix(".json").and_then(|it| it.split_once('@'))
            else {
                continue;
            };
            if app == own || app.parse::<ProcessId>().is_ok_and(|app| app.is_running()) {
                continue;
            }
            let Some(marker) = read(&folder.join(&file)) else { continue };
            let streams = marker_streams(&all, name)?;
            let kept = Self {
                folder: folder.clone(),
                name: name.to_owned(),
                app: own.clone(),
                streams: streams.unwrap_or_else(|| all.join(format!("{app}-{name}"))),
            };
            // Somebody else was faster.
            if fs::rename(folder.join(&file), kept.marker()).is_ok() {
                found.push((kept, marker));
            }
        }
        sweep(&folder, &all);
        Ok(found)
    }
}

/// The folder of what the apply called `name` says, whichever app has made it.
fn marker_streams(all: &Path, name: &str) -> io::Result<Option<PathBuf>> {
    let ending = format!("-{name}");
    Ok(names(all)?.into_iter().find(|it| it.ends_with(&ending)).map(|it| all.join(it)))
}

fn read(path: &Path) -> Option<Marker> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// None where there is no folder.
fn names(folder: &Path) -> io::Result<Vec<String>> {
    match fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Vec::new()),
        entries => {
            Ok(entries?.flatten().filter_map(|it| it.file_name().into_string().ok()).collect())
        }
    }
}

/// Deletes what belongs to no marker: an app died as it started one, or as it deleted one.
fn sweep(folder: &Path, all: &Path) {
    let has_marker = |name: &str| {
        let beginning = format!("{name}@");
        names(folder).is_ok_and(|names| names.iter().any(|it| it.starts_with(&beginning)))
    };
    let is_old = |path: &Path| {
        let written = fs::metadata(path).and_then(|file| file.modified());
        written.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > STRAY))
    };
    for file in names(folder).unwrap_or_default() {
        let path = folder.join(&file);
        let name = file.strip_suffix(".outcome").or_else(|| file.strip_suffix(".stopped"));
        let is_stray = match name {
            Some(name) => !has_marker(name),
            None => file.starts_with(".marker-") || file.starts_with(".outcome-"),
        };
        if is_stray && is_old(&path) {
            let _ = fs::remove_file(path);
        }
    }
    for streams in names(all).unwrap_or_default() {
        let Some((app, name)) = streams.rsplit_once('-') else { continue };
        let is_gone = app.parse::<ProcessId>().is_ok_and(|app| !app.is_running());
        if is_gone && !has_marker(name) {
            let _ = fs::remove_dir_all(all.join(streams));
        }
    }
}

#[cfg(test)]
mod tests {
    use overterm_platform::{App, Platform};

    use super::*;

    fn marker() -> Marker {
        Marker {
            launcher: "4711.1.0".to_owned(),
            boot: None,
            checkout: "/acme".into(),
            root: "envs/dev".to_owned(),
            workspace: "default".to_owned(),
            folder: "/acme/envs/dev".into(),
            backend: Some("s3".to_owned()),
            location: Some("acme/dev.tfstate".to_owned()),
            is_production: false,
            began: 1_800_000_000,
            outlives_the_app: true,
        }
    }

    /// As an app that is gone has left it.
    fn left(folders: &Folders, name: &str) -> (PathBuf, PathBuf) {
        let folder = folders.path(Folder::Support).join(APPLIES);
        let streams =
            folders.path(Folder::Temporary).join(APPLIES).join(format!("4711.1.0-{name}"));
        fs::create_dir_all(&folder).unwrap();
        fs::create_dir_all(&streams).unwrap();
        fs::write(streams.join("stdout"), "said").unwrap();
        let path = folder.join(format!("{name}@4711.1.0.json"));
        fs::write(&path, serde_json::to_vec(&marker()).unwrap()).unwrap();
        (path, streams)
    }

    #[test]
    fn one_is_taken_over_from_an_app_that_is_gone_and_only_once() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        assert!(Kept::take_over(folders).unwrap().is_empty());

        let ours = Kept::make(folders).unwrap();
        ours.write(&marker()).unwrap();
        let (_, streams) = left(folders, "abc");
        let [(kept, found)] = &Kept::take_over(folders).unwrap()[..] else { panic!("one") };
        assert_eq!((found, kept.streams()), (&marker(), &*streams));
        assert_eq!(fs::read_to_string(kept.out()).unwrap(), "said");
        assert!(Kept::take_over(folders).unwrap().is_empty(), "it is ours by now");
        assert!(ours.streams().is_dir());

        assert!(kept.note_stop().unwrap() && !kept.note_stop().unwrap() && kept.was_stopped());
        kept.remove();
        ours.remove();
        for all in [Folder::Support, Folder::Temporary] {
            assert_eq!(names(&folders.path(all).join(APPLIES)).unwrap(), [""; 0]);
        }
    }

    #[test]
    fn what_belongs_to_no_marker_goes() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        let (marker, streams) = left(folders, "abc");
        fs::write(&marker, "no JSON").unwrap();
        let (gone, stray) = left(folders, "def");
        fs::remove_file(&gone).unwrap();
        let outcome = gone.with_file_name("def.outcome");
        fs::write(&outcome, "code 0\n").unwrap();
        assert!(Kept::take_over(folders).unwrap().is_empty());
        assert!(marker.exists() && streams.exists(), "nobody can say what it is");
        assert!(!stray.exists());
        assert!(outcome.exists(), "its marker may be on its way to another name");
        let long_ago = SystemTime::now() - 2 * STRAY;
        File::options().write(true).open(&outcome).unwrap().set_modified(long_ago).unwrap();
        Kept::take_over(folders).unwrap();
        assert!(!outcome.exists());
    }

    /// Windows' copy, which a launcher that was killed has left.
    #[test]
    fn a_plan_that_nobody_reads_is_deleted() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let kept = Kept::make(platform.folders()).unwrap();
        let copy = kept.streams().join("lent-abc");
        fs::write(&copy, "acme-hunter2").unwrap();
        #[cfg(windows)]
        {
            use std::os::windows::fs::OpenOptionsExt as _;
            let open = File::options().read(true).share_mode(1).open(&copy).unwrap();
            assert!(kept.plan_is_in_use() && copy.exists());
            drop(open);
        }
        assert!(!kept.plan_is_in_use());
        assert!(!copy.exists());
    }
}
