//! Terraform started, read and ended.

use std::collections::BTreeSet;
use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_masking::excerpt;
use overterm_platform::process::{
    Command, Environment, Exit, Finished, Keep, ProcessError, Processes, Run, Runner, Signal,
    Stopped,
};
use overterm_platform::{Folder, Folders, Platform};
use overterm_terraform::diagnostic::Validation;
use overterm_terraform::disk::{Checkout, Root, is_workspace};
use overterm_terraform::said::escaped;
use overterm_terraform::testing::Reach;
use overterm_terraform::version::{self, OpenTofu, Version};

use crate::environment::{self, Purpose};
use crate::find::{Asked, NotFound, Places};
use crate::line::Line;
use crate::log::Log;
use crate::long::is_hcp;
use crate::plan_file::{self, PlanFile};
use crate::scratch::Scratch;
use crate::session::Session;
use crate::turns::{Turns, Who};

/// How long a terraform has that was asked to end: one that only reads holds nothing.
const GRACE: Duration = Duration::from_secs(2);
/// How many run at a time, the others in line: a folder that is saved again and again
/// starts its providers each time.
const AT_ONCE: usize = 4;
/// Of the long ones, on threads of their own: a plan may wait ten minutes for a cloud,
/// and nobody's text would be formatted meanwhile.
const LONG_AT_ONCE: usize = 8;

/// What starts terraform, one for the app. Clones are the same one.
///
/// All it answers with is a future, for any executor but the interface's: it looks at
/// files on the way. **Dropped before it is done, the run is ended.**
#[derive(Clone, Debug)]
pub struct Runs {
    /// What starts the one that outlives the app.
    pub(crate) processes: Processes,
    runner: Runner,
    pub(crate) long: Runner,
    pub(crate) turns: Turns,
    pub(crate) log: Log,
    environment: Environment,
    pub(crate) places: Places,
    pub(crate) scratch: Scratch,
    pub(crate) folders: Folders,
    time: Option<Duration>,
}

impl Runs {
    /// `environment` is that of the person's login shell. When that has changed there is
    /// another of these, for the same `session`: who is at which state is the session's to
    /// know.
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        environment: &Environment,
        session: &Session,
    ) -> Self {
        Self {
            processes: processes.clone(),
            runner: Runner::new(processes, AT_ONCE),
            long: Runner::new(processes, LONG_AT_ONCE),
            turns: session.turns().clone(),
            log: session.log().clone(),
            environment: environment.clone(),
            places: Places::of(platform, environment),
            scratch: Scratch::new(platform.folders().path(Folder::Cache).join("terraform")),
            folders: platform.folders().clone(),
            time: None,
        }
    }

    /// The most time that a short run has, in place of its own: a test doesn't wait for
    /// half a minute.
    #[must_use]
    pub fn within(mut self, time: Duration) -> Self {
        self.time = Some(time);
        self
    }

    /// Where the next plan is written.
    pub fn plan_file(&self) -> io::Result<PlanFile> {
        plan_file::make(&self.folders)
    }

    /// Deletes the plans that earlier runs of the app left, each with every secret in the
    /// clear: one that was let go may have written its plan when nobody was there to take
    /// it. At the app's start, on a thread of its own. Another app that runs keeps its
    /// own, and what belongs to an apply isn't here.
    pub fn clear_plans(&self) -> io::Result<()> {
        plan_file::clear(&self.folders)
    }

    /// The terraform of `folder`, which it will run in. It may ask a version manager.
    pub async fn find(&self, folder: &Path, asked: Asked<'_>) -> Result<Terraform, NotFound> {
        let program = self.places.find(&self.runner, &plain(folder), asked).await?;
        Ok(Terraform { runs: self.clone(), program, folder: plain(folder) })
    }
}

