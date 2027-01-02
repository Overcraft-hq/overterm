//! The person's own GitHub CLI, run like git: its login is gh's, never
//! Overterm's, and everything GitHub goes through it. A run takes its thread
//! until gh answers; hand it to a [`Runner`] on the interface's.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_platform::process::{
    Cancel, Command, Environment, Exit, Finished, Keep, ProcessError, Processes, Run, Runner,
    Running, Stopped, find_program,
};

/// How long gh may take: the Swift app's too.
pub const TIMEOUT: Duration = Duration::from_secs(120);
/// What a run keeps of its output.
pub const OUTPUT: usize = 32 << 20;

/// Where gh's installers put it, looked at before the `PATH`: an app started
/// from the Finder has no Homebrew on its own.
#[cfg(target_os = "macos")]
pub const FOLDERS: [&str; 3] = ["/opt/homebrew/bin", "/usr/local/bin", "/usr/bin"];
#[cfg(not(target_os = "macos"))]
pub const FOLDERS: [&str; 0] = [];

/// What an isolated run's harness hands it for a gh of its own: a scenario's
/// stand-in that answers from files, never GitHub (`overterm_platform::HANDED`).
pub const STAND_IN: &str = "OVERTERM_GH";

/// What gh said, or why it said nothing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum GhError {
    NotInstalled,
    /// Its failure, said plainly ([`message`]).
    Failed(String),
    Cancelled,
}

impl fmt::Display for GhError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GhError::NotInstalled => f.write_str(
                "The GitHub CLI (gh) isn't installed — brew install gh, then gh auth login.",
            ),
            GhError::Failed(message) => f.write_str(message),
            GhError::Cancelled => f.write_str("gh was stopped."),
        }
    }
}

impl std::error::Error for GhError {}

/// gh's stderr, said plainly for the cases people hit.
pub fn message(stderr: &str) -> String {
    let text = stderr.trim();
    if text.contains("gh auth login") || text.contains("not logged") {
        return "Not logged in to GitHub — run gh auth login.".to_owned();
    }
    if text.contains("no git remotes") || text.contains("none of the git remotes") {
        return "This repository has no GitHub remote.".to_owned();
    }
    if text.contains("no pull requests found") {
        return "No pull request for this branch.".to_owned();
    }
    if text.is_empty() { "gh failed.".to_owned() } else { text.to_owned() }
}

/// gh, where it is.
#[derive(Debug, Clone)]
pub struct Gh {
    processes: Processes,
    program: PathBuf,
    environment: Environment,
}

impl Gh {
    /// gh in [`FOLDERS`], else on `environment`'s `PATH`; none where it
    /// isn't installed. An isolated run that its harness handed a stand-in
    /// ([`STAND_IN`], an absolute path to a file) runs that one alone.
    pub fn find(processes: &Processes, environment: &Environment) -> Option<Gh> {
        let isolated = environment.get(overterm_platform::ISOLATED).is_some();
        if let Some(stand_in) = environment.get(STAND_IN).filter(|_| isolated) {
            let stand_in = PathBuf::from(stand_in);
            let is_file = stand_in.is_absolute() && stand_in.is_file();
            return is_file.then(|| Gh::at(processes, stand_in, environment));
        }
        let installed = FOLDERS.iter().map(|it| it.to_string());
        let inherited = environment.get("PATH").map(|it| it.to_string_lossy().into_owned());
        let path: Vec<String> = installed.chain(inherited).collect();
        let joined = std::env::join_paths(path).ok()?;
        let lookup = environment.clone().with("PATH", joined.to_string_lossy().as_ref());
        let program = find_program("gh", &lookup)?;
        Some(Gh::at(processes, program, environment))
    }

    /// `program`, run with `environment` made a git child's: it names no
    /// other repository and asks nobody for anything.
    pub fn at(processes: &Processes, program: impl Into<PathBuf>, environment: &Environment) -> Gh {
        Gh {
            processes: processes.clone(),
            program: program.into(),
            environment: overterm_git::program::environment_for_git(environment),
        }
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    /// The bounded run of `arguments` in `directory`.
    pub fn read(&self, directory: &Path, arguments: &[String]) -> Run {
        let command = Command::new(&self.program, self.environment.clone())
            .args(arguments.iter().map(String::as_str))
            .directory(directory);
        Run::new(command).timeout(Some(TIMEOUT)).keep_stdout(Keep::First(OUTPUT))
    }

    /// Runs `arguments` in `directory` on this thread: what gh printed
    /// when it succeeded.
    pub fn run(
        &self,
        directory: &Path,
        arguments: &[String],
        cancel: &Cancel,
    ) -> Result<String, GhError> {
        answer(self.processes.run(self.read(directory, arguments), cancel))
    }

    /// The same on `runner`'s threads; its end read by [`answer`].
    pub fn start(&self, runner: &Runner, directory: &Path, arguments: &[String]) -> Running {
        runner.run(self.read(directory, arguments))
    }
}

/// What a finished run of gh answers.
pub fn answer(ended: Result<Finished, ProcessError>) -> Result<String, GhError> {
    let ended = match ended {
        Ok(ended) => ended,
        Err(ProcessError::Cancelled) => return Err(GhError::Cancelled),
        Err(error) => return Err(GhError::Failed(message(&error.to_string()))),
    };
    match ended.stopped {
        Some(Stopped::TimedOut) => {
            return Err(GhError::Failed(format!("gh timed out after {} s", TIMEOUT.as_secs())));
        }
        Some(Stopped::HadEnough) | None => {}
        Some(_) => return Err(GhError::Cancelled),
    }
    if !ended.succeeded() || !matches!(ended.exit, Exit::Code(0)) {
        return Err(GhError::Failed(message(&String::from_utf8_lossy(&ended.stderr))));
    }
    Ok(String::from_utf8_lossy(&ended.stdout).into_owned())
}
