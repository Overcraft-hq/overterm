//! Terraform's files in the editor: `terraform fmt` for their text, asked for or with a
//! save, and what `terraform validate` has against their folder. Both only read;
//! nothing here runs an init, which fetches programs.
//!
//! - **A save formats only where that changes nothing else**: where the whole checkout
//!   passes `fmt -check` already. Else the first save of a line would be a diff of the
//!   file.
//! - **Validate runs with a save**, where no language server looks at the file, and
//!   when a person asks. What it found belongs to the texts it read: a pane that was
//!   edited since shows none of it.
//! - **A test's failures stand at their lines too**, whoever ran it: as long as the file is
//!   the one that it read, and until the next test of the same root.
//! - A folder that isn't initialised is said to be so, once, and isn't asked again
//!   with each save.
//! - **Providers that came with the repository aren't started unasked** (`terraform::carried`).
//!   A save is the person's word for those that their own init fetched; for these they
//!   say it, once for what is there. terraform-ls starts them too, as soon as a file is
//!   open, and those of the whole checkout: it isn't started either until then.

mod around;
mod bar;
mod follows;
pub mod known;
mod losses;
mod reviewed;
mod tested;
mod writes;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use futures::StreamExt as _;
use gpui::{App, AppContext as _, AsyncApp, Context, Entity, EntityId, Task, WeakEntity};
use overterm_editor::{
    EditorEvent, EditorPane, Found, Helper, Helps, Permission, Servers, Target, Wants,
};
use overterm_git::program::Git;
use overterm_platform::Folder;
use overterm_platform::process::{Cancel, Environment, Processes};
use overterm_terminal::Launch;
use overterm_terraform::carried::{self, Agreed, Carried};
use overterm_terraform::diagnostic::{Diagnostic, Severity, Validation};
use overterm_terraform::disk::{Checkout, root_at};
use overterm_terraform_run::session::Session;
use overterm_terraform_run::{Asked, Files, NotFound, Runs, Terraform};
use overterm_text::Rope;

use crate::settings::{Changed, Settings};
pub use around::Beside;
pub use bar::Bar;
use follows::Follows;
pub use losses::register as asks_before_a_close;
pub use reviewed::InReview;
use tested::{Laid, Tested};
use writes::Writes;

/// What the repository brings of the programs there. It waits for git.
fn carried(
    folder: &Path,
    is_whole: bool,
    processes: &Processes,
    environment: &Environment,
) -> Option<Carried> {
    let git = Git::new(processes, environment);
    // Neither of the two gets the person's settings.
    carried::carried(folder, is_whole, None, |folder, words| {
        let said = git.as_ref()?.run(folder, words, &Cancel::new()).ok()?;
        (!said.cut).then_some(said.text)
    })
}

const VALIDATE: &str = "terraform validate";

/// Whose text `terraform fmt` has a form for. Not the lock file, which init writes, nor
/// Terragrunt's.
fn is_formatted(file: &Path) -> bool {
    is_validated(file) || name(file).ends_with(".tfmock.hcl")
}

/// What `terraform validate` speaks of.
fn is_validated(file: &Path) -> bool {
    let name = name(file);
    [".tf", ".tfvars", ".tofu", ".tftest.hcl"].iter().any(|end| name.ends_with(end))
}

fn name(file: &Path) -> String {
    file.file_name().unwrap_or_default().to_string_lossy().to_lowercase()
}

/// A folder's last validate.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
enum Says {
    #[default]
    Nothing,
    Running,
    Valid,
    /// So many errors and warnings.
    Wrong(usize, usize),
    /// And why.
    NeedsInit(String),
    /// The repository brings the providers, and nobody has said yes to these.
    Carries,
    Failed(String),
}