/// The same folder as people write it. Windows gives a path without links as
/// `\\?\C:\acme`, which not every program takes for the folder it is in, and a root's own path
/// has the `/` of its repository: `C:\acme\envs/dev`.
fn plain(folder: &Path) -> PathBuf {
    let rest = folder.to_str().and_then(|it| it.strip_prefix(r"\\?\"));
    let on_a_drive = rest.filter(|rest| cfg!(windows) && rest.as_bytes().get(1) == Some(&b':'));
    let folder = on_a_drive.map_or(folder, Path::new);
    if cfg!(windows) { folder.components().collect() } else { folder.to_owned() }
}

/// A folder's terraform: a root's, or a module's.
#[derive(Clone, Debug)]
pub struct Terraform {
    runs: Runs,
    program: PathBuf,
    folder: PathBuf,
}

/// Which files are asked about.
#[derive(Clone, Copy, Debug)]
pub enum Files<'a> {
    /// All of a checkout. It is one that [`Checkout::open`] took: never the person's
    /// whole home.
    Below(&'a Checkout),
    /// Those of the folder alone.
    OfTheFolder,
}

impl Terraform {
    pub fn program(&self) -> &Path {
        &self.program
    }

    pub(crate) fn folder(&self) -> &Path {
        &self.folder
    }

    /// `terraform`, or `tofu`.
    pub(crate) fn tool(&self) -> String {
        self.program.file_stem().unwrap_or_default().to_string_lossy().into_owned()
    }

    /// Whether this program reads `root` as whoever wrote it does.
    pub(crate) fn reads(&self, root: &Root) -> Result<(), Refused> {
        match &root.tofu {
            Some(sign) if self.tool() != "tofu" => Err(Refused::IsTofus(sign.clone())),
            _ => Ok(()),
        }
    }

    pub(crate) fn runs(&self) -> &Runs {
        &self.runs
    }

    /// How long a short run has that would have `time`.
    pub(crate) fn time(&self, time: Duration) -> Duration {
        self.runs.time.unwrap_or(time)
    }

    pub(crate) fn environment(
        &self,
        purpose: Purpose,
        workspace: Option<&str>,
        folder: &Path,
    ) -> Environment {
        environment::of(purpose, workspace, &self.runs.environment, folder, &self.runs.scratch)
    }

    /// `text` as `terraform fmt` has it. No file is read and none written.
    pub async fn format(&self, text: &str) -> Result<String, Error> {
        let line = Line::Format;
        let ended =
            self.run_in(&self.folder, line, None, None, Some(text.as_bytes().to_vec())).await?;
        match ended.exit {
            Exit::Code(0) => {
                String::from_utf8(ended.stdout).map_err(|_| Error::Unreadable(line.name()))
            }
            _ => Err(failed(line.name(), &ended)),
        }
    }

    /// The files that aren't as `terraform fmt` has them, by their paths from the folder
    /// or the checkout's top. They are left as they are.
    pub async fn unformatted(&self, files: Files<'_>) -> Result<Vec<String>, Error> {
        let (folder, below) = match files {
            Files::Below(checkout) => (plain(checkout.top()), true),
            Files::OfTheFolder => (self.folder.clone(), false),
        };
        let line = Line::CheckFormat { below };
        let ended = self.run_in(&folder, line, None, None, None).await?;
        let listed = String::from_utf8_lossy(&ended.stdout);
        let listed: Vec<String> =
            listed.lines().filter(|name| !name.is_empty()).map(str::to_owned).collect();
        match ended.exit {
            Exit::Code(0) => Ok(Vec::new()),
            Exit::Code(3) if !listed.is_empty() => Ok(listed),
            _ => Err(failed(line.name(), &ended)),
        }
    }

    /// What is wrong with the folder's configuration. It starts the providers that
    /// `init` left there, and only the person may have it do so for a checkout that is
    /// somebody else's.
    pub async fn validate(&self) -> Result<Validation, Error> {
        let line = Line::Validate;
        let ended = self.run(line, None).await?;
        // It ends with 1 where something is wrong, and says what all the same.
        match Validation::read(&ended.stdout) {
            Ok(validation) => Ok(validation),
            Err(error) if ended.exit.succeeded() => Err(Error::Answer(line.name(), error)),
            Err(_) => Err(failed(line.name(), &ended)),
        }
    }

    pub async fn version(&self) -> Result<Version, Error> {
        let line = Line::Version;
        let ended = self.run(line, None).await?;
        match ended.exit {
            Exit::Code(0) => {
                version::answered(&ended.stdout).map_err(|error| Error::Answer(line.name(), error))
            }
            _ => Err(failed(line.name(), &ended)),
        }
    }

    /// The workspaces that the folder's backend has. It is asked with the person's
    /// credentials.
    pub async fn workspaces(&self) -> Result<Vec<String>, Error> {
        let line = Line::Workspaces;
        let ended = self.run(line, None).await?;
        if !ended.exit.succeeded() {
            return Err(failed(line.name(), &ended));
        }
        // `* default`, the star at the one that is selected.
        let listed = String::from_utf8_lossy(&ended.stdout);
        let names = listed.lines().map(|line| line.trim_start_matches(['*', ' ']).trim_end());
        Ok(names.filter(|name| is_workspace(name)).map(str::to_owned).collect())
    }

    /// Has the folder of `root` be in the workspace `name` from now on, for whoever runs a
    /// terraform there next. One that isn't there is an error, and isn't made.
    pub async fn select(&self, root: &Root, name: &str) -> Result<(), Refused> {
        if root.backend().as_ref().is_some_and(is_hcp) {
            return Err(Refused::RunsElsewhere);
        }
        if root.has_changed_since_init() {
            return Err(Refused::BackendChanged);
        }
        if !is_workspace(name) {
            return Err(Refused::NoWorkspace(escaped(name).into_owned()));
        }
        let line = Line::Select;
        let ended = self.run_in(&self.folder, line, Some(name), None, None).await;
        match ended.map_err(Refused::NotSelected)? {
            ended if ended.exit.succeeded() => Ok(()),
            ended => Err(Refused::NotSelected(failed(line.name(), &ended))),
        }
    }

    /// The workspace that `root` has selected, if a run may go there.
    pub(crate) async fn workspace<'r>(&self, root: &'r Root) -> Result<&'r str, Refused> {
        if root.has_changed_since_init() {
            return Err(Refused::BackendChanged);
        }
        let workspace = root.workspace.name().ok_or(Refused::OddWorkspace)?;
        // Terraform makes one that isn't there.
        if root.workspace.is_named() && !root.local_workspaces.iter().any(|it| it == workspace) {
            let there = self.workspaces().await.map_err(Refused::Unlisted)?;
            if !there.iter().any(|there| there == workspace) {
                return Err(Refused::NoWorkspace(workspace.to_owned()));
            }
        }
        Ok(workspace)
    }

    pub(crate) async fn run(&self, line: Line, workspace: Option<&str>) -> Result<Finished, Error> {
        self.run_in(&self.folder, line, None, workspace, None).await
    }

    async fn run_in(
        &self,
        folder: &Path,
        line: Line,
        last: Option<&str>,
        workspace: Option<&str>,
        input: Option<Vec<u8>>,
    ) -> Result<Finished, Error> {
        let runs = &self.runs;
        runs.scratch.make().map_err(Error::Scratch)?;
        let environment = self.environment(line.purpose(), workspace, folder);
        let command = Command::new(&self.program, environment)
            .args(line.arguments().iter().copied().chain(last))
            .directory(folder);
        let time = self.time(line.time());
        let mut run = Run::new(command)
            .timeout(Some(time))
            .stopped_by(Signal::Interrupt, GRACE)
            .keep_stdout(Keep::First(line.most()));
        if let Some(input) = input {
            run = run.input(input);
        }
        let runner = if line.asks_the_backend() { &runs.long } else { &runs.runner };
        let ended = runner.run(run).await.map_err(Error::Start)?;
        match ended.stopped {
            Some(Stopped::TimedOut) => Err(Error::TimedOut(line.name(), time)),
            Some(_) => Err(Error::Stopped),
            None if ended.stdout_cut => Err(Error::TooMuch(line.name())),
            None => Ok(ended),
        }
    }
}

