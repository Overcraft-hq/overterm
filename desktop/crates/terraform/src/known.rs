//! What the app has one of: the plans and applies that were begun, what the person has
//! marked, and the states that a mark has made production.

use std::collections::HashMap;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use gpui::{App, AppContext as _, Context, Entity, WeakEntity};
use overterm_git::program::Git;
use overterm_platform::process::{Cancel, Environment, Processes};
use overterm_platform::{Folder, Folders, Platform};
use overterm_terraform::backend::Identity;
use overterm_terraform::carried::{self, Carried};
use overterm_terraform::marked::{About, By, Judged, Marked, Reached, States};
use overterm_terraform::running::Running;
use overterm_terraform::version::Version;
use overterm_terraform_run::environment;
use overterm_terraform_run::session::{LastLook, Session, brings_another};
use overterm_terraform_run::{Asked, Finding, Runs, Terraform as Program};
use serde::{Deserialize, Serialize};

use crate::reviewing::Stamp;

const STATES: &str = "terraform-states.json";

/// Looks which terraforms run on this computer. `None` where nobody can tell. It may take a
/// second.
pub type Looks = Arc<dyn Fn() -> Option<Running> + Send + Sync>;

/// What the app's settings say.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub is_on: bool,
    /// `None` until they are read, and while the person hasn't said yet whether they are
    /// theirs.
    pub marked: Option<Marked>,
    /// Where they aren't: what can be read of them all the same. It holds back, and gives no
    /// leave.
    pub readable: Marked,
    /// The terraform that is set.
    pub program: Option<PathBuf>,
}

pub struct Terraform {
    pub(crate) shared: Shared,
    pub(crate) is_on: bool,
    /// Applies of an app that is gone are looked for as long as this is held.
    finding: Option<Finding>,
}

/// What is used off the thread that draws. Clones are the same one.
#[derive(Clone)]
pub(crate) struct Shared {
    pub runs: Runs,
    pub session: Session,
    git: Option<Git>,
    pub home: PathBuf,
    environment: Environment,
    program: Arc<Mutex<Option<PathBuf>>>,
    pub judge: Judge,
    versions: Arc<Mutex<HashMap<PathBuf, Version>>>,
    pub looks: Looks,
    /// What the checkout had in it as each plan was begun, by the plans' names. Not of those
    /// that agents began.
    stamps: Arc<Mutex<HashMap<String, Stamp>>>,
}

/// Which roots are production, for the panel, the questions and the tools of agents alike:
/// what the person has marked, and the states that a mark has made production. Clones are
/// the same one, and any thread may ask.
#[derive(Clone)]
pub struct Judge {
    /// `Err` while they aren't read, and while one of them is nothing that can be read: with
    /// those that can be.
    marked: Arc<Mutex<Result<Arc<Marked>, Arc<Marked>>>>,
    states: Arc<Mutex<Option<States>>>,
    /// Held while they are written: the last to get it writes the latest.
    writing: Arc<Mutex<()>>,
    folders: Folders,
}