impl Says {
    /// In the bar, in a few words and in a sentence.
    fn words(&self) -> (String, String) {
        let several = |count: usize, one: &str| match count {
            0 => None,
            1 => Some(format!("1 {one}")),
            _ => Some(format!("{count} {one}s")),
        };
        match self {
            Self::Nothing => (String::new(), String::new()),
            Self::Running => ("Validating…".into(), "terraform validate is running".into()),
            Self::Valid => ("Valid".into(), "terraform validate finds nothing wrong here".into()),
            Self::Wrong(errors, warnings) => {
                let both = [several(*errors, "error"), several(*warnings, "warning")];
                let both = both.into_iter().flatten().collect::<Vec<_>>().join(", ");
                let whole = format!("{VALIDATE} of this folder: {both}. Goes to the first");
                (both, whole)
            }
            Self::NeedsInit(why) => {
                ("Needs init".into(), format!("This folder needs terraform init ({why})"))
            }
            Self::Carries => {
                let words = "Providers come with the repository: Validate asks first";
                (words.to_owned(), words.to_owned())
            }
            Self::Failed(why) => ("Not validated".into(), format!("{VALIDATE}: {why}")),
        }
    }
}

/// What validate found: how it stands, and what it has against each file, by the name
/// it calls it.
fn read(validation: Validation) -> (Says, BTreeMap<String, Vec<Diagnostic>>) {
    if let Some(why) = validation.diagnostics.iter().find(|it| it.asks_for_init()) {
        return (Says::NeedsInit(why.summary.clone()), BTreeMap::new());
    }
    let (errors, warnings) =
        (validation.count(Severity::Error), validation.count(Severity::Warning));
    let mut files: BTreeMap<String, Vec<Diagnostic>> = BTreeMap::new();
    for one in validation.diagnostics {
        files.entry(one.file.clone().unwrap_or_default()).or_default().push(one);
    }
    let says = if errors + warnings == 0 { Says::Valid } else { Says::Wrong(errors, warnings) };
    (says, files)
}

#[derive(Default)]
struct Module {
    says: Says,
    /// Against its files, by where they are. Those without a file have an empty path.
    found: BTreeMap<PathBuf, Vec<Diagnostic>>,
    /// The texts it reads, by their panes: another was saved while it ran.
    reads: Vec<(EntityId, u64)>,
    again: bool,
    running: Option<Task<()>>,
    /// The person pressed Validate while a save's ran: what that comes to is theirs too.
    pressed: Option<WeakEntity<EditorPane>>,
    /// They are being asked.
    asking: bool,
    /// Where `fmt -check` looks for this folder, once that is known.
    scope: Option<PathBuf>,
}

/// Whether all that is in a scope is formatted. None while nobody knows.
#[derive(Default)]
struct Scope {
    passes: Option<bool>,
    asking: Option<Task<()>>,
}

/// Whether terraform-ls may start for the files of a folder.
#[derive(Default)]
struct Served {
    /// The folder that the server is started for, once that is known.
    root: Option<PathBuf>,
    /// None while it is looked at for the first time.
    looked: Option<Option<Carried>>,
    looking: Option<Task<()>>,
    /// It was just looked at, and the panes are being told.
    is_now: bool,
}

/// The panes that ask now whether their servers may start.
#[derive(Default)]
struct Told {
    panes: Vec<Entity<EditorPane>>,
    /// The one that they had has been ended.
    is_over: bool,
}

/// Whom to ask about what a repository brings, and the folder that it is for.
type Asks = (PathBuf, WeakEntity<EditorPane>);

/// A look that is on its way.
#[derive(Default)]
struct Again {
    /// Something came meanwhile: what it finds may be old.
    is_old: bool,
    asks: Option<Asks>,
}

/// What a pane showed when something ran.
struct Shown {
    pane: WeakEntity<EditorPane>,
    file: PathBuf,
    version: u64,
}

pub struct Terraforms {
    _hears_tests: Task<()>,
    runs: Runs,
    /// The app's one, for all that plans or applies.
    session: Session,
    processes: Processes,
    environment: Environment,
    home: PathBuf,
    settings: Entity<Settings>,
    servers: Arc<Servers>,
    /// By the folders of the files that are open.
    served: HashMap<PathBuf, Served>,
    /// What comes to the folders that the servers are started for.
    follows: Follows,
    /// Those that are looked at again.
    looking: HashMap<PathBuf, Again>,
    /// What was agreed to here, where it was said that they get no credentials. A yes to a
    /// plan's or an agent's is one for these too, and never the other way.
    agreed: Agreed,
    modules: HashMap<PathBuf, Module>,
    scopes: HashMap<PathBuf, Scope>,
    panes: Vec<WeakEntity<EditorPane>>,
    /// What each of them shows.
    laid: HashMap<EntityId, Laid>,
    /// The last test of each root, by its folder.
    tested: HashMap<PathBuf, Arc<Tested>>,
    writes: Entity<Writes>,
}

