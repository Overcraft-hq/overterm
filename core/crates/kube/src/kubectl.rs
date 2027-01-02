//! Which `kubectl` is used, and what is looked at before it runs for a context.

use std::path::{Path, PathBuf};

use overterm_kube_rows::problem::Problem;
use overterm_platform::process::{Command, Environment, find_program};
use overterm_platform::{Folder, Platform};

use crate::files::full;
use crate::{Auth, Context, told};

/// The `kubectl` that is on this computer: one is never brought along.
#[derive(Clone, Debug)]
pub struct Kubectl {
    program: PathBuf,
    environment: Environment,
    home: PathBuf,
}

/// Where installers put it. An app that wasn't started from a shell has a short
/// `PATH`, and the shell may not have said its own yet.
const USUAL: &[&str] = if cfg!(windows) {
    &[r"C:\Program Files\Docker\Docker\resources\bin", "~/.rd/bin"]
} else {
    &[
        "/opt/homebrew/bin",
        "/usr/local/bin",
        "/Applications/Docker.app/Contents/Resources/bin",
        "~/.rd/bin",
    ]
};

impl Kubectl {
    /// The one a person `set`, and no other then; else the first in `PATH`, which
    /// is the one they have in a terminal. `environment` is what it is started
    /// with: the login shell's, which names the programs that sign in too.
    ///
    /// Its version is of no matter to a GET, which a proxy hands on as it is. What
    /// writes by a command of `kubectl`'s own (`apply`, `rollout`) will need the one
    /// nearest to the server's: one minor apart at the most.
    pub fn find(
        platform: &Platform,
        environment: &Environment,
        set: Option<&str>,
    ) -> Result<Self, Problem> {
        let home = platform.folders().path(Folder::Home);
        Ok(Self {
            program: Self::locate(home, environment, set).ok_or(Problem::NoKubectl)?,
            environment: environment.clone(),
            home: home.to_owned(),
        })
    }

    /// Where [`find`](Self::find) would take it from, looked for and never run: the Setup
    /// page's row says it.
    pub fn locate(home: &Path, environment: &Environment, set: Option<&str>) -> Option<PathBuf> {
        locate("kubectl", home, environment, set)
    }

    /// `kubectl` for `context`, `arguments` after its name. An error when it is
    /// known beforehand that it can't sign in: with a program that isn't there, or
    /// one that wants a terminal.
    pub(crate) fn command(
        &self,
        context: &Context,
        arguments: Vec<std::ffi::OsString>,
    ) -> Result<Command, Problem> {
        if let Some(Auth::Program(signs_in)) = &context.auth {
            if signs_in.needs_terminal {
                return Err(Problem::NeedsTerminal);
            }
            if program(&signs_in.needs, &self.environment).is_none() {
                return Err(Problem::not_installed(&signs_in.sign_in, signs_in.hint.as_deref()));
            }
        }
        let environment = told::environment(self.environment.clone(), context);
        Ok(Command::new(&self.program, environment.ok_or(Problem::NoKubeconfig)?)
            .arg(told::context(context))
            .args(arguments)
            .directory(&self.home))
    }
}

/// The same of any program that is beside it.
pub(crate) fn locate(
    name: &str,
    home: &Path,
    environment: &Environment,
    set: Option<&str>,
) -> Option<PathBuf> {
    let set = set.map(str::trim).filter(|set| !set.is_empty());
    match set {
        Some(set) => full(Path::new(set), home).and_then(|set| program(&set, environment)),
        None => find_program(name, environment).or_else(|| {
            let usual = USUAL.iter().filter_map(|folder| full(Path::new(folder), home));
            usual.into_iter().find_map(|folder| program(&folder.join(name), environment))
        }),
    }
}

/// A program by its path, or by its name in `PATH`. On Windows either may leave
/// out its `.exe`.
fn program(program: &Path, environment: &Environment) -> Option<PathBuf> {
    let name = program.file_name()?.to_str()?;
    match program.parent().filter(|folder| folder.is_absolute()) {
        Some(folder) => find_program(name, &Environment::empty().with("PATH", folder)),
        None => find_program(name, environment),
    }
}