/// A state and the mark that made it production, as they are written down.
#[derive(Deserialize, Serialize)]
struct Kept {
    backend: String,
    location: String,
    /// The two aren't in what an earlier version wrote.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    in_any_store: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    awaits_init: Option<String>,
    by: Mark,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
enum Mark {
    Root(String),
    Pattern(String),
    Account(String),
    Context(String),
}

fn lock<T>(it: &Mutex<T>) -> MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Terraform {
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        runs: Runs,
        session: Session,
        known: Known,
        looks: Looks,
        cx: &mut App,
    ) -> Entity<Self> {
        let environment = platform.environment();
        let shared = Shared {
            runs,
            session,
            git: Git::new(processes, &environment),
            home: platform.folders().path(Folder::Home).to_owned(),
            environment,
            program: Arc::default(),
            judge: Judge {
                marked: Arc::new(Mutex::new(Err(Arc::default()))),
                states: Arc::default(),
                writing: Arc::default(),
                folders: platform.folders().clone(),
            },
            versions: Arc::default(),
            looks,
            stamps: Arc::default(),
        };
        let is_on = known.is_on;
        shared.say(known);
        let runs = shared.runs.clone();
        // Those of an app that was killed.
        cx.background_executor().spawn(async move { drop(runs.clear_plans()) }).detach();
        let (session, runs) = (shared.session.clone(), shared.runs.clone());
        // Who shows them looks by itself.
        let finds =
            cx.background_executor().spawn(async move { session.find_applies(&runs, |_| {}) });
        cx.new(|cx| {
            cx.spawn(async move |this: WeakEntity<Self>, cx| {
                let found = finds.await;
                let _ = this.update(cx, |this: &mut Self, cx| {
                    match found {
                        Ok(finding) => this.finding = Some(finding),
                        Err(error) => {
                            eprintln!("overterm: no terraform apply is looked for: {error}")
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
            Self { shared, is_on, finding: None }
        })
    }

    /// The settings are others.
    pub fn set(&mut self, known: Known, cx: &mut Context<Self>) {
        self.is_on = known.is_on;
        self.shared.say(known);
        cx.notify();
    }

    /// What it goes by.
    pub fn knows(&self) -> Known {
        let (marked, readable) = match &*lock(&self.shared.judge.marked) {
            Ok(marked) => (Some(Marked::clone(marked)), Marked::default()),
            Err(readable) => (None, Marked::clone(readable)),
        };
        let program = lock(&self.shared.program).clone();
        Known { is_on: self.is_on, marked, readable, program }
    }

    /// For whoever else asks what is production.
    pub fn judge(&self) -> &Judge {
        &self.shared.judge
    }

    /// Where the app's plans and applies are.
    pub fn session(&self) -> &Session {
        &self.shared.session
    }

    pub fn runs(&self) -> &Runs {
        &self.shared.runs
    }
}

impl Shared {
    fn say(&self, Known { marked, readable, program, .. }: Known) {
        self.judge.set(marked, readable);
        *lock(&self.program) = program;
    }

    pub fn variable(&self, name: &str) -> Option<String> {
        let value = self.environment.get(name)?.to_string_lossy().into_owned();
        (!value.is_empty()).then_some(value)
    }

    pub fn stamps(&self) -> MutexGuard<'_, HashMap<String, Stamp>> {
        lock(&self.stamps)
    }

    /// `None` without git, and where that has no answer.
    pub fn git(&self, folder: &Path, asked: &[&str]) -> Option<String> {
        let said = self.git.as_ref()?.run(folder, asked, &Cancel::new()).ok()?;
        (!said.cut).then_some(said.text)
    }

    /// The providers that a run in `folder` would start and the repository has brought,
    /// where the person hasn't agreed to them. What `reaches` something has the person's
    /// variables, and so their settings.
    pub fn carried(&self, folder: &Path, reaches: bool) -> Option<Carried> {
        self.brought(folder, reaches).filter(|it| !self.session.agreed().has(it))
    }

    /// The same, whether they have agreed to them or not.
    pub fn brought(&self, folder: &Path, reaches: bool) -> Option<Carried> {
        let settings = if reaches { self.settings() } else { Vec::new() };
        let settings = settings.iter().map(PathBuf::as_path);
        let git = |folder: &Path, asked: &[&str]| self.git(folder, asked);
        carried::carried(folder, false, settings, git)
    }

    /// Of a plan in `folder`.
    pub fn last_look(&self, folder: &Path) -> LastLook {
        let (shared, folder) = (self.clone(), folder.to_owned());
        Box::new(move || match shared.brought(&folder, true) {
            Some(it) if !shared.session.agreed().has(&it) => Err(brings_another("plan again")),
            brought => Ok(brought),
        })
    }

    /// The same of what an init in `folder` would take from the repository.
    pub fn before_init(&self, folder: &Path) -> Option<Carried> {
        let settings = self.settings();
        let settings = settings.iter().map(PathBuf::as_path);
        let git = |folder: &Path, asked: &[&str]| self.git(folder, asked);
        let found = carried::before_init(folder, settings, git);
        found.filter(|it| !self.session.agreed().has(it))
    }

    fn settings(&self) -> Vec<PathBuf> {
        environment::settings(&self.environment)
    }

    pub async fn program(&self, folder: &Path, is_pinned: bool) -> Result<Program, String> {
        let setting = lock(&self.program).clone();
        let asked = Asked { setting: setting.as_deref(), is_pinned };
        self.runs.find(folder, asked).await.map_err(|why| format!("Terraform can't be run: {why}."))
    }

    /// Asked once of each program that nothing chooses for: one that does may choose another
    /// in every folder.
    pub async fn version(&self, program: &Program, is_pinned: bool) -> Option<Version> {
        let file = program.program().to_owned();
        if let Some(known) = lock(&self.versions).get(&file).filter(|_| !is_pinned) {
            return Some(known.clone());
        }
        let version = program.version().await.ok()?;
        if !is_pinned {
            lock(&self.versions).insert(file, version.clone());
        }
        Some(version)
    }
}

impl Judge {
    fn set(&self, marked: Option<Marked>, readable: Marked) {
        *lock(&self.marked) = match marked {
            Some(marked) if marked.misread().is_none() => Ok(Arc::new(marked)),
            misread => Err(Arc::new(misread.unwrap_or(readable))),
        };
    }

    /// `None`: any root may be marked.
    pub fn marked(&self) -> Option<Arc<Marked>> {
        lock(&self.marked).as_ref().ok().cloned()
    }

    /// What is said of a root now, with the states that are known for production: those of
    /// `root` count for nothing. It asks the disk, so not where a window is drawn.
    pub fn judge(&self, root: &About<'_>) -> Judged {
        let marked = lock(&self.marked).clone();
        let marked = match marked {
            Ok(marked) => marked,
            Err(readable) => return readable.while_not_read(root),
        };
        self.learns(&marked, root);
        let states = self.with_states(|states| states.under(&marked));
        marked.judge(&About { states: &states, ..*root })
    }

    /// Its state is production where a mark says so of it: another root may reach the same.
    pub fn learn(&self, root: &About<'_>) {
        if let Some(marked) = self.marked() {
            self.learns(&marked, root);
        }
    }

    /// What is new is written down.
    fn learns(&self, marked: &Marked, root: &About<'_>) {
        // The disk is asked with nothing held: one that sleeps would keep the others.
        let own = States::of(marked, root);
        let is_new = self.with_states(|states| {
            let before = states.clone();
            states.also(own, root);
            *states != before
        });
        if is_new {
            let _writing = lock(&self.writing);
            let kept = self.with_states(|states| states.iter().map(Kept::of).collect::<Vec<_>>());
            if let Err(error) = write(&self.folders, kept) {
                eprintln!("overterm: {STATES} couldn't be written: {error}");
            }
        }
    }

    fn with_states<T>(&self, does: impl FnOnce(&mut States) -> T) -> T {
        let mut states = lock(&self.states);
        does(states.get_or_insert_with(|| read(&self.folders)))
    }
}

impl Kept {
    fn of((reached, by): (&Reached, &By)) -> Self {
        let by = match by.clone() {
            By::Root(it) => Mark::Root(it),
            By::Pattern(it) => Mark::Pattern(it),
            By::Account(it) => Mark::Account(it),
            By::Context(it) => Mark::Context(it),
        };
        let Reached { state, in_any_store, awaits_init } = reached.clone();
        let awaits_init = awaits_init.map(|folder| folder.to_string_lossy().into_owned());
        Self { backend: state.backend, location: state.location, in_any_store, awaits_init, by }
    }
}

/// A file that can't be read is as none: each root says it again as it is read.
fn read(folders: &Folders) -> States {
    let kept = std::fs::read(folders.path(Folder::Support).join(STATES)).ok();
    let kept: Option<Vec<Kept>> = kept.and_then(|it| serde_json::from_slice(&it).ok());
    let mut states = States::default();
    for Kept { backend, location, in_any_store, awaits_init, by } in kept.unwrap_or_default() {
        let by = match by {
            Mark::Root(it) => By::Root(it),
            Mark::Pattern(it) => By::Pattern(it),
            Mark::Account(it) => By::Account(it),
            Mark::Context(it) => By::Context(it),
        };
        let state = Identity { backend, location };
        let awaits_init = awaits_init.map(PathBuf::from);
        states.keep(Reached { state, in_any_store, awaits_init }, by);
    }
    states
}

/// The whole of it or nothing, whatever stops the app meanwhile. Nobody else can read it.
fn write(folders: &Folders, mut kept: Vec<Kept>) -> std::io::Result<()> {
    kept.sort_by(|one, other| {
        let key = |it: &Kept| (it.backend.clone(), it.location.clone(), it.awaits_init.clone());
        key(one).cmp(&key(other))
    });
    let folder = folders.make(Folder::Support)?;
    let mut new = tempfile::NamedTempFile::new_in(&folder)?;
    serde_json::to_writer_pretty(new.as_file_mut(), &kept)?;
    new.write_all(b"\n")?;
    new.as_file().sync_data()?;
    new.persist(folder.join(STATES))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_written_down_is_read_again_an_earlier_versions_too() {
        let platform = Platform::isolated(overterm_platform::App::OVERTERM).unwrap();
        let state = Identity { backend: "s3".into(), location: "acme/net".into() };
        let (in_any_store, awaits_init) = (Some("acme/net".into()), Some("/work/net".into()));
        let mut states = States::default();
        states.keep(
            Reached { state: state.clone(), in_any_store, awaits_init },
            By::Root("net".into()),
        );
        let kept = states.iter().map(Kept::of).collect();
        write(platform.folders(), kept).unwrap();
        assert_eq!(read(platform.folders()), states);

        let old = r#"[{"backend":"s3","location":"acme/net","by":{"root":"net"}}]"#;
        std::fs::write(platform.folders().path(Folder::Support).join(STATES), old).unwrap();
        let mut states = States::default();
        states.keep(state.into(), By::Root("net".into()));
        assert_eq!(read(platform.folders()), states);
    }
}