/// Why there is no answer. What it quotes of the program is a summary, and never code.
#[derive(Debug)]
pub enum Error {
    /// The home of ours couldn't be made.
    Scratch(io::Error),
    Start(ProcessError),
    TimedOut(&'static str, Duration),
    /// The app ends.
    Stopped,
    /// It said more than is read.
    TooMuch(&'static str),
    /// It is no text.
    Unreadable(&'static str),
    Answer(&'static str, overterm_terraform::diagnostic::Error),
    /// It ended with another code than was looked for.
    Failed {
        command: &'static str,
        exit: Exit,
        /// Of the text that it was given.
        line: Option<usize>,
        said: Option<String>,
    },
}

impl fmt::Display for Error {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Scratch(error) => unmade(error, out),
            Self::Start(error) => write!(out, "{error}"),
            Self::TimedOut(command, time) => {
                write!(out, "{command} took longer than {} s", time.as_secs())
            }
            Self::Stopped => out.write_str("stopped"),
            Self::TooMuch(command) => write!(out, "{command} said more than is read"),
            Self::Unreadable(command) => write!(out, "what {command} said is no text"),
            Self::Answer(command, error) => write!(out, "{command}: {error}"),
            Self::Failed { said: Some(said), line: Some(line), .. } => {
                write!(out, "line {line}: {said}")
            }
            Self::Failed { said: Some(said), .. } => out.write_str(said),
            Self::Failed { command, exit, .. } => write!(out, "{command} failed ({exit})"),
        }
    }
}

impl std::error::Error for Error {}

/// So many things that tests do are named in one sentence.
const SAID: usize = 5;

/// Why something isn't even begun.
#[derive(Debug)]
pub enum Refused {
    /// HCP Terraform does it, on its own computers.
    RunsElsewhere,
    /// The same root's tests: whether terraform would run them here or there, and with
    /// what, isn't known.
    TestsElsewhere,
    /// An agent asks for a state that is no file of its checkout.
    NotForAgents,
    /// Terraform would read it as another configuration, and a plan of that destroys what
    /// it doesn't see.
    IsTofus(OpenTofu),
    BackendChanged,
    /// What is selected in the folder is no workspace's name.
    OddWorkspace,
    NoWorkspace(String),
    Unlisted(Error),
    NotSelected(Error),
    Address(String),
    /// So many: none, or more than anybody picks.
    Addresses(usize),
    File(String),
    /// A test isn't run beside this one.
    Busy(Who),
    /// The folder has none, or not the one that was asked for.
    NoTests,
    /// The tests do this, and nobody has agreed to it.
    Reaches(BTreeSet<Reach>),
    /// The home of ours couldn't be made.
    Scratch(io::Error),
}

impl fmt::Display for Refused {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::RunsElsewhere => out.write_str("HCP Terraform runs this root: plan it there"),
            Self::TestsElsewhere => out.write_str(
                "this root is HCP Terraform's, and what terraform does with its tests isn't known \
                 here: run them in a terminal",
            ),
            Self::NotForAgents => out.write_str(
                "an agent reads only a state that is a file in its checkout: this one is the \
                 person's to open",
            ),
            Self::IsTofus(sign) => write!(
                out,
                "this is an OpenTofu root ({sign}), and terraform doesn't read it as tofu does: \
                 run tofu in a terminal"
            ),
            Self::BackendChanged => out.write_str(
                "the backend has changed since init: run it in a terminal, with -migrate-state or \
                 -reconfigure as you mean it",
            ),
            Self::OddWorkspace => out.write_str("what is selected here is no workspace's name"),
            Self::NoWorkspace(name) => write!(
                out,
                "there is no workspace {name}: terraform would make it, and a plan everything in it"
            ),
            Self::Unlisted(error) => write!(out, "the workspaces can't be listed: {error}"),
            Self::NotSelected(error) => write!(out, "the workspace is as it was: {error}"),
            Self::Address(address) => write!(out, "no resource's address: {}", escaped(address)),
            Self::Addresses(count) => write!(out, "a plan of {count} addresses"),
            Self::File(file) => {
                write!(out, "no file with values in the root's folder: {}", escaped(file))
            }
            Self::Busy(who) => write!(out, "terraform {} is on its way here", who.does),
            Self::NoTests => out.write_str("there is no such test here"),
            Self::Reaches(reaches) => {
                out.write_str("the tests do more than look at the code: ")?;
                for (at, reach) in reaches.iter().take(SAID).enumerate() {
                    write!(out, "{}{reach}", if at == 0 { "" } else { "; " })?;
                }
                match reaches.len().saturating_sub(SAID) {
                    0 => Ok(()),
                    more => write!(out, "; and {more} more"),
                }
            }
            Self::Scratch(error) => unmade(error, out),
        }
    }
}