/// What a press on how the folder stands is for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pressed {
    Validates,
    /// A terminal in this folder, with this typed and not run.
    Type(PathBuf, &'static str),
    Goes(Target),
}

impl Terraforms {
    pub fn new(
        launch: &Launch,
        settings: &Entity<Settings>,
        servers: &Arc<Servers>,
        cx: &mut App,
    ) -> Entity<Self> {
        let platform = &launch.platform;
        let (processes, environment) = (launch.processes.clone(), platform.environment());
        let session = Session::default();
        let runs = Runs::new(platform, &processes, &environment, &session);
        let left = runs.clone();
        let clears = async move {
            if let Err(error) = left.clear_plans() {
                eprintln!("overterm: plans of an earlier run are still there: {error}");
            }
        };
        cx.background_executor().spawn(clears).detach();
        let home = platform.folders().path(Folder::Home).to_owned();
        let git = Git::new(&processes, &environment);
        let writes = Writes::new(&session, git, settings, &home, cx);
        // terraform-ls runs the one that is run here.
        servers.set_terraform(program(settings.read(cx)));
        let own = servers.clone();
        let servers = servers.clone();
        cx.subscribe(settings, move |settings, Changed(keys), cx| {
            if keys.contains("terraform.path") {
                servers.set_terraform(program(settings.read(cx)));
            }
        })
        .detach();
        let mut ended = session.ended_tests();
        cx.new(|cx| Self {
            _hears_tests: cx.spawn(async move |this, cx| {
                while let Some(run) = ended.next().await {
                    let Ok(reads) = this.update(cx, |it: &mut Self, cx| it.test_ended(&run, cx))
                    else {
                        return;
                    };
                    reads.await;
                }
            }),
            runs,
            session,
            processes,
            environment,
            follows: Follows::new(&home, cx),
            home,
            settings: settings.clone(),
            servers: own,
            served: HashMap::new(),
            looking: HashMap::new(),
            agreed: Agreed::default(),
            modules: HashMap::new(),
            scopes: HashMap::new(),
            panes: Vec::new(),
            laid: HashMap::new(),
            tested: HashMap::new(),
            writes,
        })
    }

    /// What runs terraform, for everything in the app that does.
    pub fn runs(&self) -> &Runs {
        &self.runs
    }

    /// The app's plans, and who is at which state.
    pub fn session(&self) -> &Session {
        &self.session
    }

    /// Hears of the terraforms in every terminal that write.
    pub fn writes(&self) -> &Entity<Writes> {
        &self.writes
    }

    /// For the options of every pane.
    pub fn helper(this: &Entity<Self>) -> Helper {
        Helper(Rc::new(ForEditor(this.downgrade())))
    }

    /// Hears of a file that was opened.
    pub fn follow(this: &Entity<Self>, pane: &Entity<EditorPane>, cx: &mut App) {
        this.update(cx, |it, cx| {
            it.panes.retain(|it| it.upgrade().is_some());
            it.panes.push(pane.downgrade());
            let id = pane.entity_id();
            cx.observe_release(pane, move |it, _, cx| {
                it.laid.remove(&id);
                it.let_go_later(cx);
            })
            .detach();
            cx.subscribe(pane, Self::hears).detach();
        });
    }

    fn hears(&mut self, pane: Entity<EditorPane>, event: &EditorEvent, cx: &mut Context<Self>) {
        let is_ours = |it: &Self, cx: &App| {
            let file = pane.read(cx).file().map(Path::to_owned);
            file.filter(|file| is_validated(file) && it.is_on(cx))
        };
        match event {
            EditorEvent::Opened | EditorEvent::SavedAs(_) => {
                if let Some(file) = is_ours(self, cx) {
                    self.ask_whether_formatted(&folder(&file), false, cx);
                    self.tell_found(&pane, &file, cx);
                    self.look_for_tests(&pane, cx);
                }
            }
            EditorEvent::Saved => {
                let served = pane.read(cx).is_served();
                if let Some(file) = is_ours(self, cx).filter(|_| !served) {
                    self.validate(&folder(&file), None, cx);
                }
            }
            EditorEvent::Validate => {
                if let Some(file) = is_ours(self, cx) {
                    self.ask_whether_formatted(&folder(&file), true, cx);
                    self.validate(&folder(&file), Some(pane.downgrade()), cx);
                }
            }
            EditorEvent::AllowServer => {
                let Some(file) = pane.read(cx).file().map(Path::to_owned) else { return };
                let looked = self.served.get(&folder(&file)).and_then(|it| it.looked.clone());
                if let Some(carried) = looked.flatten() {
                    self.ask(&folder(&file), carried, false, pane.downgrade(), cx);
                }
            }
            _ => {}
        }
    }

