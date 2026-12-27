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
//! person has saved it. That a state isn't saved stands beside the marker too, for every
//! Overterm to see.
//!
//! **The marker's name says whose it is**: `<apply>@<app>.json`. To take one over from an
//! app that is gone is to rename it, and of two that try only one can.
//!
//! **A home may be shared by two computers.** A process's number means nothing on another one,
//! so a marker names its computer, and nobody else takes it over. Whether such an apply goes
//! on isn't known before its outcome is there.

use std::collections::{BTreeSet, HashSet};
use std::fs::{self, File};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use overterm_platform::process::{Began, Outcome, ProcessId};
use overterm_platform::{Folder, Folders, this_machine};
use overterm_terraform::backend::Identity;
use serde::{Deserialize, Serialize};

use super::unsaved::{Belongs, Unsaved};
use crate::long::real;

/// The folder of all applies, in both places.
const APPLIES: &str = "terraform-applies";
/// How old a file is that no marker has, before it is deleted.
const STRAY: Duration = Duration::from_secs(60 * 60);
/// What lies beside a marker, by how the names end.
/// How long what terraform has printed is kept once the person has said that they saved it.
const KEPT: Duration = Duration::from_secs(7 * 24 * 60 * 60);
/// What it is called from then on.
const WAS_SAID: &str = ".was-said";
const BESIDE: [&str; 7] = [
    ".outcome",
    ".outcome.began",
    ".interrupted",
    ".interrupted-again",
    ".said",
    ".said-part",
    ".state",
];

