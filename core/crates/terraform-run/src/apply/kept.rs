//! What is written down of an apply, for whoever looks after it when this app is gone.
//!
//! | where | what | until |
//! |---|---|---|
//! | among what the app remembers | the marker, how far its start came and how it ended, that it was interrupted and how often | its end was shown |
//! | among what is kept for a while | what it says, on Windows its copy of the plan | the same; the copy until terraform has ended |
//!
//! The first survive a restart of the computer, the second needn't. There is no secret in
//! the first: no value, no variable, not even a variable's name. What it says may have
//! one, so its folder is this user's alone. *One case is other*: where terraform could save
//! a state nowhere, it is in what it has said, and that is kept among the first until the
//! person has saved it.
//!
//! **The marker's name says whose it is**: `<apply>@<app>.json`. To take one over from an
//! app that is gone is to rename it, and of two that try only one can.

use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use overterm_platform::process::{Began, Outcome, ProcessId};
use overterm_platform::{Folder, Folders};
use overterm_terraform::backend::Identity;
use serde::{Deserialize, Serialize};

use crate::long::real;

/// The folder of all applies, in both places.
const APPLIES: &str = "terraform-applies";
/// How old a file is that no marker has, before it is deleted.
const STRAY: Duration = Duration::from_secs(60 * 60);
/// What lies beside a marker, by how the names end.
const BESIDE: [&str; 5] =
    [".outcome", ".outcome.began", ".interrupted", ".interrupted-again", ".said"];

/// How the names of its providers' programs begin. They are nothing without terraform.
pub(crate) const PROVIDERS: &str = "terraform-provider-";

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
    /// `terraform`, or `tofu`.
    pub(crate) tool: String,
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

    /// Whether it may write the state that `other` does: the same one by what the settings
    /// say, or the same folder's.
    pub(crate) fn is_at_the_state_of(&self, other: &Self) -> bool {
        let is_same = self.identity().is_some_and(|its| Some(its) == other.identity());
        is_same || real(self.folder.clone()) == real(other.folder.clone())
    }

    fn launcher(&self) -> Option<ProcessId> {
        self.launcher.parse().ok()
    }
}

/// How an apply stands, by what runs and what is written down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Life {
    Launched,
    /// Its launcher was killed, and terraform goes on.
    Alone,
    Over,
}

/// One apply's files.
#[derive(Clone, Debug)]
pub(crate) struct Kept {
    /// Among what the app remembers.
    folder: PathBuf,
    name: String,
    app: String,
    /// The folder of what it says. It needn't be there any more.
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

    /// By which it is told from the others, whoever has it.
    pub(crate) fn name(&self) -> &str {
        &self.name
    }

    pub(crate) fn streams(&self) -> &Path {
        &self.streams
    }

    /// What it says: where that was put aside, there.
    pub(crate) fn out(&self) -> PathBuf {
        let aside = self.beside(".said");
        if aside.exists() { aside } else { self.streams.join("stdout") }
    }

    pub(crate) fn errors(&self) -> PathBuf {
        self.streams.join("stderr")
    }

    fn beside(&self, ending: &str) -> PathBuf {
        self.folder.join(format!("{}{ending}", self.name))
    }

    /// Where the launcher writes how it ended.
    pub(crate) fn outcome(&self) -> PathBuf {
        self.beside(".outcome")
    }

    fn marker(&self) -> PathBuf {
        self.folder.join(format!("{}@{}.json", self.name, self.app))
    }

    /// Of what it says, for its own program to write to.
    pub(crate) fn create(&self, path: &Path) -> io::Result<File> {
        ours().create_new(true).open(path)
    }

    /// There whole or not at all, also when the computer goes down.
    pub(crate) fn write(&self, marker: &Marker) -> io::Result<()> {
        let mut file = tempfile::Builder::new().prefix(".marker-").tempfile_in(&self.folder)?;
        file.write_all(&serde_json::to_vec(marker)?)?;
        file.as_file().sync_all()?;
        file.persist(self.marker()).map_err(|error| error.error)?;
        Ok(())
    }

    /// Writes down that it is interrupted, before it is; `is_again` for the second time.
    /// `false` where that stands there already, by whichever app.
    pub(crate) fn note_interrupt(&self, is_again: bool) -> io::Result<bool> {
        match ours().create_new(true).open(self.interrupted(is_again)) {
            Ok(_) => Ok(true),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(false),
            Err(error) => Err(error),
        }
    }

    fn interrupted(&self, is_again: bool) -> PathBuf {
        self.beside(if is_again { ".interrupted-again" } else { ".interrupted" })
    }

    pub(crate) fn was_interrupted(&self, is_again: bool) -> bool {
        self.interrupted(is_again).exists()
    }

    /// Nobody heard it.
    pub(crate) fn forget_interrupt(&self, is_again: bool) {
        let _ = fs::remove_file(self.interrupted(is_again));
    }