    fn is_on(&self, cx: &App) -> bool {
        let settings = self.settings.read(cx);
        settings.value("terraform.enabled").and_then(|it| it.as_bool()) != Some(false)
    }

    /// What is to be done for a press on how it stands.
    pub fn press(&self, pane: &EditorPane) -> Pressed {
        let folder = pane.file().map(folder).unwrap_or_default();
        let module = self.modules.get(&folder);
        match module.map(|it| &it.says) {
            Some(Says::NeedsInit(_)) => Pressed::Type(folder, "terraform init"),
            Some(Says::Wrong(..)) => match module.and_then(Module::first) {
                Some((file, line, column)) => {
                    Pressed::Goes(Target::Line { file, line, column: Some(column) })
                }
                None => Pressed::Validates,
            },
            _ => Pressed::Validates,
        }
    }

    /// Those that are open and in `folder`.
    fn shown(&self, folder: &Path, cx: &App) -> Vec<Shown> {
        let of = |pane: &WeakEntity<EditorPane>| {
            let it = pane.upgrade()?;
            let it = it.read(cx);
            let file = it.file().filter(|file| is_validated(file) && file.parent() == Some(folder));
            let (file, version) = (file?.to_owned(), it.version());
            Some(Shown { pane: pane.clone(), file, version })
        };
        self.panes.iter().filter_map(of).collect()
    }

    // Validate.

    /// `asked` is the pane where the person asks for it. With a save a folder that needs
    /// an init isn't looked at again.
    fn validate(
        &mut self,
        folder: &Path,
        asked: Option<WeakEntity<EditorPane>>,
        cx: &mut Context<Self>,
    ) {
        // What is on the screen by its end may be another text than it reads.
        let mut shown = self.shown(folder, cx);
        shown.retain(|it| it.pane.upgrade().is_some_and(|it| !it.read(cx).is_unsaved()));
        let reads: Vec<_> = shown.iter().map(|it| (it.pane.entity_id(), it.version)).collect();
        let module = self.modules.entry(folder.to_owned()).or_default();
        if module.asking || matches!(module.says, Says::NeedsInit(_)) && asked.is_none() {
            return;
        }
        if module.running.is_some() {
            module.again |= module.reads != reads;
            module.pressed = asked.or(module.pressed.take());
            return;
        }
        (module.says, module.reads) = (Says::Running, reads);
        let agreed = [self.agreed.clone(), self.session.agreed().clone()];
        cx.notify();
        let finds = self.finds(folder, cx);
        let of = folder.to_owned();
        let (processes, environment) = (self.processes.clone(), self.environment.clone());
        let runs = cx.background_executor().spawn(async move {
            // First: it may take long to find, and nothing starts long after the look.
            let terraform = finds.await;
            let carried = carried(&of, false, &processes, &environment);
            let carried = carried.filter(|it| !agreed.iter().any(|agreed| agreed.has(it)));
            if carried.is_some() {
                return (Says::Carries, BTreeMap::new(), carried);
            }
            let (says, found) = match terraform {
                Err(why) => (Says::Failed(why), BTreeMap::new()),
                Ok(terraform) => match terraform.validate().await {
                    Ok(validation) => read(validation),
                    Err(error) => (Says::Failed(error.to_string()), BTreeMap::new()),
                },
            };
            // By the names that the panes have for them, whatever links there are.
            let whole = |(name, found): (String, _)| match name.is_empty() {
                true => (PathBuf::new(), found),
                false => (plain(&of.join(name)), found),
            };
            (says, found.into_iter().map(whole).collect::<BTreeMap<_, _>>(), None)
        });
        let folder = folder.to_owned();
        let task = cx.spawn({
            let folder = folder.clone();
            async move |this, cx| {
                let (says, found, carried) = runs.await;
                let _ = this.update(cx, |it, cx| {
                    let Some(module) = it.modules.get_mut(&folder) else { return };
                    (module.says, module.found, module.running) = (says, found, None);
                    let pressed = module.pressed.take();
                    // A save's asks nothing, so a press during it is one for another.
                    let again =
                        std::mem::take(&mut module.again) || pressed.is_some() && asked.is_none();
                    let asked = pressed.or(asked);
                    it.tell(&folder, &shown, cx);
                    match (carried, asked) {
                        (Some(carried), Some(pane)) => {
                            // One yes for the server that waits for it, too.
                            let waits = pane.read_with(cx, |it, _| it.awaits_yes());
                            let whole =
                                it.served.get(&folder).filter(|_| matches!(waits, Ok(true)));
                            let whole = whole.and_then(|it| it.looked.clone()).flatten();
                            let both = whole.filter(|it| it.files.is_superset(&carried.files));
                            it.ask(&folder, both.unwrap_or(carried), true, pane, cx);
                        }
                        (None, asked) if again => it.validate(&folder, asked, cx),
                        _ => {}
                    }
                });
            }
        });
        if let Some(module) = self.modules.get_mut(&folder) {
            module.running = Some(task);
        }
    }