/// How the names of its providers' programs begin. They are nothing without terraform.
pub(crate) const PROVIDERS: &str = "terraform-provider-";

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Marker {
    /// Its launcher ([`ProcessId`]), which has terraform's exit code in the end.
    pub(crate) launcher: String,
    /// Which run of the computer it is in, where the system says so.
    pub(crate) boot: Option<String>,
    /// Which computer that is, and what people call it.
    pub(crate) machine: Option<String>,
    pub(crate) machine_name: Option<String>,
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

    /// Whether it writes the state that `other` does.
    pub(crate) fn state_against(&self, other: &Self) -> Same {
        if let (Some(one), Some(other)) = (self.identity(), other.identity()) {
            return if one == other { Same::Yes } else { Same::No };
        }
        // The settings of one don't say it. Another workspace is another state.
        if self.workspace != other.workspace {
            return Same::No;
        }
        if real(self.folder.clone()) == real(other.folder.clone()) {
            return Same::Yes;
        }
        // The same root in another worktree has the same state more often than not.
        let is_twin = !self.root.is_empty() && self.root == other.root;
        if is_twin { Same::Probably } else { Same::No }
    }

    /// The other computer that it is on, by its name.
    fn elsewhere(&self) -> Option<String> {
        let (its, this) = (self.machine.as_ref()?, this_machine()?);
        let name = || self.machine_name.clone().unwrap_or_else(|| "another computer".to_owned());
        (*its != this.id).then(name)
    }

    pub(crate) fn belongs(&self) -> Belongs<'_> {
        let is_of = |kind| self.backend.as_deref() == Some(kind);
        Belongs {
            tool: &self.tool,
            folder: &self.folder,
            workspace: &self.workspace,
            has_workspaces: !is_of("http"),
            state_file: self.location.as_deref().filter(|_| is_of("local")),
        }
    }

    fn launcher(&self) -> Option<ProcessId> {
        self.launcher.parse().ok()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Same {
    Yes,
    Probably,
    No,
}

/// How an apply stands, by what runs and what is written down.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Life {
    Launched,
    /// Its launcher was killed, and terraform goes on.
    Alone,
    /// What was started has ended, and one that has terraform's name goes on: what was started
    /// was a script that didn't wait for it, or a provisioner has left it.
    Behind,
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
        folders.make(Folder::Support)?;
        let folder = applies(folders);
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
        write_whole(&self.folder, &self.marker(), &serde_json::to_vec(marker)?)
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

    /// `launcher_runs` is said by who may know it better than its number tells. `tool` is
    /// what was started, by name.
    pub(crate) fn life(&self, launcher: &ProcessId, launcher_runs: bool, tool: &str) -> Life {
        if launcher_runs {
            return Life::Launched;
        }
        if Outcome::read(&self.outcome()).is_ok_and(|outcome| outcome.is_some()) {
            let goes_on = self.left(launcher).iter().any(|one| is_terraforms(one, tool));
            return if goes_on { Life::Behind } else { Life::Over };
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

    /// Who still runs of those that what was started had left, by its launcher's word, and of
    /// those that they have started since.
    pub(crate) fn left(&self, launcher: &ProcessId) -> Vec<ProcessId> {
        let left = Outcome::left(&self.outcome()).unwrap_or_default();
        if left.is_empty() {
            return left;
        }
        let mut all = launcher.session();
        for one in left.into_iter().filter(ProcessId::is_running) {
            // Windows knows nobody's session but by whose children they are.
            for one in one.session().into_iter().chain([one]) {
                if !all.contains(&one) {
                    all.push(one);
                }
            }
        }
        all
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

    /// Writes down what has become of its state, for every Overterm to see. Nothing where its
    /// outcome says that already.
    pub(crate) fn note_state(&self, unsaved: Option<&Unsaved>) -> io::Result<()> {
        if self.state() != State::NotLooked {
            return Ok(());
        }
        self.write_state(unsaved)
    }

    fn write_state(&self, unsaved: Option<&Unsaved>) -> io::Result<()> {
        write_whole(&self.folder, &self.beside(".state"), &serde_json::to_vec(&unsaved)?)
    }

    /// Where what terraform has printed is by now, if it lay in the temporary folder, which
    /// may be emptied at any time, and is safe from here on.
    pub(crate) fn save_what_was_said(&self, unsaved: &Unsaved) -> Option<Unsaved> {
        let aside = self.beside(".said");
        let Unsaved::Said(path) = unsaved else { return None };
        if *path == aside {
            return None;
        }
        let now = Unsaved::Said(self.put_aside().ok()?);
        // Whoever reads the older one looks here too.
        let _ = self.write_state(Some(&now));
        Some(now)
    }

    /// What has become of its state, once it is over.
    pub(crate) fn state(&self) -> State {
        let state = || match (Outcome::read(&self.outcome()), Began::read(&self.outcome())) {
            (Ok(Some(Outcome::NotStarted(_) | Outcome::Interrupted)), _)
            | (Ok(None), Ok(Began::No)) => State::Saved,
            // Not even one that has ended with 0 says by that alone that it was done.
            _ => State::NotLooked,
        };
        self.noted_state().unwrap_or_else(state)
    }

    /// The same as it was written down, which nobody does before it is over.
    fn noted_state(&self) -> Option<State> {
        let json = match fs::read(self.beside(".state")) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
            read => read.ok(),
        };
        Some(match json.and_then(|json| serde_json::from_slice(&json).ok()) {
            Some(None) => State::Saved,
            Some(Some(unsaved)) => State::Unsaved(unsaved),
            // It says something, and not what.
            None => State::Unsaved(Unsaved::NotKnown(None)),
        })
    }

    /// Puts what it has said among what the app remembers: the system may empty the other
    /// folder, and the only copy of a state is in it.
    pub(crate) fn put_aside(&self) -> io::Result<PathBuf> {
        let aside = self.beside(".said");
        if !aside.exists() {
            let mut from = File::open(self.streams.join("stdout"))?;
            let part = self.beside(".said-part");
            let mut write = || {
                let mut to = ours().create(true).truncate(true).open(&part)?;
                io::copy(&mut from, &mut to)?;
                to.sync_all()?;
                fs::rename(&part, &aside)
            };
            // What a full disk has room for is no copy, and has secrets in it.
            write().inspect_err(|_| _ = fs::remove_file(&part))?;
        }
        Ok(aside)
    }

    /// The person says that they have saved what was printed. They may be wrong, so it stays
    /// for some days.
    pub(crate) fn keep_for_a_while(&self) {
        let Ok(aside) = self.put_aside() else { return };
        let kept = self.beside(WAS_SAID);
        if fs::rename(aside, &kept).is_ok() {
            // Its days begin now.
            let _ = File::options()
                .write(true)
                .open(kept)
                .and_then(|file| file.set_modified(SystemTime::now()));
        }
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
    /// that runs keeps its own, and so does another computer. One that can't be read or had
    /// is left as it is, for the next time.
    pub(crate) fn take_over(
        folders: &Folders,
        followed: &HashSet<String>,
    ) -> io::Result<Vec<(Self, Marker)>> {
        let folder = applies(folders);
        let own = own()?;
        // Where that isn't ours, somebody else has laid it there: nothing in it is read.
        let all = folders.make(Folder::Temporary).ok().map(|all| all.join(APPLIES));
        let mut found = Vec::new();
        for file in names(&folder)? {
            let Some((name, app)) = parts(&file) else { continue };
            let Ok(Some(marker)) = read(&folder.join(&file)) else { continue };
            let is_kept = if app == own { followed.contains(name) } else { runs(app) };
            if is_kept || marker.elsewhere().is_some() {
                continue;
            }
            let kept = Self::at(&folder, all.as_deref(), name, &own);
            // Somebody else was faster where that fails.
            if app == own || fs::rename(folder.join(&file), kept.marker()).is_ok() {
                found.push((kept, marker));
            }
        }
        sweep(&folder, all.as_deref());
        Ok(found)
    }

    /// The person says that the computer is gone on which the apply called `name` was begun,
    /// or that it is this one, from a backup. From here on it is as one of an app that is gone.
    pub(crate) fn adopt(folders: &Folders, name: &str) -> io::Result<()> {
        let folder = applies(folders);
        for file in names(&folder)? {
            let Some((its, _)) = parts(&file) else { continue };
            let path = folder.join(&file);
            let Some(mut marker) = read(&path)?.filter(|_| its == name) else { continue };
            if marker.elsewhere().is_none() {
                continue;
            }
            (marker.machine, marker.machine_name) = (this_machine().map(|this| this.id), None);
            // Which run of that computer it was says nothing here.
            marker.boot = None;
            write_whole(&folder, &path, &serde_json::to_vec(&marker)?)?;
        }
        Ok(())
    }

    fn at(folder: &Path, all: Option<&Path>, name: &str, app: &str) -> Self {
        let streams = all.and_then(|all| streams(all, name));
        Self {
            name: name.to_owned(),
            app: app.to_owned(),
            streams: streams.unwrap_or_else(|| folder.join(format!("{name}.gone"))),
            folder: folder.to_owned(),
        }
    }

    /// All that are written down, whoever's they are, but for the one called `except`.
    pub(crate) fn others(folders: &Folders, except: Option<&str>) -> Result<Vec<Other>, Unseen> {
        /// One that is taken over in this moment has the one name or the other.
        const TIMES: usize = 20;
        let folder = applies(folders);
        let own = own().map_err(Unseen::Folder)?;
        let all = folders.path(Folder::Temporary).join(APPLIES);
        let markers = || {
            let names = names(&folder).map_err(Unseen::Folder)?;
            let markers = names.into_iter().filter(|name| parts(name).is_some());
            Ok(markers.collect::<BTreeSet<String>>())
        };
        let mut missing = folder.clone();
        for _ in 0..TIMES {
            let listed = markers()?;
            let mut others = Vec::new();
            let mut is_whole = true;
            for file in &listed {
                let Some((name, app)) = parts(file).filter(|(name, _)| Some(*name) != except)
                else {
                    continue;
                };
                let path = folder.join(file);
                match read(&path) {
                    Ok(Some(marker)) => {
                        let kept = Self::at(&folder, Some(&all), name, app);
                        others.push(kept.seen_by_another(marker, app == own));
                    }
                    Ok(None) => (missing, is_whole) = (path, false),
                    Err(_) => return Err(Unseen::Marker(path)),
                }
            }
            if is_whole && markers()? == listed {
                return Ok(others);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        Err(Unseen::Marker(missing))
    }

    fn seen_by_another(&self, marker: Marker, is_ours: bool) -> Other {
        let machine = marker.elsewhere();
        let has_ended = match (&machine, marker.launcher()) {
            // Who is left by then has nothing to do with it.
            _ if self.noted_state().is_some() => true,
            // Its outcome is all that can be seen from here.
            (Some(_), _) | (_, None) => {
                Outcome::read(&self.outcome()).is_ok_and(|outcome| outcome.is_some())
            }
            (None, Some(launcher)) => {
                self.life(&launcher, launcher.is_running(), &marker.tool) == Life::Over
            }
        };
        let (goes_on, unsaved) = match self.state() {
            _ if !has_ended => (true, None),
            // Whoever follows it is about to look, or couldn't write down what it saw.
            State::NotLooked => (true, None),
            State::Saved => (false, None),
            State::Unsaved(unsaved) => (false, Some(unsaved)),
        };
        Other {
            name: self.name.clone(),
            path: self.marker(),
            marker,
            is_ours,
            machine,
            goes_on,
            unsaved,
        }
    }

    /// Whether an Overterm beside this one runs that has any.
    pub(crate) fn has_another_app(folders: &Folders) -> io::Result<bool> {
        let own = own()?;
        let names = names(&applies(folders))?;
        Ok(names.iter().filter_map(|name| parts(name)).any(|(_, app)| app != own && runs(app)))
    }
}

/// The folder of the markers. It needn't be there.
pub(crate) fn applies(folders: &Folders) -> PathBuf {
    folders.path(Folder::Support).join(APPLIES)
}

/// What has become of an apply's state.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum State {
    /// Nobody has looked yet.
    NotLooked,
    /// It is where it belongs, or the apply hasn't touched it.
    Saved,
    Unsaved(Unsaved),
}

/// An apply that is written down.
#[derive(Debug)]
pub(crate) struct Other {
    pub(crate) name: String,
    /// Where it is written down.
    pub(crate) path: PathBuf,
    pub(crate) marker: Marker,
    /// Of this app.
    pub(crate) is_ours: bool,
    /// The other computer that it is on.
    pub(crate) machine: Option<String>,
    /// Or nobody can say that it doesn't.
    pub(crate) goes_on: bool,
    pub(crate) unsaved: Option<Unsaved>,
}

/// Why nobody can say which applies there are.
#[derive(Debug)]
pub enum Unseen {
    Folder(io::Error),
    /// This marker can't be read.
    Marker(PathBuf),
}

pub(crate) fn is_provider(process: &ProcessId) -> bool {
    name(process).is_some_and(|name| name.starts_with(PROVIDERS))
}

/// Whether it may be terraform itself, by its name: that of `tool`, which was started, or one
/// that has its name in it, as `terraform-1.17.3` and `.terraform-wrapped`.
pub(crate) fn is_terraforms(process: &ProcessId, tool: &str) -> bool {
    let Some(name) = name(process).filter(|name| !name.starts_with(PROVIDERS)) else {
        return false;
    };
    let name = name.to_lowercase();
    let is_tools = !tool.is_empty() && name.starts_with(&tool.to_lowercase());
    is_tools || ["terraform", "tofu"].iter().any(|its| name.contains(its))
}

fn name(process: &ProcessId) -> Option<String> {
    Some(process.program()?.file_name()?.to_string_lossy().into_owned())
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

/// There whole or not at all.
fn write_whole(folder: &Path, path: &Path, bytes: &[u8]) -> io::Result<()> {
    let mut file = tempfile::Builder::new().prefix(".marker-").tempfile_in(folder)?;
    file.write_all(bytes)?;
    file.as_file().sync_all()?;
    file.persist(path).map_err(|error| error.error)?;
    // Its name is the folder's. Windows keeps a journal of those.
    #[cfg(unix)]
    File::open(folder)?.sync_all()?;
    Ok(())
}

fn runs(app: &str) -> bool {
    app.parse::<ProcessId>().is_ok_and(|app| app.is_running())
}

/// The folder of what the apply called `name` says, whichever app has made it.
fn streams(all: &Path, name: &str) -> Option<PathBuf> {
    let ending = format!("-{name}");
    names(all).ok()?.into_iter().find(|it| it.ends_with(&ending)).map(|it| all.join(it))
}

/// `Ok(None)` where it is gone.
fn read(path: &Path) -> io::Result<Option<Marker>> {
    match fs::read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        json => Ok(Some(serde_json::from_slice(&json?)?)),
    }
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
    let is_older = |path: &Path, most: Duration| {
        let written = fs::metadata(path).and_then(|file| file.modified());
        written.is_ok_and(|at| at.elapsed().is_ok_and(|age| age > most))
    };
    for file in names(folder).unwrap_or_default() {
        let path = folder.join(&file);
        let name = BESIDE.iter().find_map(|ending| file.strip_suffix(ending));
        let is_stray = match name {
            Some(name) => !has_marker(name),
            None => file.starts_with(".marker-") || file.starts_with(".outcome-"),
        };
        let is_done_with = file.ends_with(WAS_SAID) && is_older(&path, KEPT);
        if is_stray && is_older(&path, STRAY) || is_done_with {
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
            machine: this_machine().map(|this| this.id),
            machine_name: None,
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
        // The last is a state that the disk had no room for.
        let beside = ["def.outcome", "def.state", "def.said", "def.said-part"];
        let beside = beside.map(|name| gone.with_file_name(name));
        beside.iter().for_each(|file| fs::write(file, "code 0\n").unwrap());
        // One that can't be read is in no other's way.
        left(folders, "ghi");
        assert_eq!(take_over(folders, &[]).len(), 1);
        assert!(marker.exists() && streams.exists(), "nobody can say what it is");
        assert!(!stray.exists());
        let are_there = || beside.each_ref().map(|file| file.exists());
        assert_eq!(are_there(), [true; 4], "its marker may be on its way to another name");
        let long_ago = SystemTime::now() - 2 * STRAY;
        for file in &beside {
            File::options().write(true).open(file).unwrap().set_modified(long_ago).unwrap();
        }
        take_over(folders, &[]);
        assert_eq!(are_there(), [false; 4]);
    }

    /// What was printed has every secret of a state in it.
    #[test]
    fn what_was_said_to_be_saved_is_kept_for_a_week() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        let kept = Kept::make(folders).unwrap();
        fs::write(kept.out(), "acme-hunter2").unwrap();
        kept.keep_for_a_while();
        let said = kept.beside(WAS_SAID);
        kept.remove();
        for (age, is_there) in [(KEPT / 2, true), (KEPT + STRAY, false)] {
            let at = SystemTime::now() - age;
            File::options().write(true).open(&said).unwrap().set_modified(at).unwrap();
            take_over(folders, &[]);
            assert_eq!(said.exists(), is_there, "{age:?}");
        }
    }

    /// The disk may have room for the half of it.
    #[cfg(unix)]
    #[test]
    fn a_piece_of_what_was_printed_doesnt_stay() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let kept = Kept::make(platform.folders()).unwrap();
        // It opens, and can't be read.
        fs::create_dir(kept.out()).unwrap();
        kept.put_aside().unwrap_err();
        let folder = platform.folders().path(Folder::Support).join(APPLIES);
        assert_eq!(names(&folder).unwrap(), [""; 0]);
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
        assert_eq!(one.state_against(&elsewhere), Same::Yes);
        let other = Marker {
            folder: "/acme/envs/prod".into(),
            location: Some("acme/prod.tfstate".to_owned()),
            ..marker()
        };
        assert_eq!(one.state_against(&other), Same::No);

        // A backend that says nothing of where its state is.
        let unsaid = |folder: &str| Marker {
            folder: folder.into(),
            backend: None,
            location: None,
            ..marker()
        };
        let here = unsaid("/acme/envs/dev");
        assert_eq!(one.state_against(&here), Same::Yes);
        assert_eq!(unsaid("/acme-2/envs/dev").state_against(&here), Same::Probably);
        let another = Marker { root: "envs/eu".to_owned(), ..unsaid("/acme-2/envs/eu") };
        assert_eq!(another.state_against(&here), Same::No);
        let workspace = Marker { workspace: "eu".to_owned(), ..unsaid("/acme/envs/dev") };
        assert_eq!(workspace.state_against(&here), Same::No, "another state of the same folder");
        let top = |folder: &str| Marker { root: String::new(), ..unsaid(folder) };
        assert_eq!(top("/a").state_against(&top("/b")), Same::No, "every checkout has a top");
    }

    /// A home that two computers share.
    #[test]
    fn another_computers_is_left_alone_and_counts() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        let (path, _) = left(folders, "abc");
        let its = Marker {
            machine: Some("another".to_owned()),
            machine_name: Some("acme-desk".to_owned()),
            ..marker()
        };
        fs::write(&path, serde_json::to_vec(&its).unwrap()).unwrap();
        assert!(take_over(folders, &[]).is_empty() && path.exists());
        let [other] = &Kept::others(folders, None).unwrap()[..] else { panic!("one") };
        assert_eq!((other.machine.as_deref(), other.goes_on), (Some("acme-desk"), true));
        // One that has failed counts until it is said what has become of its state.
        fs::write(path.with_file_name("abc.outcome"), "code 1\n").unwrap();
        assert!(Kept::others(folders, None).unwrap()[0].goes_on);
        fs::write(path.with_file_name("abc.state"), "null").unwrap();
        let [other] = &Kept::others(folders, None).unwrap()[..] else { panic!("one") };
        assert!(!other.goes_on && other.unsaved.is_none());
        fs::write(path.with_file_name("abc.state"), "\"Lost\"").unwrap();
        let [other] = &Kept::others(folders, None).unwrap()[..] else { panic!("one") };
        assert_eq!((other.goes_on, &other.unsaved), (false, &Some(Unsaved::Lost)));
        fs::write(path.with_file_name("abc.state"), "").unwrap();
        let [other] = &Kept::others(folders, None).unwrap()[..] else { panic!("one") };
        assert_eq!(other.unsaved, Some(Unsaved::NotKnown(None)), "it blocks");

        fs::remove_file(path.with_file_name("abc.state")).unwrap();
        // Nor is one that ended with 0 done before somebody has read what it said.
        fs::write(path.with_file_name("abc.outcome"), "code 0\n").unwrap();
        assert!(Kept::others(folders, None).unwrap()[0].goes_on);
        fs::write(path.with_file_name("abc.state"), "null").unwrap();
        assert!(!Kept::others(folders, None).unwrap()[0].goes_on);
    }

    /// Whoever is left, whatever they are called: this program has terraform's name in its own.
    #[test]
    fn one_that_goes_on_after_it_holds_the_state_until_it_is_said_what_became_of_that() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        let (path, _) = left(folders, "abc");
        let this = ProcessId::current();
        assert!(is_terraforms(&this, "") && !is_provider(&this));
        fs::write(path.with_file_name("abc.outcome"), format!("code 0\nleft {this}\n")).unwrap();
        let [(kept, marker)] = &take_over(folders, &[])[..] else { panic!("one") };
        let life = || kept.life(&marker.launcher().unwrap(), false, &marker.tool);
        assert_eq!((life(), kept.state()), (Life::Behind, State::NotLooked));
        assert!(Kept::others(folders, None).unwrap()[0].goes_on);
        kept.note_state(None).unwrap();
        assert!(!Kept::others(folders, None).unwrap()[0].goes_on);
        fs::write(path.with_file_name("abc.outcome"), "code 0\n").unwrap();
        assert_eq!(life(), Life::Over);
    }

    #[test]
    fn one_that_cant_be_read_isnt_none() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        assert!(Kept::others(folders, None).unwrap().is_empty(), "there is no folder yet");
        let (path, _) = left(folders, "abc");
        fs::write(&path, "no JSON").unwrap();
        let Err(Unseen::Marker(unread)) = Kept::others(folders, None) else { panic!("it blocks") };
        assert_eq!(unread, path);
    }

    /// Renamed again and again, as by apps that take it over from each other.
    #[test]
    fn one_that_is_taken_over_at_the_moment_isnt_missed() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        let (path, _) = left(folders, "abc");
        let other = path.with_file_name("abc@4712.1.0.json");
        let is_done = std::sync::atomic::AtomicBool::new(false);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                while !is_done.load(std::sync::atomic::Ordering::Relaxed) {
                    for (from, to) in [(&path, &other), (&other, &path)] {
                        // Windows renames no file while somebody reads it.
                        while fs::rename(from, to).is_err() {}
                        std::thread::sleep(Duration::from_millis(2));
                    }
                }
            });
            for _ in 0..200 {
                // Seen, or said that it can't be.
                assert!(Kept::others(folders, None).map_or(true, |others| others.len() == 1));
            }
            is_done.store(true, std::sync::atomic::Ordering::Relaxed);
        });
    }
}