    /// `launcher_runs` is said by who may know it better than its number tells.
    pub(crate) fn life(&self, launcher: &ProcessId, launcher_runs: bool) -> Life {
        if launcher_runs {
            return Life::Launched;
        }
        if Outcome::read(&self.outcome()).is_ok_and(|outcome| outcome.is_some()) {
            return Life::Over;
        }
        let goes_on = match Began::read(&self.outcome()) {
            Ok(Began::No) => false,
            Ok(Began::As(terraform)) => terraform.is_running(),
            // Between the two, or on a full disk: whatever is there may be it.
            Ok(Began::Starting) | Err(_) => {
                launcher.session().iter().any(|one| !is_provider(one)) || self.plan_is_in_use()
            }
        };
        if goes_on { Life::Alone } else { Life::Over }
    }

    /// Deletes the copy of the plan that Windows' terraform reads, which its launcher does
    /// unless it was killed. `true` where terraform has it open, so it may still run.
    /// Elsewhere there never is one.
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

    /// Puts what it has said among what the app remembers: the system may empty the other
    /// folder, and the only copy of a state is in it.
    pub(crate) fn put_aside(&self) -> io::Result<PathBuf> {
        let aside = self.beside(".said");
        if !aside.exists() {
            let mut from = File::open(self.streams.join("stdout"))?;
            let part = self.beside(".said-part");
            let mut to = ours().create(true).truncate(true).open(&part)?;
            io::copy(&mut from, &mut to)?;
            to.sync_all()?;
            fs::rename(part, &aside)?;
        }
        Ok(aside)
    }

    /// All of it. The marker goes first: without its other files it would say of an apply
    /// that nobody knows how it ended.
    pub(crate) fn remove(&self) {
        let _ = fs::remove_file(self.marker());
        for ending in BESIDE {
            let _ = fs::remove_file(self.beside(ending));
        }
        let _ = fs::remove_dir_all(&self.streams);
    }

    /// Those whose app is gone, taken over, each with its marker; and those of this app that
    /// nobody follows, by `followed`. Then what is nobody's any more is deleted. An Overterm
    /// that runs keeps its own. One that can't be read or had is left as it is, for the next
    /// time.
    pub(crate) fn take_over(
        folders: &Folders,
        followed: &HashSet<String>,
    ) -> io::Result<Vec<(Self, Marker)>> {
        let folder = folders.path(Folder::Support).join(APPLIES);
        let own = own()?;
        // Where that isn't ours, somebody else has laid it there: nothing in it is read.
        let all = folders.make(Folder::Temporary).ok().map(|all| all.join(APPLIES));
        let mut found = Vec::new();
        for file in names(&folder)? {
            let Some((name, app)) = parts(&file) else { continue };
            let is_kept = match app == own {
                true => followed.contains(name),
                false => runs(app),
            };
            let Some(marker) = (!is_kept).then(|| read(&folder.join(&file))).flatten() else {
                continue;
            };
            let streams = all.as_deref().and_then(|all| streams(all, name));
            let kept = Self {
                name: name.to_owned(),
                app: own.clone(),
                streams: streams.unwrap_or_else(|| folder.join(format!("{name}.gone"))),
                folder: folder.clone(),
            };
            // Somebody else was faster where that fails.
            if app == own || fs::rename(folder.join(&file), kept.marker()).is_ok() {
                found.push((kept, marker));
            }
        }
        sweep(&folder, all.as_deref());
        Ok(found)
    }

    /// The markers of all applies whose terraform runs, whoever's they are, but for the one
    /// called `except`; and whether another app that runs has any marker at all.
    pub(crate) fn going(folders: &Folders, except: Option<&str>) -> io::Result<Others> {
        let folder = folders.path(Folder::Support).join(APPLIES);
        let all = folders.path(Folder::Temporary).join(APPLIES);
        let own = own()?;
        let mut others = Others::default();
        for file in names(&folder)? {
            let Some((name, app)) = parts(&file).filter(|(name, _)| Some(*name) != except) else {
                continue;
            };
            others.has_another_app |= app != own && runs(app);
            let Some(marker) = read(&folder.join(&file)) else { continue };
            let Some(launcher) = marker.launcher() else { continue };
            let streams = all.join(format!("{app}-{name}"));
            let kept = Self {
                folder: folder.clone(),
                name: name.to_owned(),
                app: app.to_owned(),
                streams,
            };
            if kept.life(&launcher, launcher.is_running()) != Life::Over {
                others.going.push(marker);
            }
        }
        Ok(others)
    }
}

#[derive(Debug, Default)]
pub(crate) struct Others {
    pub(crate) going: Vec<Marker>,
    pub(crate) has_another_app: bool,
}

pub(crate) fn is_provider(process: &ProcessId) -> bool {
    let name = process.program().and_then(|path| Some(path.file_name()?.to_owned()));
    name.is_some_and(|name| name.to_string_lossy().starts_with(PROVIDERS))
}