    /// Asks whether the providers that a repository brought may start: these, and no
    /// others that are there by then. Validate runs then, if that is what it was for,
    /// and the servers that waited start.
    fn ask(
        &mut self,
        folder: &Path,
        carried: Carried,
        validates: bool,
        pane: WeakEntity<EditorPane>,
        cx: &mut Context<Self>,
    ) {
        let module = self.modules.entry(folder.to_owned()).or_default();
        if std::mem::replace(&mut module.asking, true) {
            return;
        }
        let detail = format!(
            "terraform validate and Terraform’s language server start the providers {}: \
             programs that no registry has checked. They get none of your credentials, but \
             run as you.",
            carried.said()
        );
        let folder = folder.to_owned();
        cx.spawn(async move |this, cx| {
            let question = "Start providers that came with the repository?";
            let asks = pane.update(cx, |pane, cx| {
                pane.ask_person(question, &detail, &["Start", "Cancel"], cx)
            });
            let is_yes = match asks {
                Ok(Some(answer)) => answer.await == Ok(0),
                _ => false,
            };
            let _ = this.update(cx, |it, cx| {
                it.modules.entry(folder.clone()).or_default().asking = false;
                if !is_yes {
                    return;
                }
                it.agreed.add(&carried);
                // Another may have come while the question stood. Validate looks again by
                // itself; the servers that wait are asked about once more.
                it.look_again_at_all((!validates).then(|| (folder.clone(), pane.clone())), cx);
                if validates {
                    it.validate(&folder, Some(pane), cx);
                }
            });
        })
        .detach();
    }

    // The language server.

