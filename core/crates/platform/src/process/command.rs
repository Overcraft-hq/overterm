use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};

/// A child's whole environment. Nothing is inherited without saying so
/// ([`Platform::environment`](crate::Platform::environment)): what reaches a child is a decision, since an
/// app started from a git hook carries that repository's `GIT_DIR`, and one
/// started from a shell carries its credentials.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Environment(BTreeMap<OsString, OsString>);

impl Environment {
    pub fn empty() -> Self {
        Self::default()
    }

    /// This process's own. Not for other crates: in an isolated run it still
    /// names the person's things.
    pub(crate) fn inherited() -> Self {
        std::env::vars_os().collect()
    }

    #[must_use]
    pub fn with(mut self, name: impl Into<OsString>, value: impl Into<OsString>) -> Self {
        self.set(name, value);
        self
    }

    #[must_use]
    pub fn without(mut self, name: impl AsRef<OsStr>) -> Self {
        self.0.remove(name.as_ref());
        self
    }

    pub fn set(&mut self, name: impl Into<OsString>, value: impl Into<OsString>) {
        self.0.insert(name.into(), value.into());
    }

    pub fn get(&self, name: impl AsRef<OsStr>) -> Option<&OsStr> {
        self.0.get(name.as_ref()).map(OsString::as_os_str)
    }

    /// Keeps the variables `keep` says yes to, by name and value.
    pub fn retain(&mut self, mut keep: impl FnMut(&OsStr, &OsStr) -> bool) {
        self.0.retain(|name, value| keep(name, value));
    }

    pub fn iter(&self) -> impl Iterator<Item = (&OsStr, &OsStr)> {
        self.0.iter().map(|(name, value)| (name.as_os_str(), value.as_os_str()))
    }
}

impl<N: Into<OsString>, V: Into<OsString>> FromIterator<(N, V)> for Environment {
    fn from_iter<I: IntoIterator<Item = (N, V)>>(pairs: I) -> Self {
        Self(pairs.into_iter().map(|(name, value)| (name.into(), value.into())).collect())
    }
}

/// Names only: values are where tokens live.
impl fmt::Debug for Environment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys()).finish()
    }
}

/// Where one of a child's three streams goes.
#[derive(Debug, Default)]
pub enum Stream {
    /// Nowhere; as stdin, nothing to read.
    #[default]
    Null,
    /// To this process: [`Child::take_stdout`](super::Child::take_stdout) and the others.
    Piped,
    /// An open file, or anything else that is one to the system.
    File(File),
}

/// What to start: a program by its full path, its arguments, its whole
/// environment and its folder.
pub struct Command {
    pub(crate) program: PathBuf,
    pub(crate) arg0: Option<OsString>,
    pub(crate) arguments: Vec<OsString>,
    pub(crate) environment: Environment,
    pub(crate) directory: Option<PathBuf>,
    pub(crate) stdin: Stream,
    pub(crate) stdout: Stream,
    pub(crate) stderr: Stream,
    #[cfg(unix)]
    pub(crate) descriptors: Vec<(i32, std::os::fd::OwnedFd)>,
}

impl Command {
    /// `program` is a full path; a name is looked for with [`find_program`].
    pub fn new(program: impl Into<PathBuf>, environment: Environment) -> Self {
        Self {
            program: program.into(),
            arg0: None,
            arguments: Vec::new(),
            environment,
            directory: None,
            stdin: Stream::Null,
            stdout: Stream::Null,
            stderr: Stream::Null,
            #[cfg(unix)]
            descriptors: Vec::new(),
        }
    }

    #[must_use]
    pub fn arg(mut self, argument: impl Into<OsString>) -> Self {
        self.arguments.push(argument.into());
        self
    }

    #[must_use]
    pub fn args<A: Into<OsString>>(mut self, arguments: impl IntoIterator<Item = A>) -> Self {
        self.arguments.extend(arguments.into_iter().map(Into::into));
        self
    }

    /// What the program is told its own name is, when not its path: `-zsh`
    /// makes a login shell. Windows has no such thing.
    #[must_use]
    pub fn named(mut self, arg0: impl Into<OsString>) -> Self {
        self.arg0 = Some(arg0.into());
        self
    }

    /// The folder it starts in; without one, this process's.
    #[must_use]
    pub fn directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.directory = Some(directory.into());
        self
    }

    #[must_use]
    pub fn stdin(mut self, stream: Stream) -> Self {
        self.stdin = stream;
        self
    }

    #[must_use]
    pub fn stdout(mut self, stream: Stream) -> Self {
        self.stdout = stream;
        self
    }

    #[must_use]
    pub fn stderr(mut self, stream: Stream) -> Self {
        self.stderr = stream;
        self
    }

    /// Hands the child an open descriptor under `number` (3 or more), as
    /// `/dev/fd/<number>`. Every other one of this process's is closed in
    /// the child. Windows has no numbered descriptors: there a handle will be
    /// named on the command line instead.
    #[cfg(unix)]
    #[must_use]
    pub fn descriptor(mut self, number: i32, descriptor: impl Into<std::os::fd::OwnedFd>) -> Self {
        self.descriptors.push((number, descriptor.into()));
        self
    }

    pub fn program(&self) -> &Path {
        &self.program
    }
}

/// The program and how many arguments: an argument may hold what isn't for a log.
impl fmt::Debug for Command {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Command")
            .field("program", &self.program)
            .field("arguments", &self.arguments.len())
            .field("directory", &self.directory)
            .field("environment", &self.environment)
            .finish_non_exhaustive()
    }
}

/// The program called `name` in `environment`'s `PATH`: the first that is
/// there and may be run. Relative folders in `PATH` are passed over: what
/// they mean depends on where one stands. An app started from the Finder or a
/// desktop has a short `PATH`: ask with the login shell's environment.
pub fn find_program(name: &str, environment: &Environment) -> Option<PathBuf> {
    if name.is_empty() || Path::new(name).components().count() != 1 {
        return None;
    }
    let path = environment.get("PATH")?;
    let folders = std::env::split_paths(path).filter(|folder| folder.is_absolute());
    for folder in folders {
        for candidate in names(name) {
            let program = folder.join(candidate);
            if may_run(&program) {
                return Some(program);
            }
        }
    }
    None
}

#[cfg(unix)]
fn names(name: &str) -> [String; 1] {
    [name.to_owned()]
}

/// The endings a program has on Windows: `.cmd` and `.bat` are scripts that
/// only `cmd.exe` runs, and quoting for it is another matter.
#[cfg(windows)]
fn names(name: &str) -> [String; 2] {
    [name.to_owned(), format!("{name}.exe")]
}

#[cfg(unix)]
fn may_run(program: &Path) -> bool {
    program.is_file() && rustix::fs::access(program, rustix::fs::Access::EXEC_OK).is_ok()
}

#[cfg(windows)]
fn may_run(program: &Path) -> bool {
    program.is_file()
        && program.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("exe"))
}