/// A file to write to that is this user's alone.
fn ours() -> fs::OpenOptions {
    let mut how = File::options();
    how.write(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut how, 0o600);
    how
}

/// The apply and the app in a marker's name.
fn parts(file: &str) -> Option<(&str, &str)> {
    file.strip_suffix(".json")?.split_once('@')
}

fn runs(app: &str) -> bool {
    app.parse::<ProcessId>().is_ok_and(|app| app.is_running())
}

/// The folder of what the apply called `name` says, whichever app has made it.
fn streams(all: &Path, name: &str) -> Option<PathBuf> {
    let ending = format!("-{name}");
    names(all).ok()?.into_iter().find(|it| it.ends_with(&ending)).map(|it| all.join(it))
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
fn sweep(folder: &Path, all: Option<&Path>) {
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
        let name = BESIDE.iter().find_map(|ending| file.strip_suffix(ending));
        let is_stray = match name {
            Some(name) => !has_marker(name),
            None => file.starts_with(".marker-") || file.starts_with(".outcome-"),
        };
        if is_stray && is_old(&path) {
            let _ = fs::remove_file(path);
        }
    }
    let Some(all) = all else { return };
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
            tool: "terraform".to_owned(),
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
        folders.make(Folder::Temporary).unwrap();
        fs::create_dir_all(&streams).unwrap();
        fs::write(streams.join("stdout"), "said").unwrap();
        let path = folder.join(format!("{name}@4711.1.0.json"));
        fs::write(&path, serde_json::to_vec(&marker()).unwrap()).unwrap();
        (path, streams)
    }

    fn take_over(folders: &Folders, followed: &[&Kept]) -> Vec<(Kept, Marker)> {
        let followed = followed.iter().map(|kept| kept.name.clone()).collect();
        Kept::take_over(folders, &followed).unwrap()
    }

    #[test]
    fn one_is_taken_over_from_an_app_that_is_gone_and_only_once() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        assert!(take_over(folders, &[]).is_empty());

        let ours = Kept::make(folders).unwrap();
        ours.write(&marker()).unwrap();
        let (_, streams) = left(folders, "abc");
        let [(kept, found)] = &take_over(folders, &[&ours])[..] else { panic!("one") };
        assert_eq!((found, kept.streams()), (&marker(), &*streams));
        assert_eq!(fs::read_to_string(kept.out()).unwrap(), "said");
        assert!(take_over(folders, &[&ours, kept]).is_empty(), "it is followed by now");
        // Taken over, and then its thread couldn't be started.
        assert_eq!(take_over(folders, &[&ours])[0].0.name(), kept.name());

        assert!(kept.note_interrupt(false).unwrap() && !kept.note_interrupt(false).unwrap());
        assert!(kept.was_interrupted(false) && !kept.was_interrupted(true));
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
        // One that can't be read is in no other's way.
        left(folders, "ghi");
        assert_eq!(take_over(folders, &[]).len(), 1);
        assert!(marker.exists() && streams.exists(), "nobody can say what it is");
        assert!(!stray.exists());
        assert!(outcome.exists(), "its marker may be on its way to another name");
        let long_ago = SystemTime::now() - 2 * STRAY;
        File::options().write(true).open(&outcome).unwrap().set_modified(long_ago).unwrap();
        take_over(folders, &[]);
        assert!(!outcome.exists());
    }

    #[cfg(unix)]
    #[test]
    fn a_folder_that_others_get_into_isnt_read() {
        use std::os::unix::fs::PermissionsExt as _;
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        let (_, streams) = left(folders, "abc");
        let open = fs::Permissions::from_mode(0o777);
        fs::set_permissions(folders.path(Folder::Temporary), open).unwrap();
        let [(kept, _)] = &take_over(folders, &[])[..] else { panic!("one") };
        assert!(kept.streams() != streams && !kept.out().exists());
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

    #[test]
    fn two_applies_at_one_state_are_told_by_the_state_or_by_the_folder() {
        let one = marker();
        let elsewhere = Marker { folder: "/acme-2/envs/dev".into(), ..marker() };
        assert!(one.is_at_the_state_of(&elsewhere));
        let unsaid = |folder: &str| Marker {
            folder: folder.into(),
            backend: None,
            location: None,
            ..marker()
        };
        assert!(one.is_at_the_state_of(&unsaid("/acme/envs/dev")));
        assert!(!one.is_at_the_state_of(&unsaid("/acme-2/envs/dev")));
        assert!(!unsaid("/a").is_at_the_state_of(&unsaid("/b")));
        let other = Marker {
            folder: "/acme/envs/prod".into(),
            location: Some("acme/prod.tfstate".to_owned()),
            ..marker()
        };
        assert!(!one.is_at_the_state_of(&other));
    }
}