    /// For the servers of every pane. That is asked while a pane is at work, so the
    /// answer for a Terraform file is what is known by then, and the pane is told when
    /// more is.
    pub fn may_start(this: &Entity<Self>) -> impl Fn(&Path, &mut App) -> Permission + 'static {
        let this = this.downgrade();
        move |file, cx| {
            if !Servers::starts_providers(file) {
                return Permission::Given;
            }
            let may = this.update(cx, |it, cx| it.may_serve(file, cx));
            may.unwrap_or(Permission::Refused)
        }
    }

    fn may_serve(&mut self, file: &Path, cx: &mut Context<Self>) -> Permission {
        let folder = folder(file);
        let served = self.served.entry(folder.clone()).or_default();
        let may = match &served.looked {
            Some(Some(carried))
                if !self.agreed.has(carried) && !self.session.agreed().has(carried) =>
            {
                Permission::NotYet
            }
            Some(_) => Permission::Given,
            None => Permission::Looking,
        };
        if served.is_now {
            return may;
        }
        // Whatever it was the last time, somebody may have pulled another since.
        if served.looking.is_none() {
            let (file, follows) = (file.to_owned(), self.follows.clone());
            let finds = cx.background_executor().spawn(async move {
                let root = Servers::starts_providers_in(&file)?;
                // From before it is looked at: nothing that comes later goes unheard.
                follows.follow(&root);
                Some(root)
            });
            served.looking = Some(cx.spawn(async move |this, cx| {
                let root = finds.await;
                let looks = this.update(cx, |it, cx| {
                    let root = root.clone()?;
                    Some(it.looks_at(&root, cx))
                });
                let looked = match looks {
                    Ok(Some(looks)) => looks.await,
                    _ => None,
                };
                let waiting = this.update(cx, |it, cx| {
                    let served = it.served.entry(folder.clone()).or_default();
                    (served.root, served.looking) = (root.clone(), None);
                    match root {
                        Some(root) => it.settle(&root, looked, Some(&folder), cx),
                        None => {
                            served.looked = Some(None);
                            let panes = it.told_now(|of, _| of == folder, cx);
                            Told { panes, is_over: false }
                        }
                    }
                });
                Self::tell_servers(&this, waiting.unwrap_or_default(), cx);
            }));
        }
        if may == Permission::Given { Permission::Looking } else { may }
    }

    fn looks_at(&self, root: &Path, cx: &App) -> Task<Option<Carried>> {
        let (processes, environment) = (self.processes.clone(), self.environment.clone());
        let root = root.to_owned();
        cx.background_executor()
            .spawn(async move { carried(&root, true, &processes, &environment) })
    }

    /// What the repository brings in `root` is this now. A server that runs there may start it
    /// any moment, so where nobody has said yes to it that is ended, and the panes wait for
    /// the yes. Else those hear that wait for one, and those of `asking`, who began it.
    fn settle(
        &mut self,
        root: &Path,
        looked: Option<Carried>,
        asking: Option<&Path>,
        cx: &mut Context<Self>,
    ) -> Told {
        let may = looked.as_ref().is_none_or(|it| self.is_agreed(it));
        self.follows.knows(root, looked.as_ref());
        for served in self.served.values_mut().filter(|it| it.root.as_deref() == Some(root)) {
            served.looked = Some(looked.clone());
        }
        if may {
            self.servers.release_providers(root);
        } else {
            self.servers.hold_providers(root);
        }
        let mut panes = self.told_now(|_, it| it.root.as_deref() == Some(root), cx);
        // The others know already.
        panes.retain(|it| {
            let pane = it.read(cx);
            let is_asking = asking.is_some() && pane.file().and_then(Path::parent) == asking;
            is_asking || pane.awaits_yes() == may
        });
        Told { panes, is_over: !may }
    }

    fn is_agreed(&self, carried: &Carried) -> bool {
        self.agreed.has(carried) || self.session.agreed().has(carried)
    }

    /// Something came to `root`, or may have. `asks`: whom to ask, where there is something
    /// that they haven't said yes to.
    fn look_again(&mut self, root: PathBuf, asks: Option<Asks>, cx: &mut Context<Self>) {
        if let Some(again) = self.looking.get_mut(&root) {
            again.is_old = true;
            again.asks = asks.or(again.asks.take());
            return;
        }
        self.looking.insert(root.clone(), Again { is_old: false, asks });
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(looks) = this.update(cx, |it, cx| it.looks_at(&root, cx)) else { return };
                let looked = looks.await;
                let told = this.update(cx, |it, cx| it.settle(&root, looked.clone(), None, cx));
                let Ok(told) = told else { return };
                Self::tell_servers(&this, told, cx);
                let is_done = this.update(cx, |it, cx| {
                    if it.looking.get_mut(&root).is_some_and(|it| std::mem::take(&mut it.is_old)) {
                        return false;
                    }
                    let asks = it.looking.remove(&root).and_then(|it| it.asks);
                    let new = looked.filter(|new| !it.is_agreed(new));
                    if let Some((new, (folder, pane))) = new.zip(asks) {
                        it.ask(&folder, new, false, pane, cx);
                    }
                    true
                });
                if is_done.unwrap_or(true) {
                    return;
                }
            }
        })
        .detach();
    }

    /// The person has said yes to something: whether that is all, wherever a server waits.
    /// `asks` as in [`look_again`](Self::look_again), with the folder that it was for.
    fn look_again_at_all(&mut self, asks: Option<Asks>, cx: &mut Context<Self>) {
        let own = asks.as_ref().and_then(|it| self.served.get(&it.0)?.root.clone());
        let waits = self.served.values().filter(|it| matches!(it.looked, Some(Some(_))));
        let roots: BTreeSet<PathBuf> = waits.filter_map(|it| it.root.clone()).collect();
        for root in roots {
            let asks = asks.clone().filter(|_| own.as_ref() == Some(&root));
            self.look_again(root, asks, cx);
        }
    }

    /// The panes of the folders `of` that hear now whether their servers may start.
    fn told_now(
        &mut self,
        of: impl Fn(&Path, &Served) -> bool,
        cx: &App,
    ) -> Vec<Entity<EditorPane>> {
        for (folder, served) in &mut self.served {
            served.is_now = served.looked.is_some() && of(folder, served);
        }
        let is_one = |it: &Entity<EditorPane>| {
            let of = it.read(cx).file().and_then(Path::parent);
            of.is_some_and(|of| self.served.get(of).is_some_and(|it| it.is_now))
        };
        self.panes.iter().filter_map(WeakEntity::upgrade).filter(is_one).collect()
    }

    /// They ask again whether they may, which can't be while this is at work.
    fn tell_servers(this: &WeakEntity<Self>, told: Told, cx: &mut AsyncApp) {
        for pane in told.panes {
            pane.update(cx, |pane, cx| match told.is_over {
                true => pane.serve_anew(cx),
                false => pane.serve(cx),
            });
        }
        let _ = this.update(cx, |it, _| it.served.values_mut().for_each(|it| it.is_now = false));
    }

    /// Tells the open files of the folder that `shown` has, if their text is still the same,
    /// what was found in them.
    fn tell(&mut self, folder: &Path, shown: &[Shown], cx: &mut Context<Self>) {
        for Shown { pane, file, version } in self.shown(folder, cx) {
            let Some(pane) = pane.upgrade() else { continue };
            let was = shown.iter().find(|it| it.pane.entity_id() == pane.entity_id());
            let is_same = was.is_some_and(|it| it.version == version && it.file == file);
            let Some(module) = self.modules.get(folder).filter(|_| is_same) else { continue };
            let found = module.of(&file, pane.read(cx).text());
            self.lay(&pane, |it| it.validated = found, cx);
        }
        cx.notify();
    }

    /// A file of a folder that was looked at before it was opened: unless somebody wrote
    /// to it since, which its own save or theirs says.
    fn tell_found(&mut self, pane: &Entity<EditorPane>, file: &Path, cx: &mut Context<Self>) {
        let module = self.modules.get(&folder(file)).filter(|it| it.running.is_none());
        let Some(module) = module.filter(|it| !it.found.is_empty()) else { return };
        let found = module.of(file, pane.read(cx).text());
        self.lay(pane, |it| it.validated = found, cx);
    }

    // Formatting.

    /// The folder's terraform, looked for beside the interface.
    fn finds(
        &self,
        folder: &Path,
        cx: &App,
    ) -> impl Future<Output = Result<Terraform, String>> + Send + use<> {
        let (runs, home, folder) = (self.runs.clone(), self.home.clone(), folder.to_owned());
        let program = program(self.settings.read(cx));
        async move {
            let is_pinned = root_at(&folder, &home).is_some_and(|it| it.wanted.pin.is_some());
            let asked = Asked { setting: program.as_deref(), is_pinned };
            runs.find(&folder, asked).await.map_err(|error: NotFound| error.to_string())
        }
    }

    /// Asks once whether all that is around a folder is formatted, and `again` when a
    /// person formats or validates: they may have done it in a terminal.
    fn ask_whether_formatted(&mut self, folder: &Path, again: bool, cx: &mut Context<Self>) {
        let of_saves = self.settings.read(cx).value("terraform.formatOnSave");
        if of_saves.and_then(|it| it.as_bool()) != Some(true) {
            return;
        }
        let module = self.modules.entry(folder.to_owned()).or_default();
        let known = module.scope.clone();
        if let Some(scope) = known.as_ref().and_then(|it| self.scopes.get(it))
            && (scope.asking.is_some() || scope.passes.is_some() && !again)
        {
            return;
        }
        let (home, of) = (self.home.clone(), folder.to_owned());
        let looks = cx.background_executor().spawn(async move {
            // Never the person's whole home, which may be a repository.
            let top = of.ancestors().find(|it| it.join(".git").exists()).map(Path::to_owned);
            top.and_then(|top| Checkout::open(&top, &home))
        });
        let (finds, folder) = (self.finds(folder, cx), folder.to_owned());
        cx.spawn(async move |this, cx| {
            let checkout = looks.await;
            let scope = checkout.as_ref().map_or(folder.clone(), |it| it.top().to_owned());
            let _ = this.update(cx, |it, cx| {
                it.modules.entry(folder).or_default().scope = Some(scope.clone());
                let of = it.scopes.entry(scope.clone()).or_default();
                if of.asking.is_some() || of.passes.is_some() && !again {
                    return;
                }
                let runs = cx.background_executor().spawn(async move {
                    let terraform = finds.await.ok()?;
                    let files = checkout.as_ref().map_or(Files::OfTheFolder, Files::Below);
                    Some(terraform.unformatted(files).await.ok()?.is_empty())
                });
                of.asking = Some(cx.spawn(async move |this, cx| {
                    let passes = runs.await;
                    let _ = this.update(cx, |it, cx| {
                        it.scopes.insert(scope, Scope { passes, asking: None });
                        cx.notify();
                    });
                }));
            });
        })
        .detach();
    }

    fn format(
        &mut self,
        file: &Path,
        text: &Rope,
        wants: Wants,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<String, String>>> {
        if !is_formatted(file) || !self.is_on(cx) {
            return None;
        }
        let folder = folder(file);
        match wants {
            Wants::Person => self.ask_whether_formatted(&folder, true, cx),
            Wants::Save => {
                let of_saves = self.settings.read(cx).value("terraform.formatOnSave");
                let scope = self.modules.get(&folder)?.scope.as_ref()?;
                let passes = self.scopes.get(scope)?.passes == Some(true);
                if !passes || of_saves.and_then(|it| it.as_bool()) != Some(true) {
                    return None;
                }
            }
        }
        let (finds, text) = (self.finds(&folder, cx), text.clone());
        Some(cx.background_executor().spawn(async move {
            let formatted = finds.await?.format(&text.to_string()).await;
            formatted.map_err(|error| error.to_string())
        }))
    }
}

