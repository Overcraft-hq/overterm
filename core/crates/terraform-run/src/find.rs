//! Which terraform a folder has.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_platform::process::{Command, Environment, Keep, Run, Runner, find_program};
use overterm_platform::{Folder, Platform};

use crate::environment::for_manager;

/// Version managers whose folder `shims` has a stand-in for every program. It looks for
/// its versions in the person's home, which a terraform that only reads isn't given, so
/// the manager is asked which program it stands for.
const MANAGERS: [&str; 2] = ["mise", "asdf"];

/// How long a manager has for its answer.
const PATIENCE: Duration = Duration::from_secs(10);

/// What the person and the folder say of the terraform they want.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Asked<'a> {
    /// The person's setting: that program and no other.
    pub setting: Option<&'a Path>,
    /// A file from the folder up names a version
    /// ([`overterm_terraform::version::Wanted::pin`]). A shell that mise set up has the
    /// one for the home folder on its `PATH`, so mise is asked first.
    pub is_pinned: bool,
}

/// Why nothing is run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NotFound {
    /// The person named one, and it isn't there or no program. Another isn't taken in
    /// its place: which terraform writes a state is theirs to say.
    Setting(PathBuf),
    Nowhere,
}

impl fmt::Display for NotFound {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Setting(path) => {
                write!(out, "the terraform in the settings is no program: {}", path.display())
            }
            Self::Nowhere => out.write_str("no terraform was found on this computer"),
        }
    }
}

impl std::error::Error for NotFound {}

/// Where programs are.
#[derive(Clone, Debug)]
pub(crate) struct Places {
    /// The person's `PATH`, then where terraform is put without being on it: an app
    /// that wasn't started from a shell may have none that says so.
    folders: Vec<PathBuf>,
    pub(crate) home: PathBuf,
    environment: Environment,
}

impl Places {
    /// `environment` is the login shell's.
    pub(crate) fn of(platform: &Platform, environment: &Environment) -> Self {
        let home = platform.folders().path(Folder::Home).to_owned();
        let path = environment.get("PATH").unwrap_or_default();
        let mut folders: Vec<PathBuf> = std::env::split_paths(path).collect();
        folders.extend(installs().iter().map(PathBuf::from));
        folders.retain(|folder| folder.is_absolute());
        if platform.is_isolated() {
            folders.retain(|folder| folder.starts_with(&home));
        }
        Self { folders, home, environment: for_manager(environment) }
    }

    pub(crate) async fn find(
        &self,
        runner: &Runner,
        folder: &Path,
        asked: Asked<'_>,
    ) -> Result<PathBuf, NotFound> {
        if let Some(setting) = asked.setting {
            let none = || NotFound::Setting(setting.to_owned());
            let program = match setting.strip_prefix("~") {
                Ok(below) => self.home.join(below),
                Err(_) => setting.to_owned(),
            };
            let program = runnable(&program).ok_or_else(none)?;
            return self.behind(runner, folder, program).await.ok_or_else(none);
        }
        if asked.is_pinned
            && let Some(program) = self.ask("mise", runner, folder).await
        {
            return Ok(program);
        }
        for place in &self.folders {
            if let Some(program) = runnable(&place.join("terraform"))
                && let Some(program) = self.behind(runner, folder, program).await
            {
                return Ok(program);
            }
        }
        Err(NotFound::Nowhere)
    }

    /// `program`, or what a manager's stand-in stands for.
    async fn behind(&self, runner: &Runner, folder: &Path, program: PathBuf) -> Option<PathBuf> {
        match manager(&program) {
            Some(manager) => self.ask(manager, runner, folder).await,
            None => Some(program),
        }
    }

    async fn ask(&self, manager: &str, runner: &Runner, folder: &Path) -> Option<PathBuf> {
        let manager = self.folders.iter().find_map(|place| runnable(&place.join(manager)))?;
        let command = Command::new(manager, self.environment.clone())
            .args(["which", "terraform"])
            .directory(folder);
        let run = Run::new(command).timeout(Some(PATIENCE)).keep_stdout(Keep::First(16 << 10));
        let ended = runner.run(run).await.ok().filter(|ended| ended.succeeded())?;
        let answer = String::from_utf8(ended.stdout).ok()?;
        runnable(Path::new(answer.lines().next()?.trim()))
    }
}

fn installs() -> &'static [&'static str] {
    if cfg!(target_os = "macos") {
        &["/opt/homebrew/bin", "/usr/local/bin"]
    } else if cfg!(target_os = "linux") {
        &["/usr/local/bin", "/usr/bin", "/home/linuxbrew/.linuxbrew/bin", "/snap/bin"]
    } else {
        &[]
    }
}

/// `program`, if it is a full path to one; on Windows with the ending it has there.
fn runnable(program: &Path) -> Option<PathBuf> {
    let folder = std::env::join_paths([program.parent()?]).ok()?;
    find_program(program.file_name()?.to_str()?, &Environment::empty().with("PATH", folder))
}

/// The manager whose stand-in this is.
fn manager(program: &Path) -> Option<&'static str> {
    let known = |path: &Path| {
        let name = path.file_stem()?.to_str()?.trim_start_matches('.');
        MANAGERS.into_iter().find(|&known| known == name)
    };
    // mise's are links to mise itself.
    let folder =
        program.parent().filter(|folder| folder.file_name().is_some_and(|it| it == "shims"));
    program
        .canonicalize()
        .ok()
        .and_then(|real| known(&real))
        // `~/.asdf/shims`
        .or_else(|| known(folder?.parent()?))
}