impl std::error::Error for Refused {}

fn unmade(error: &io::Error, out: &mut fmt::Formatter) -> fmt::Result {
    write!(out, "terraform's own folder can't be made: {error}")
}

pub(crate) fn failed(command: &'static str, ended: &Finished) -> Error {
    let (at, said) = first_error(&String::from_utf8_lossy(&ended.stderr));
    Error::Failed { command, exit: ended.exit, line: at, said }
}

/// Terraform's first `Error:` and the line of the text it is about. Under it stand the
/// lines of code, which are left out. What doesn't speak so isn't terraform, but
/// something before it: a version manager that has none for the folder.
pub(crate) fn first_error(said: &str) -> (Option<usize>, Option<String>) {
    /// Longer than any summary of Terraform's.
    const MOST: usize = 200;
    let mut lines = said.lines().map(|line| line.trim_start_matches(['╷', '│', ' ']).trim());
    let first = lines.clone().find(|line| !line.is_empty());
    let Some(summary) = lines.find_map(|line| line.strip_prefix("Error:")) else {
        return (None, first.map(|first| excerpt(first, MOST)));
    };
    let place = lines.find_map(|line| line.strip_prefix("on <stdin> line "));
    let digits = |place: &str| {
        let end = place.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(place.len());
        place[..end].parse().ok()
    };
    (place.and_then(digits), Some(excerpt(summary, MOST)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(windows)]
    #[test]
    fn a_folder_is_written_as_people_do() {
        let plainly = |path| plain(Path::new(path)).to_str().unwrap().to_owned();
        for odd in [r"\\?\C:\acme\envs\dev", r"\\?\C:\acme\envs/dev", r"C:\acme\envs/dev"] {
            assert_eq!(plainly(odd), r"C:\acme\envs\dev");
        }
        for same in [r"C:\acme", r"\\?\UNC\globex\acme", r"\\globex\acme\dev"] {
            assert_eq!(plainly(same), same);
        }
        // A share's root is written as a drive's is.
        assert_eq!(plainly(r"\\globex\acme"), r"\\globex\acme\");
    }

    #[test]
    fn an_error_is_its_summary_and_its_line() {
        let plain = "\nError: Invalid expression\n\n  on <stdin> line 3, in variable \"a\":\n   \
                     3:   password = \"acme-hunter2\n\nExpected the start of an expression.\n";
        let expected = (Some(3), Some("Invalid expression".to_owned()));
        assert_eq!(first_error(plain), expected);
        let boxed = "╷\n│ Error: Invalid expression\n│ \n│   on <stdin> line 3:\n│    3: x\n╵\n";
        assert_eq!(first_error(boxed), expected);
        assert_eq!(first_error("Error: No\nmore"), (None, Some("No".to_owned())));
        let shim = "\nNo version is set for terraform, token=acme-hunter2-acme-hunter2\nmore";
        let (line, said) = first_error(shim);
        assert_eq!(line, None);
        let said = said.unwrap();
        assert!(said.starts_with("No version is set") && !said.contains("hunter2"), "{said}");
        assert_eq!(first_error(" \n"), (None, None));
    }
}