impl Module {
    fn of(&self, file: &Path, text: &Rope) -> Vec<Found> {
        let Some(found) = self.found.get(&plain(file)) else { return Vec::new() };
        let text = text.to_string();
        found.iter().filter_map(|it| marked(it, &text, VALIDATE)).collect()
    }

    /// Where the first error stands, or else the first warning.
    fn first(&self) -> Option<(PathBuf, usize, usize)> {
        let all = self.found.iter().filter(|it| !it.0.as_os_str().is_empty());
        let all = all.flat_map(|(file, found)| found.iter().map(move |it| (file, it)));
        let (file, first) = all.min_by_key(|it| it.1.severity != Severity::Error)?;
        let start = first.start?;
        Some((file.clone(), start.line, start.column))
    }
}

/// Where it stands in `text`. None: nowhere.
fn marked(it: &Diagnostic, text: &str, program: &'static str) -> Option<Found> {
    Some(Found {
        place: it.range_in(text)?,
        is_error: it.severity == Severity::Error,
        words: it.said(),
        program,
    })
}

fn folder(file: &Path) -> PathBuf {
    file.parent().unwrap_or(file).to_owned()
}

/// Without the `.` and `..` that validate's names of files elsewhere have.
fn plain(file: &Path) -> PathBuf {
    let mut plain = PathBuf::new();
    for part in file.components() {
        match part {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => drop(plain.pop()),
            part => plain.push(part),
        }
    }
    plain
}

/// The person's setting for which program it is.
pub fn program(settings: &Settings) -> Option<PathBuf> {
    let path = settings.value("terraform.path")?;
    Some(path.as_str()?.trim()).filter(|it| !it.is_empty()).map(PathBuf::from)
}

struct ForEditor(WeakEntity<Terraforms>);

impl Helps for ForEditor {
    fn knows(&self, file: &Path, cx: &App) -> bool {
        let Some(it) = self.0.upgrade() else { return false };
        is_validated(file) && it.read(cx).is_on(cx)
    }

    fn format(
        &self,
        file: &Path,
        text: &Rope,
        wants: Wants,
        cx: &mut App,
    ) -> Option<Task<Result<String, String>>> {
        self.0.update(cx, |it, cx| it.format(file, text, wants, cx)).ok()?
    }
}

#[cfg(test)]
mod tests;
