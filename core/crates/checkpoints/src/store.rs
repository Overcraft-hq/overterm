//! A checkout's store: a bare repository of Overterm's own beside the person's.
//!
//! It borrows the objects that his has, so what git knows already isn't copied, and has
//! an index of its own, so his isn't touched. Nothing of his configuration is read but
//! which files he never wants (`core.excludesFile`): no filter runs, no line ending is
//! turned, and a checkpoint holds each file's bytes as they lie there.

use std::ffi::OsString;
use std::fs::{self, File};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::time::{Duration, Instant};

use overterm_git::program::{Git, answer};
use overterm_platform::kept;
use overterm_platform::process::{Cancel, Command, Environment, Keep, Processes, Run};
use sha2::{Digest, Sha256};

use crate::{Limits, Trouble};

/// Where git found a checkout, and its store.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// Its top folder.
    pub worktree: PathBuf,
    /// Its own part of the repository: a linked worktree's is not the repository's.
    git_folder: PathBuf,
    /// The repository's.
    common: PathBuf,
    pub(crate) store: PathBuf,
    excludes: Option<String>,
}

/// The file in a store that says whose it is.
const WHOSE: &str = "overterm-worktree";

/// How git is run for all of them.
#[derive(Debug, Clone)]
pub(crate) struct Runs {
    processes: Processes,
    program: PathBuf,
    environment: Environment,
}

/// Reading a whole checkout takes its time.
const LONG: Duration = Duration::from_secs(10 * 60);
/// A hundred thousand paths, and long ones.
const NAMES: usize = 128 << 20;
/// How long a lock of the person's git may stand before it is his git at work: the one a
/// `git diff` takes is gone in milliseconds.
const BUSY_FOR: Duration = Duration::from_secs(1);

impl Runs {
    pub(crate) fn new(processes: &Processes, environment: &Environment) -> Option<Self> {
        let git = Git::new(processes, environment)?;
        Some(Self {
            processes: processes.clone(),
            program: git.path().to_owned(),
            environment: overterm_git::program::environment_for_git(environment),
        })
    }

    /// The person's own repository is asked.
    fn ask(&self, folder: &Path, arguments: &[&str], cancel: &Cancel) -> Result<String, Trouble> {
        let command = Command::new(&self.program, self.environment.clone())
            .args(["-c", "core.fsmonitor=false"])
            .args(arguments.iter().copied())
            .directory(folder);
        let ended = self.processes.run(Run::new(command), cancel);
        Ok(answer(arguments, ended)?.text)
    }
}

/// A run of git on a store.
pub(crate) struct Call<'a> {
    pub(crate) arguments: Vec<&'a str>,
    /// What it reads: names, each with a NUL after it.
    pub(crate) input: Vec<u8>,
    /// Another folder than the checkout, with an index of its own.
    pub(crate) elsewhere: Option<(&'a Path, &'a Path)>,
    /// An end that isn't 0 and says something all the same.
    pub(crate) also: Option<i32>,
    pub(crate) variables: &'a [(&'a str, &'a str)],
    /// Not about any files.
    is_bare: bool,
}

impl<'a> Call<'a> {
    pub(crate) fn of(arguments: impl IntoIterator<Item = &'a str>) -> Self {
        Self {
            arguments: arguments.into_iter().collect(),
            input: Vec::new(),
            elsewhere: None,
            also: None,
            variables: &[],
            is_bare: false,
        }
    }

    /// For the store itself.
    fn bare(arguments: impl IntoIterator<Item = &'a str>) -> Self {
        Self { is_bare: true, ..Self::of(arguments) }
    }

    pub(crate) fn names(mut self, names: &[Name]) -> Self {
        for name in names {
            self.input.extend_from_slice(&name.0);
            self.input.push(0);
        }
        self
    }

    pub(crate) fn elsewhere(mut self, folder: &'a Path, index: &'a Path) -> Self {
        self.elsewhere = Some((folder, index));
        self
    }
}

impl Place {
    /// Where the checkout of `folder` is. `None`: it is in none.
    pub(crate) fn find(
        runs: &Runs,
        folder: &Path,
        base: &Path,
        cancel: &Cancel,
    ) -> Result<Option<Self>, Trouble> {
        let asked = ["rev-parse", "--show-toplevel", "--absolute-git-dir", "--git-common-dir"];
        let said = match runs.ask(folder, &asked, cancel) {
            Ok(said) => said,
            Err(Trouble::Git(overterm_git::program::GitError::Failed { .. })) => return Ok(None),
            Err(trouble) => return Err(trouble),
        };
        let lines: Vec<&str> = said.lines().collect();
        let [worktree, git_folder, common] = lines.as_slice() else { return Ok(None) };
        let worktree = PathBuf::from(worktree);
        let excludes =
            runs.ask(&worktree, &["config", "--path", "--get", "core.excludesFile"], cancel);
        let excludes = excludes.ok().map(|it| it.trim_end_matches(['\n', '\r']).to_owned());
        Ok(Some(Self {
            store: store_of(base, &worktree),
            git_folder: git_folder.into(),
            common: folder.join(common),
            worktree,
            excludes: excludes.filter(|it| !it.is_empty()),
        }))
    }

