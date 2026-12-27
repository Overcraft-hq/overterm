//! Which checkouts an agent is started in with Terraform's writes refused
//! (`overterm_agents::guards::terraform`): those with a root that the person has marked as
//! production.
//!
//! **It fails closed.** As soon as anything is marked, a checkout is guarded until all of
//! it was read and nothing there is production. So is every one while the app doesn't know
//! what is marked. What was found is good for as long as the marks are those that it was
//! found under. Where nothing is marked nothing is guarded, whatever a root is called, and
//! nothing is read.
//!
//! [`Guards::look`] reads a checkout, on another thread, and [`Guards::applies`] answers at
//! once by what was read. **Look before each start**: a checkout that had nothing of the kind
//! may have it since, after another branch was checked out. Who can't wait goes by
//! `applies` alone and looks for the next one.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use overterm_git::program::Git;
use overterm_platform::process::{Cancel, Environment, Processes};
use overterm_platform::{Folder, Platform};
use overterm_terraform::backend::DEFAULT;
use overterm_terraform::roots::Kind;

use crate::places::Here;
use crate::{Files, Host, Mark, Marks};

/// One for the app.
pub struct Guards {
    host: Arc<dyn Host>,
    git: Option<Git>,
    home: PathBuf,
    /// `AWS_PROFILE`, as the agent has it from the person's shell.
    profile: Option<String>,
    found: Mutex<HashMap<PathBuf, (Marks, Found)>>,
}

/// What a checkout has, by all that could be read of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// Its roots that are, by their paths from its top.
    Production(Vec<String>),
    None,
    /// Not all of it could be read, so one may be.
    NotKnown,
}

impl Guards {
    pub fn new(
        host: Arc<dyn Host>,
        platform: &Platform,
        processes: &Processes,
        environment: &Environment,
    ) -> Self {
        let home = platform.folders().path(Folder::Home).to_owned();
        let profile = crate::profile(environment);
        let git = Git::new(processes, environment);
        Self { host, git, home, profile, found: Mutex::default() }
    }

    fn found(&self) -> MutexGuard<'_, HashMap<PathBuf, (Marks, Found)>> {
        self.found.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether an agent that is started now in the checkout at `top` is refused them.
    /// Nothing is read.
    pub fn applies(&self, top: &Path) -> bool {
        match self.host.marks() {
            Marks::Nothing => false,
            Marks::NotRead => true,
            marks @ Marks::These(_) => self.found().get(top) != Some(&(marks, Found::None)),
        }
    }

    /// Reads the checkout at `top`, and keeps what it finds. Not on the interface's thread.
    pub fn look(&self, top: &Path) -> Found {
        // Those that it is read under: one that is set meanwhile isn't among them.
        let marks = self.host.marks();
        match marks {
            Marks::Nothing => return Found::None,
            Marks::NotRead => return Found::NotKnown,
            Marks::These(_) => {}
        }
        let found = self.read(top);
        self.found().insert(top.to_owned(), (marks, found.clone()));
        found
    }

    fn read(&self, top: &Path) -> Found {
        let git = |asked: &[&str]| {
            let said = self.git.as_ref()?.run(top, asked, &Cancel::new()).ok()?;
            (!said.cut).then_some(said.text)
        };
        let Some(here) = Here::read(top, &self.home, git) else { return Found::NotKnown };
        let mut is_whole = !here.is_cut;
        let mut production = Vec::new();
        for folder in &here.folders {
            // What is taken for a module is asked about too: an agent can make one of a root
            // by calling it. Of Terragrunt's own only the path is.
            let is_code = matches!(folder.kind, Kind::Root | Kind::Module | Kind::Example);
            let root = is_code.then(|| here.checkout.root(&folder.path)).flatten();
            if folder.kind == Kind::Root {
                // Which state it has may be what is marked.
                is_whole &= root.as_ref().is_some_and(|root| {
                    root.backend().is_some() && root.config.half_read.is_empty()
                });
            }
            let files = match (is_code, &root) {
                (false, _) => Files::NoRoot,
                (true, Some(root)) => Files::Of(root),
                (true, None) => Files::NotRead,
            };
            for mark in self.marks_of(&here, &folder.path, files) {
                match mark {
                    Mark { is_not_known: true, .. } => is_whole = false,
                    Mark { is_production: true, .. } => production.push(folder.path.clone()),
                    _ => {}
                }
            }
        }
        match (production.is_empty(), is_whole) {
            (false, _) => {
                production.dedup();
                Found::Production(production)
            }
            (true, true) => Found::None,
            (true, false) => Found::NotKnown,
        }
    }

    /// In each workspace that is known: an agent may select another one. Those of a backend
    /// elsewhere aren't.
    fn marks_of(&self, here: &Here, path: &str, files: Files<'_>) -> Vec<Mark> {
        let Files::Of(root) = files else {
            return vec![self.host.mark(&here.about(path, files, None, self.profile.as_deref()))];
        };
        let others = root.local_workspaces.iter().map(String::as_str);
        let mut all: BTreeSet<_> = others.chain([DEFAULT]).map(Some).collect();
        // `None` where something is selected that is no workspace's name.
        all.insert(root.workspace.name());
        let marks = all.into_iter().map(|workspace| {
            self.host.mark(&here.about(path, files, workspace, self.profile.as_deref()))
        });
        marks.collect()
    }
}
