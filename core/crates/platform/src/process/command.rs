use std::collections::BTreeMap;
use std::ffi::{OsStr, OsString};
use std::fmt;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::time::Duration;

#[cfg(windows)]
use super::windows::line::Word;
use crate::sealed::Lent;

/// A child's whole environment. Nothing is inherited without saying so
/// ([`Platform::environment`](crate::Platform::environment)): what reaches a child is a decision, since an
/// app started from a git hook carries that repository's `GIT_DIR`, and one
/// started from a shell carries its credentials.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Environment(BTreeMap<Name, OsString>);

/// A variable's name. Windows doesn't tell `Path` from `PATH`: there the
/// spelling that was first stays, and any finds it.
#[derive(Clone)]
struct Name(OsString);

impl Name {
    #[cfg(unix)]
    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        self.0.cmp(&other.0)
    }

    /// By capitals, letter by letter: also the order the system wants them in.
    #[cfg(windows)]
    fn compare(&self, other: &Self) -> std::cmp::Ordering {
        use std::os::windows::ffi::OsStrExt;
        fn capital(unit: u16) -> u16 {
            let Some(letter) = char::from_u32(unit.into()) else { return unit };
            let mut capitals = letter.to_uppercase();
            match (capitals.next(), capitals.next()) {
                // `ı` is not the system's `I`.
                (Some(one), None) if one.is_ascii() == letter.is_ascii() => {
                    u16::try_from(u32::from(one)).unwrap_or(unit)
                }
                _ => unit,
            }
        }
        self.0.encode_wide().map(capital).cmp(other.0.encode_wide().map(capital))
    }
}

impl Ord for Name {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.compare(other)
    }
}

impl PartialOrd for Name {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq for Name {
    fn eq(&self, other: &Self) -> bool {
        self.compare(other).is_eq()
    }
}

impl Eq for Name {}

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
        self.0.remove(&Name(name.as_ref().to_owned()));
        self
    }

    pub fn set(&mut self, name: impl Into<OsString>, value: impl Into<OsString>) {
        self.0.insert(Name(name.into()), value.into());
    }

    pub fn get(&self, name: impl AsRef<OsStr>) -> Option<&OsStr> {
        self.0.get(&Name(name.as_ref().to_owned())).map(OsString::as_os_str)
    }

    /// Keeps the variables `keep` says yes to, by name and value.
    pub fn retain(&mut self, mut keep: impl FnMut(&OsStr, &OsStr) -> bool) {
        self.0.retain(|name, value| keep(&name.0, value));
    }

    pub fn iter(&self) -> impl Iterator<Item = (&OsStr, &OsStr)> {
        self.0.iter().map(|(name, value)| (name.0.as_os_str(), value.as_os_str()))
    }
}

impl<N: Into<OsString>, V: Into<OsString>> FromIterator<(N, V)> for Environment {
    fn from_iter<I: IntoIterator<Item = (N, V)>>(pairs: I) -> Self {
        Self(pairs.into_iter().map(|(name, value)| (Name(name.into()), value.into())).collect())
    }
}

/// Names only: values are where tokens live.
impl fmt::Debug for Environment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_set().entries(self.0.keys().map(|name| &name.0)).finish()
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

/// What a [confined](Command::confined) child may use at most.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Confined {
    /// In bytes, all of the program's own. More isn't given.
    pub memory: u64,
    /// Of the processor's time, without what the system spends for it. The
    /// system ends what has had it, within some ten seconds: that is how often
    /// it looks.
    pub processor: Duration,
}