    pub(crate) fn is_there(&self) -> bool {
        self.store.join("HEAD").is_file()
    }

    /// Nobody else works in the store while this is held, no other Overterm either.
    pub(crate) fn hold(&self) -> io::Result<File> {
        fs::create_dir_all(&self.store)?;
        // To write, though nothing is: Windows locks no file that is only added to.
        let lock = self.store.join("overterm-lock");
        let lock = File::options().create(true).write(true).truncate(false).open(lock)?;
        lock.lock()?;
        Ok(lock)
    }

    /// Makes the store where there is none, and gives it anew what it has of the
    /// repository's.
    pub(crate) fn prepare(&self, runs: &Runs, cancel: &Cancel) -> Result<(), Trouble> {
        if !self.is_there() {
            let init = ["init", "--quiet", "--bare", "--template="];
            self.run(runs, Call::bare(init), cancel)?;
            for (name, value) in
                [("gc.auto", "0"), ("core.logAllRefUpdates", "false"), ("core.fsmonitor", "false")]
            {
                self.run(runs, Call::bare(["config", name, value]), cancel)?;
            }
        }
        let laid = |name: &str, text: &[u8]| -> io::Result<()> {
            let file = self.store.join(name);
            if fs::read(&file).is_ok_and(|there| there == text) {
                return Ok(());
            }
            kept::write(&file, text)
        };
        let objects = self.common.join("objects");
        // git reads a path in quotes as C does: one that begins with a quote or ends a line
        // isn't one of a repository's.
        laid("objects/info/alternates", &[bytes(&objects)?, b"\n".to_vec()].concat())?;
        // Each file's bytes as they are, whatever the repository or the person says.
        laid("info/attributes", b"* -text -filter -ident -working-tree-encoding\n")?;
        laid("info/exclude", &fs::read(self.common.join("info/exclude")).unwrap_or_default())?;
        laid(WHOSE, &[bytes(&self.worktree)?, b"\n".to_vec()].concat())?;
        Ok(())
    }

    /// The person's git is at work here, and still after a moment: a `git diff` writes
    /// the index back, under its lock, when a file's times changed and its bytes didn't
    /// (a restore leaves such a file), even asked to take no optional lock.
    pub(crate) fn is_busy(&self, cancel: &Cancel) -> bool {
        let is_locked =
            || ["index.lock", "HEAD.lock"].iter().any(|lock| self.git_folder.join(lock).exists());
        let begun = Instant::now();
        while is_locked() {
            if begun.elapsed() >= BUSY_FOR || cancel.is_cancelled() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        false
    }

    /// Runs git on the store, with the checkout as its folder.
    pub(crate) fn run(
        &self,
        runs: &Runs,
        call: Call<'_>,
        cancel: &Cancel,
    ) -> Result<Vec<u8>, Trouble> {
        let own = self.store.join("overterm-index");
        let (folder, index) = call.elsewhere.unwrap_or((&self.worktree, &own));
        let mut environment = runs.environment.clone();
        environment.set("GIT_DIR", &self.store);
        if !call.is_bare {
            environment.set("GIT_WORK_TREE", folder);
        }
        environment.set("GIT_INDEX_FILE", index);
        // Neither the person's configuration nor the computer's.
        environment.set("GIT_CONFIG_NOSYSTEM", "1");
        environment.set("GIT_CONFIG_GLOBAL", "/dev/null");
        environment.set("GIT_ATTR_NOSYSTEM", "1");
        environment.set("LC_ALL", "C");
        for (name, value) in call.variables {
            environment.set(*name, *value);
        }
        let mut command = Command::new(&runs.program, environment)
            .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
            // Windows ends a path at 260 letters where nobody asks for more.
            .args(["-c", "core.longpaths=true", "-c", "core.attributesFile=/dev/null"]);
        // Where he names none, git reads the one that is his by its place.
        if let Some(excludes) = &self.excludes {
            command = command.args(["-c", &format!("core.excludesFile={excludes}")]);
        }
        let command = command.args(call.arguments.iter().copied()).directory(folder);
        let run =
            Run::new(command).input(call.input).timeout(Some(LONG)).keep_stdout(Keep::First(NAMES));
        let mut ended = runs.processes.run(run, cancel);
        if let Ok(ended) = &mut ended
            && ended.stopped.is_none()
            && call.also.is_some_and(|code| ended.exit.shell_code() == Some(code))
        {
            return Ok(std::mem::take(&mut ended.stdout));
        }
        let stdout = ended.as_mut().map(|it| (std::mem::take(&mut it.stdout), it.stdout_cut));
        let stdout = stdout.unwrap_or_default();
        answer(&call.arguments, ended)?;
        if stdout.1 {
            return Err(Trouble::Io(io::Error::other("git said more than can be read")));
        }
        Ok(stdout.0)
    }

    pub(crate) fn text(
        &self,
        runs: &Runs,
        call: Call<'_>,
        cancel: &Cancel,
    ) -> Result<String, Trouble> {
        let said = self.run(runs, call, cancel)?;
        Ok(String::from_utf8_lossy(&said).trim().to_owned())
    }

    /// The checkout as it is now, as a tree in the store.
    pub(crate) fn picture(
        &self,
        runs: &Runs,
        limits: &Limits,
        cancel: &Cancel,
    ) -> Result<String, Trouble> {
        if self.is_busy(cancel) {
            return Err(Trouble::Skipped("Not taken: git is busy in this checkout".to_owned()));
        }
        // What will be read, each weighed before any is.
        let asked = ["ls-files", "-z", "-m", "-o", "--exclude-standard"];
        let said = self.run(runs, Call::of(asked), cancel)?;
        let mut names: Vec<&[u8]> = parts(&said).collect();
        names.sort_unstable();
        names.dedup();
        let size = |name: &&[u8]| {
            let file = self.worktree.join(Name(name.to_vec()).path()?);
            Some(fs::symlink_metadata(file).ok().filter(fs::Metadata::is_file)?.len())
        };
        let bytes = names.iter().filter_map(size).sum();
        if let Some(refusal) = limits.refusal(names.len(), bytes) {
            return Err(Trouble::Skipped(refusal));
        }
        // 1: one of them couldn't be read, and the others were.
        let mut add = Call::of(["add", "--all", "--ignore-errors"]);
        add.also = Some(1);
        self.run(runs, add, cancel)?;
        self.text(runs, Call::of(["write-tree"]), cancel)
    }
}

/// A path in a checkout as git has it: with `/`, and whatever bytes it is made of.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Name(pub(crate) Vec<u8>);

impl Name {
    /// `None`: this system has no such path, or it leads out of the checkout.
    pub fn path(&self) -> Option<PathBuf> {
        #[cfg(unix)]
        let path: OsString = std::os::unix::ffi::OsStringExt::from_vec(self.0.clone());
        #[cfg(not(unix))]
        let path = OsString::from(std::str::from_utf8(&self.0).ok()?);
        let path = PathBuf::from(path);
        let is_inside = path.components().all(|part| matches!(part, Component::Normal(_)));
        (is_inside && !self.0.is_empty()).then_some(path)
    }

