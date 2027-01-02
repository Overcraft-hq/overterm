//! The person's own `git`, run in a checkout: credentials stay with git, and
//! it is never a library's. A run takes its thread until git answers, so it
//! never runs on the interface's: hand it to a [`Runner`] there.
//!
//! What would make git work in another repository than the folder it runs in
//! (a hook's `GIT_DIR`, an app started from one), or read a path of ours in
//! another way, is left out of its environment; it asks nobody for anything, and takes no lock a commit waits
//! for. Its output is bounded, and it is stopped at a timeout.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_platform::process::{
    Cancel, Command, Environment, Finished, Keep, ProcessError, Processes, Run, Runner, Running,
    find_program,
};

use crate::container;

/// What says which repository git works in, rather than the folder it runs in, and what
/// makes a path of ours something else than we wrote.
pub const REPOSITORY_VARIABLES: [&str; 20] = [
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_CONFIG",
    "GIT_CONFIG_COUNT",
    "GIT_CONFIG_PARAMETERS",
    "GIT_DIR",
    "GIT_GLOB_PATHSPECS",
    "GIT_GRAFT_FILE",
    "GIT_ICASE_PATHSPECS",
    "GIT_IMPLICIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_INTERNAL_SUPER_PREFIX",
    "GIT_LITERAL_PATHSPECS",
    "GIT_NOGLOB_PATHSPECS",
    "GIT_NO_REPLACE_OBJECTS",
    "GIT_OBJECT_DIRECTORY",
    "GIT_PREFIX",
    "GIT_REPLACE_REF_BASE",
    "GIT_SHALLOW_FILE",
    "GIT_WORK_TREE",
];

/// How long a read may take: the Swift app's too.
pub const TIMEOUT: Duration = Duration::from_secs(30);
/// What a read keeps of its output: a big repository's log page is far less.
pub const OUTPUT: usize = 32 << 20;

/// git, found on the environment's `PATH`.
#[derive(Debug, Clone)]
pub struct Git {
    processes: Processes,
    path: PathBuf,
    environment: Environment,
}

/// What git said, or why it said nothing useful.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GitError {
    /// It couldn't be started, or was cancelled first.
    Start(String),
    /// It ended without success: its status (`None`: stopped, or by a
    /// signal) and what it wrote to stderr.
    Failed {
        arguments: Vec<String>,
        status: Option<i32>,
        stderr: String,
    },
    TimedOut {
        arguments: Vec<String>,
    },
}

impl fmt::Display for GitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GitError::Start(why) => write!(f, "git could not start: {why}"),
            GitError::Failed { arguments, stderr, .. } if stderr.trim().is_empty() => {
                write!(f, "git {} failed", arguments.first().map_or("", String::as_str))
            }
            GitError::Failed { stderr, .. } => f.write_str(stderr.trim()),
            GitError::TimedOut { arguments } => {
                write!(
                    f,
                    "git {} timed out after {} s",
                    arguments.first().map_or("", String::as_str),
                    TIMEOUT.as_secs()
                )
            }
        }
    }
}

impl std::error::Error for GitError {}

/// What a successful read printed: as text, lossily where it isn't UTF-8,
/// and whether it was cut at its bound.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Output {
    pub text: String,
    pub cut: bool,
}

impl Git {
    /// `None`: there is no `git` on the environment's `PATH`.
    pub fn new(processes: &Processes, environment: &Environment) -> Option<Git> {
        let path = find_program("git", environment)?;
        Some(Git {
            processes: processes.clone(),
            path,
            environment: environment_for_git(environment),
        })
    }

    /// Where git is.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The command for `arguments` in `directory`; no program of the
    /// repository's own is started to find what changed, and in a container's
    /// worktree none at all.
    pub fn command(&self, directory: &Path, arguments: &[&str]) -> Command {
        Command::new(&self.path, self.environment.clone())
            .args(container::first(directory).iter().copied())
            .args(arguments.iter().copied())
            .directory(directory)
    }