/// What to start: a program by its full path, its arguments, its whole
/// environment and its folder.
///
/// On Windows that may be a `.cmd` or a `.bat`. Of one that npm, pnpm or yarn
/// made, what it starts is started ([`Shim`](super::Shim)); any other is for
/// `cmd.exe`, and gets its arguments whole too, but none of more than one line
/// and not more than 8,000 letters of them.
pub struct Command {
    pub(crate) program: PathBuf,
    pub(crate) arg0: Option<OsString>,
    #[cfg(unix)]
    pub(crate) arguments: Vec<OsString>,
    #[cfg(windows)]
    pub(crate) arguments: Vec<Word>,
    pub(crate) environment: Environment,
    pub(crate) directory: Option<PathBuf>,
    pub(crate) purpose: Option<String>,
    pub(crate) stdin: Stream,
    pub(crate) stdout: Stream,
    pub(crate) stderr: Stream,
    #[cfg(windows)]
    pub(crate) confined: Option<Confined>,
    #[cfg(windows)]
    pub(crate) kept: Vec<std::os::windows::io::OwnedHandle>,
    #[cfg(windows)]
    pub(crate) lent: Option<Lent>,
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
            purpose: None,
            stdin: Stream::Null,
            stdout: Stream::Null,
            stderr: Stream::Null,
            #[cfg(windows)]
            confined: None,
            #[cfg(windows)]
            kept: Vec::new(),
            #[cfg(windows)]
            lent: None,
            #[cfg(unix)]
            descriptors: Vec::new(),
        }
    }

    #[must_use]
    pub fn arg(mut self, argument: impl Into<OsString>) -> Self {
        #[cfg(unix)]
        self.arguments.push(argument.into());
        #[cfg(windows)]
        self.arguments.push(Word::Argument(argument.into()));
        self
    }

    /// Adds `text` to the command line as it is, after a space. Windows gives
    /// a program one line of text; most cut it up as the C runtime does,
    /// which [`arg`](Self::arg) quotes for, and `cmd.exe` doesn't. Never with
    /// anything in it that somebody else chose.
    #[cfg(windows)]
    #[must_use]
    pub fn raw(mut self, text: impl Into<OsString>) -> Self {
        self.arguments.push(Word::Raw(text.into()));
        self
    }

    #[must_use]
    pub fn args<A: Into<OsString>>(mut self, arguments: impl IntoIterator<Item = A>) -> Self {
        for argument in arguments {
            self = self.arg(argument);
        }
        self
    }

    /// What the program is told its own name is, when not its path: `-zsh`
    /// makes a login shell. Windows has no such thing: it says nothing there.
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

    /// What it is started for, for whoever lists what the app runs
    /// ([`Processes::purposes`](super::Processes::purposes)). The program hears
    /// nothing of it. Never with a secret, or with what only one page may show.
    #[must_use]
    pub fn purpose(mut self, what: impl Into<String>) -> Self {
        self.purpose = Some(what.into());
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

    /// For a program that reads what may have been made to harm: on Windows it
    /// is started in an `AppContainer` without capabilities. It has its three
    /// streams and what every app of the Store may read, which is the
    /// system's own files and those of programs installed for everybody. No
    /// file of the person's, no network, no other program, and no console: it
    /// can't be asked to end, and is killed at once. It starts in the
    /// system's folder. A library beside the program is among what it can't
    /// read, when the app is installed for one person: link it in. All of them
    /// are in one container, so not closed off from each other. The first
    /// leaves the container's profile on the computer, a folder and keys in the
    /// registry; an isolated run's and a test's goes when they have none any
    /// more (`windows/container.rs`).
    ///
    /// **On macOS and Linux this does nothing.** There a program can give all
    /// of that up by itself, and has to, before it reads its first byte.
    /// Neither does it make up for that on Windows: what a program can give up
    /// there it gives up all the same, for this leaves open what it says.
    #[must_use]
    #[cfg_attr(not(windows), allow(unused_mut, unused_variables, reason = "nothing is done there"))]
    pub fn confined(mut self, bounds: Confined) -> Self {
        #[cfg(windows)]
        {
            self.confined = Some(bounds);
        }
        self
    }

    /// Hands the child an open descriptor under `number` (3 or more), as
    /// `/dev/fd/<number>`. Every other one of this process's is closed in
    /// the child. Windows has no numbered descriptors: there a program can be
    /// given a file to keep open (`keeps_open`), and is told of it by its name.
    #[cfg(unix)]
    #[must_use]
    pub fn descriptor(mut self, number: i32, descriptor: impl Into<std::os::fd::OwnedFd>) -> Self {
        self.descriptors.push((number, descriptor.into()));
        self
    }

    /// Gives it a [`Sealed`](crate::sealed::Sealed) file, whose
    /// [`name`](Lent::name) is among its arguments. Descriptor 3 is that file's
    /// on macOS and Linux; on Windows the copy is deleted once the program has
    /// ended and what stands for it is dropped, a [`Child`](super::Child) or a
    /// run. One for each program.
    #[must_use]
    pub fn reading(mut self, lent: Lent) -> Self {
        #[cfg(unix)]
        self.descriptors.push((crate::sealed::NUMBER, lent.0.0.into()));
        #[cfg(windows)]
        {
            self.lent = Some(lent);
        }
        self
    }

    /// Has the child keep `file` open for as long as it runs, however the app
    /// goes. Nobody tells it of that; it is for what the file's other users
    /// may do meanwhile, which is what this handle was opened to share: one
    /// that shares only the reading lets nobody change, rename or delete the
    /// file. Not for one in a terminal, which has the terminal and nothing
    /// else, nor for a confined one.
    #[cfg(windows)]
    #[must_use]
    pub fn keeps_open(mut self, file: impl Into<std::os::windows::io::OwnedHandle>) -> Self {
        self.kept.push(file.into());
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
/// desktop has a short `PATH`: ask with the login shell's environment. On
/// Windows it may be a `.cmd`, which is started as any other: see [`Command`].
pub fn find_program(name: &str, environment: &Environment) -> Option<PathBuf> {
    if name.is_empty() || Path::new(name).components().count() != 1 {
        return None;
    }
    let path = environment.get("PATH")?;
    let folders = std::env::split_paths(path).filter(|folder| folder.is_absolute());
    folders.into_iter().find_map(|folder| in_folder(&folder, name))
}

/// The same in one folder.
pub(super) fn in_folder(folder: &Path, name: &str) -> Option<PathBuf> {
    names(name).into_iter().map(|name| folder.join(name)).find(|program| may_run(program))
}

#[cfg(unix)]
fn names(name: &str) -> [String; 1] {
    [name.to_owned()]
}

/// The endings a program has on Windows, in the system's order. Beside npm's
/// `.cmd` is a script without one, for another shell.
#[cfg(windows)]
const ENDINGS: [&str; 3] = ["exe", "bat", "cmd"];

#[cfg(windows)]
fn names(name: &str) -> [String; 4] {
    let [exe, bat, cmd] = ENDINGS.map(|ending| format!("{name}.{ending}"));
    [name.to_owned(), exe, bat, cmd]
}

#[cfg(unix)]
fn may_run(program: &Path) -> bool {
    program.is_file() && rustix::fs::access(program, rustix::fs::Access::EXEC_OK).is_ok()
}

/// The Store puts a stand-in for a program in the person's `WindowsApps`
/// (PowerShell 7 is there so): it can be started and not opened, so it is
/// asked about itself and not what it points at.
#[cfg(windows)]
fn may_run(program: &Path) -> bool {
    program.symlink_metadata().is_ok_and(|facts| !facts.is_dir())
        && program
            .extension()
            .is_some_and(|ending| ENDINGS.iter().any(|known| ending.eq_ignore_ascii_case(known)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_the_same_in_any_case_only_on_windows() {
        let mut environment = Environment::empty().with("Path", "a").with("KIŞ", "b");
        environment.set("PATH", "c");
        let names: Vec<_> = environment.iter().map(|(name, _)| name.to_owned()).collect();
        if cfg!(windows) {
            assert_eq!(names, ["KIŞ", "Path"], "as it was spelled first");
            assert_eq!(environment.get("path"), Some(OsStr::new("c")));
            assert_eq!(environment.get("kiş"), Some(OsStr::new("b")));
            assert_eq!(environment.get("kış"), None);
            assert_eq!(environment.without("pAtH").get("PATH"), None);
        } else {
            assert_eq!(names, ["KIŞ", "PATH", "Path"]);
            assert_eq!(environment.get("path"), None);
        }
    }
}