    pub fn shown(&self) -> String {
        String::from_utf8_lossy(&self.0).into_owned()
    }

    /// The folders that it is in, the outermost first.
    pub(crate) fn above(&self) -> impl Iterator<Item = Name> + '_ {
        let ends = self.0.iter().enumerate().filter(|(_, byte)| **byte == b'/');
        ends.map(|(end, _)| Name(self.0[..end].to_vec()))
    }
}

impl From<&str> for Name {
    fn from(name: &str) -> Self {
        Self(name.as_bytes().to_vec())
    }
}

/// What stands before each NUL.
pub(crate) fn parts(said: &[u8]) -> impl Iterator<Item = &[u8]> {
    said.split(|byte| *byte == 0).filter(|part| !part.is_empty())
}

fn bytes(path: &Path) -> io::Result<Vec<u8>> {
    #[cfg(unix)]
    return Ok(std::os::unix::ffi::OsStrExt::as_bytes(path.as_os_str()).to_vec());
    #[cfg(not(unix))]
    path.to_str()
        .map(|path| path.as_bytes().to_vec())
        .ok_or_else(|| io::Error::other(format!("{} isn't text", path.display())))
}

/// Its name, so that a person finds it, and a hash of where it is. Swift's have the same
/// hash and may have a name that is cut elsewhere.
fn store_of(base: &Path, worktree: &Path) -> PathBuf {
    let hash = Sha256::digest(worktree.to_string_lossy().as_bytes());
    let hash: String = hash.iter().take(8).map(|byte| format!("{byte:02x}")).collect();
    let end = format!("-{hash}.git");
    let there = fs::read_dir(base).into_iter().flatten().flatten().map(|it| it.path());
    let is_its = |path: &PathBuf| path.to_string_lossy().ends_with(&end);
    if let Some(there) = there.into_iter().find(is_its) {
        return there;
    }
    let name = worktree.file_name().unwrap_or_default().to_string_lossy();
    let plain = |letter: char| letter.is_alphanumeric() || matches!(letter, '-' | '_' | '.');
    let name: String =
        name.chars().take(40).map(|letter| if plain(letter) { letter } else { '-' }).collect();
    base.join(format!("{name}{end}"))
}

/// The stores of checkouts that were deleted go with them.
pub(crate) fn forget_deleted(base: &Path, is_deleted: impl Fn(&Path) -> bool) -> io::Result<()> {
    let stores = match fs::read_dir(base) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        stores => stores?,
    };
    for store in stores {
        let store = store?.path();
        let Ok(whose) = fs::read(store.join(WHOSE)) else { continue };
        let whose = whose.strip_suffix(b"\n").unwrap_or(&whose);
        #[cfg(unix)]
        let whose: OsString = std::os::unix::ffi::OsStringExt::from_vec(whose.to_vec());
        #[cfg(not(unix))]
        let whose = String::from_utf8_lossy(whose).into_owned();
        let whose = PathBuf::from(whose);
        if whose.is_absolute() && is_deleted(&whose) {
            fs::remove_dir_all(&store)?;
        }
    }
    Ok(())
}