    /// The bounded run for `arguments`: [`TIMEOUT`], [`OUTPUT`] kept, git's
    /// credential cache left to live.
    pub fn read(&self, directory: &Path, arguments: &[&str]) -> Run {
        Run::new(self.command(directory, arguments))
            .timeout(Some(TIMEOUT))
            .keep_stdout(Keep::First(OUTPUT))
            .leftovers(overterm_platform::process::Leftovers::Leave)
    }

    /// Runs `arguments` in `directory` on this thread, and answers what git
    /// printed when it succeeded.
    pub fn run(
        &self,
        directory: &Path,
        arguments: &[&str],
        cancel: &Cancel,
    ) -> Result<Output, GitError> {
        let ended = self.processes.run(self.read(directory, arguments), cancel);
        answer(arguments, ended)
    }

    /// What changes the repository, or reaches a server: for as long as it takes.
    pub fn work(
        &self,
        directory: &Path,
        arguments: &[&str],
        cancel: &Cancel,
    ) -> Result<Output, GitError> {
        let ended = self.processes.run(self.read(directory, arguments).timeout(None), cancel);
        answer(arguments, ended)
    }

    /// Runs `arguments` with `extra` in git's environment and its own
    /// `timeout` (none: as long as it takes — a rebase of a long branch).
    pub fn run_with(
        &self,
        directory: &Path,
        arguments: &[&str],
        extra: &[(&str, &str)],
        timeout: Option<Duration>,
        cancel: &Cancel,
    ) -> Result<Output, GitError> {
        let run = self.read_with(directory, arguments, extra).timeout(timeout);
        answer(arguments, self.processes.run(run, cancel))
    }

    /// The run for `arguments` with `extra` in git's environment, for a
    /// [`Runner`]: [`TIMEOUT`] unless it says another.
    pub fn read_with(&self, directory: &Path, arguments: &[&str], extra: &[(&str, &str)]) -> Run {
        let mut environment = self.environment.clone();
        for (name, value) in extra {
            environment.set(*name, *value);
        }
        let command = Command::new(&self.path, environment)
            .args(container::first(directory).iter().copied())
            .args(arguments.iter().copied())
            .directory(directory);
        Run::new(command)
            .timeout(Some(TIMEOUT))
            .keep_stdout(Keep::First(OUTPUT))
            .leftovers(overterm_platform::process::Leftovers::Leave)
    }

    /// The same as [`run`](Self::run), on `runner`'s threads: a future for the interface to await.
    pub fn start(&self, runner: &Runner, directory: &Path, arguments: &[&str]) -> Running {
        runner.run(self.read(directory, arguments))
    }
}

/// What a finished run of `arguments` answers.
pub fn answer(
    arguments: &[&str],
    ended: Result<Finished, ProcessError>,
) -> Result<Output, GitError> {
    let owned = || arguments.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
    let ended = ended.map_err(|error| GitError::Start(error.to_string()))?;
    if matches!(ended.stopped, Some(overterm_platform::process::Stopped::TimedOut)) {
        return Err(GitError::TimedOut { arguments: owned() });
    }
    if !ended.succeeded() {
        let status = match ended.exit {
            overterm_platform::process::Exit::Code(code) if ended.stopped.is_none() => Some(code),
            _ => None,
        };
        return Err(GitError::Failed {
            arguments: owned(),
            status,
            stderr: String::from_utf8_lossy(&ended.stderr).into_owned(),
        });
    }
    Ok(Output { text: String::from_utf8_lossy(&ended.stdout).into_owned(), cut: ended.stdout_cut })
}

/// A git child's environment: `inherited` without what names another
/// repository or changes what a path means, asking nobody, taking no optional lock.
pub fn environment_for_git(inherited: &Environment) -> Environment {
    let mut environment = inherited.clone();
    environment
        .retain(|name, _| !REPOSITORY_VARIABLES.iter().any(|one| name.eq_ignore_ascii_case(one)));
    environment.set("GIT_TERMINAL_PROMPT", "0");
    environment.set("GIT_OPTIONAL_LOCKS", "0");
    environment
}
