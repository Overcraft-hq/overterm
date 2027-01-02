//! The agents' way into the app: `overterm-bridge` joined to the windows. Each pane is
//! given its own address and key as it starts, and what its agent asks the person is
//! laid over it as a card (`overterm-ask`).
//!
//! The bridge calls on threads of its own, and never waits for a window: it reads what
//! was written down here ([`Known`]) when the windows were last looked at. What it has
//! to say comes the other way, as a word that there is something new.
//!
//! How one is started is in [`starts`].

mod aside;
mod clusters;
mod computer;
mod container;
mod git;
mod looking;
mod proposing;
mod returning;
mod roots;
mod starts;
mod walls;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use futures::channel::oneshot;
use ghostty_vt::Event;
use gpui::{App, AppContext as _, Context, Entity, EntityId, SharedString, Subscription, Task};
use gpui::{WeakEntity, Window};
use overterm_activity::agent::Agent;
use overterm_agent_tools::task::Proposals;
use overterm_agents::hooks;
use overterm_agents::told::Line;
use overterm_ask::{Card, CardEvent, Look};
use overterm_bridge::{Bridge, Feature, Host, Options, PaneOptions, Reply, Request, Who};
use overterm_git::program::Git;
use overterm_kubernetes::Asker;
use overterm_layout::PaneId;
use overterm_platform::process::ProcessId;
use overterm_platform::{Folder, Platform};
use overterm_terminal::{Launch, PaneEvent, TerminalPane};
use overterm_terraform_agents::Agents as Terraform;
use overterm_terraform_view::Judge;
use overterm_window::{ChromeTheme, Says, Word, WordIs, Workspace, window_of, windows};

use crate::panes::Panes;
use crate::prompts::Prompts;
use crate::settings::{Changed, Settings};
use crate::terraform::Terraforms;
use container::Containers;
pub use container::way_of;
pub use proposing::Opens;
pub use returning::kept;
use roots::Marked;
pub use starts::{Before, SANDBOX};
use starts::{Found, PATIENCE, Started, Starts};

/// The panes' config files, a folder for each run of the app: two may run at once.
const CONFIGS: &str = "agents";

/// So many words of hooks may wait for the app.
const MOST_HEARD: usize = 1000;

/// What the bridge's threads read of the app, and tell it.
struct Known {
    panes: Mutex<HashMap<Arc<str>, Pane>>,
    set: Mutex<Set>,
    changed: UnboundedSender<()>,
    /// What is production, as the panel and its questions say it.
    judge: Judge,
    /// What the agents' own hooks said, each by its pane's name, until the app has it.
    heard: Mutex<Vec<(Arc<str>, hooks::Event)>>,
    /// What agents propose as tasks, and what of it the person declined.
    proposals: Proposals,
    /// So much later is it for what the person declined.
    #[cfg(test)]
    later: Mutex<Duration>,
    home: PathBuf,
}

/// What the person set about agents.
#[derive(Clone, PartialEq)]
struct Set {
    coordination: bool,
    /// `agents.openInFront`: an agent may offer the person a review.
    open_in_front: bool,
    /// `agents.gitAccess`, and whether it names the files a worktree changed.
    git: bool,
    worktree_names: bool,
    always_allowed: Vec<String>,
    has_terraform: bool,
    has_kubernetes: bool,
    /// What an agent's browser goes by.
    browser: overterm_browser_column::AgentWishes,
    docker: overterm_docker_page::AgentWishes,
    databases: overterm_database_page::AgentWishes,
    api: overterm_api_page::AgentWishes,
    notes: overterm_notes_view::AgentWishes,
    simulator: overterm_simulator_view::AgentWishes,
    /// Off only by the person's own word for it.
    hears_hooks: bool,
    /// Their terraform, where it isn't the first on the path.
    terraform: Option<PathBuf>,
    marked: Arc<Marked>,
    computer: computer::Set,
    /// `agents.startTasks`, and what a proposal begins with.
    proposing: proposing::Set,
}

impl Set {
    fn of(settings: &Settings) -> Self {
        // One that has no value isn't on: each here lets an agent do something.
        let is_on = |key: &str| settings.value(key).and_then(|it| it.as_bool()) == Some(true);
        let allowed = settings.value("agents.alwaysAllowedTools");
        Self {
            coordination: is_on("agents.coordination"),
            open_in_front: is_on("agents.openInFront"),
            git: is_on("agents.gitAccess"),
            worktree_names: is_on("agents.worktreeFileNames"),
            always_allowed: allowed
                .and_then(|it| it.as_list().map(<[_]>::to_vec))
                .unwrap_or_default(),
            has_terraform: is_on("terraform.enabled") && is_on("terraform.agentAccess"),
            has_kubernetes: is_on("kubernetes.enabled") && is_on("kubernetes.agentAccess"),
            browser: overterm_browser_column::AgentWishes {
                // Only where a page can be laid in the window.
                is_on: is_on("browser.enabled")
                    && is_on("browser.agentControl")
                    && overterm_browser_column::can_lay_pages(),
                hosts: settings
                    .value("browser.agentHosts")
                    .and_then(|it| it.as_list().map(<[_]>::to_vec))
                    .unwrap_or_default(),
                engine: settings.browser().engine,
                // Masked unless turned off: one that has no value masks.
                mask_screenshots: settings
                    .value("browser.agentScreenshotMasking")
                    .and_then(|it| it.as_bool())
                    != Some(false),
            },
            docker: overterm_docker_page::AgentWishes {
                is_on: is_on("docker.enabled") && is_on("docker.agentAccess"),
                writes: is_on("docker.enabled")
                    && is_on("docker.agentAccess")
                    && is_on("docker.agentWrites"),
            },
            databases: overterm_database_page::AgentWishes {
                is_on: is_on("database.enabled") && is_on("database.agentAccess"),
                writes: is_on("database.agentWrites"),
                writes_on_production: is_on("database.agentWritesOnProduction"),
            },
            api: overterm_api_page::AgentWishes {
                is_on: is_on("api.enabled") && is_on("api.agentControl"),
                production: is_on("api.agentProduction"),
            },
            notes: overterm_notes_view::AgentWishes {
                is_on: is_on("notes.enabled") && is_on("notes.agentAccess"),
                adds: is_on("notes.agentWrites"),
                draws: is_on("notes.agentDrawings"),
                // None where nobody says which: nothing is open then.
                folders: settings
                    .value("notes.agentFolders")
                    .and_then(|it| it.as_list().map(<[_]>::to_vec))
                    .unwrap_or_default(),
                vault: settings.notes().vault,
            },
            simulator: overterm_simulator_view::AgentWishes {
                is_on: is_on("browser.simulator") && is_on("browser.simulatorAgentAccess"),
                mask_screenshots: settings
                    .value("browser.agentScreenshotMasking")
                    .and_then(|it| it.as_bool())
                    != Some(false),
            },
            hears_hooks: settings.value("agents.hooks").and_then(|it| it.as_bool()) != Some(false),
            terraform: crate::terraform::program(settings),
            marked: Arc::new(Marked::of(settings.marks())),
            computer: computer::Set::of(settings, is_on),
            proposing: proposing::Set::of(
                |key| settings.value(key)?.as_str().map(str::to_owned),
                is_on("agents.startTasks"),
            ),
        }
    }
}

/// One by its name: who works in it and where, and what that one says it does.
#[derive(Default)]
struct Pane {
    who: Who,
    line: Option<Line>,
    directory: Option<PathBuf>,
    /// What its agent is told of itself, with the tools.
    told: Option<&'static str>,
    /// An agent's proposal made it.
    is_proposed: bool,
    /// Its agent is in its own sandbox.
    is_isolated: bool,
}

impl Known {
    fn panes(&self) -> MutexGuard<'_, HashMap<Arc<str>, Pane>> {
        self.panes.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn set(&self) -> MutexGuard<'_, Set> {
        self.set.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn takes_heard(&self) -> Vec<(Arc<str>, hooks::Event)> {
        std::mem::take(&mut *self.heard.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn tell(&self) {
        let _ = self.changed.unbounded_send(());
    }
}

impl Host for Known {
    fn who(&self, pane: &str) -> Option<Who> {
        self.panes().get(pane).map(|it| it.who.clone())
    }

    fn always_allowed(&self) -> Vec<String> {
        self.set().always_allowed.clone()
    }

    /// The app doesn't write settings yet. No tool that offers it is given to agents.
    fn allow_always(&self, _: &str) {}

    fn told(&self, pane: &str) -> Option<String> {
        self.panes().get(pane)?.told.map(str::to_owned)
    }

    fn questions_changed(&self) {
        self.tell();
    }

    fn takes_hooks(&self) -> bool {
        self.set().hears_hooks
    }

    fn hook(&self, pane: &str, event: &[u8]) {
        let event = hooks::Event::read(event).filter(|_| self.set().hears_hooks);
        if let Some(event) = event {
            let mut heard = self.heard.lock().unwrap_or_else(PoisonError::into_inner);
            // Nobody takes them any more: the app ends.
            if heard.len() < MOST_HEARD {
                heard.push((pane.into(), event));
            }
            drop(heard);
            self.tell();
        }
    }
}

impl overterm_agent_tools::Host for Known {
    /// In the card under its tab.
    fn shows_lines(&self) -> bool {
        true
    }

    fn says(&self, pane: &str, line: Option<Line>) -> bool {
        let has_it = self.panes().get_mut(pane).map(|it| it.line = line).is_some();
        self.tell();
        has_it
    }
}

/// What agents are given of what the app has.
pub struct Given<'a> {
    pub terraforms: &'a Entity<Terraforms>,
    pub judge: Judge,
    pub panes: &'a Entity<Panes>,
    pub activity: &'a overterm_activity_page::Reads,
    pub clusters: Asker,
    pub docker: &'a Entity<overterm_docker_page::Docker>,
    pub began: &'a crate::tasks::Began,
    pub databases: &'a Entity<overterm_database_page::Databases>,
    pub apis: &'a Entity<overterm_api_page::Apis>,
}

/// What the tools ask of the windows' side.
struct Asks {
    browsing: UnboundedSender<overterm_browser_column::Asked>,
    docker: overterm_docker_page::ForAgents,
    databases: overterm_database_page::ForAgents,
    api: overterm_api_page::ForAgents,
    /// None where no drawing can be made.
    drawer: Option<overterm_notes_view::Drawer>,
    /// A review the person said yes to, for its pane's window.
    reviews: UnboundedSender<overterm_review::Opening>,
    /// A task that the person wants to look at, for New Task.
    tasks: UnboundedSender<overterm_agent_tools::task::Opening>,
    /// What the person's shell said, for whether an agent is there.
    shell: proposing::Said,
}

fn features(
    known: &Arc<Known>,
    launch: &Launch,
    given: &Given<'_>,
    asks: Asks,
    disk: &overterm_disk_page::Reads,
    cx: &App,
) -> Vec<Feature> {
    let (coordination, set, browser) = (known.clone(), known.clone(), known.clone());
    let (docking, panes, databasing) = (known.clone(), known.clone(), known.clone());
    let checkout: overterm_docker_page::Checkout =
        Arc::new(move |pane| overterm_terraform_agents::Host::checkout(&*panes, pane));
    let (apiing, checking) = (known.clone(), known.clone());
    let api_checkout: overterm_api_page::Checkout =
        Arc::new(move |pane| overterm_terraform_agents::Host::checkout(&*checking, pane));
    let platform = &launch.platform;
    let simulating = known.clone();
    let simulator = overterm_simulator_view::agent_feature(
        crate::simulator::simctl(platform, &launch.processes),
        move || simulating.set().simulator,
    );
    let mut features = vec![
        overterm_agent_tools::feature(known.clone(), move || coordination.set().coordination),
        // Off while nobody knows what the person marked, whatever this says.
        terraform(known, launch, given.terraforms.read(cx))
            .feature(move || set.set().has_terraform),
        overterm_browser_column::feature(asks.browsing, move || browser.set().browser.clone()),
        overterm_docker_page::agent_feature(asks.docker, move || docking.set().docker, checkout),
        clusters::feature(known, launch, given.clusters.clone()),
        overterm_database_page::agent_feature(asks.databases, move || databasing.set().databases),
        overterm_api_page::agent_feature(asks.api, move || apiing.set().api, api_checkout),
        notes(known, launch, asks.drawer),
        computer::activity(known, given.activity, &given.began.reserved, platform, cx),
        computer::disk(known, disk, given.activity.sampler(cx), platform),
        git::feature(known, launch),
        reviews(known, launch, asks.reviews),
        proposing::feature(
            known,
            launch,
            (given.began.clone(), given.activity.sampler(cx)),
            asks.shell,
            asks.tasks,
        ),
    ];
    features.extend(simulator);
    features
}

/// `ui_open_review`: a review of the pane's own checkout, offered on a card over it.
fn reviews(
    known: &Arc<Known>,
    launch: &Launch,
    opens: UnboundedSender<overterm_review::Opening>,
) -> Feature {
    let (panes, on) = (known.clone(), known.clone());
    let loader = overterm_review::Loader::new(&launch.processes, &launch.platform.environment());
    let checkout: overterm_review::Checkout =
        Arc::new(move |pane| overterm_terraform_agents::Host::checkout(&*panes, pane));
    overterm_review::agent_feature(loader, opens, checkout, move || on.set().open_in_front)
}

/// The person's vault, for the agent of a pane.
fn notes(
    known: &Arc<Known>,
    launch: &Launch,
    drawer: Option<overterm_notes_view::Drawer>,
) -> Feature {
    let (wishes, panes) = (known.clone(), known.clone());
    overterm_notes_view::agent_feature(overterm_notes_view::ForAgents {
        platform: launch.platform.clone(),
        git: Git::new(&launch.processes, &launch.platform.environment()),
        wishes: Box::new(move || wishes.set().notes.clone()),
        place: Box::new(move |pane| {
            let agent = Host::who(&*panes, pane)?.agent;
            let checkout = overterm_terraform_agents::Host::checkout(&*panes, pane);
            Some(overterm_notes_view::Place { agent, checkout })
        }),
        drawer,
    })
}

/// What Docker's tools ask of the app: a line typed into a tab of the window in front.
fn docker(
    hub: &Entity<overterm_docker_page::Docker>,
    home: PathBuf,
    cx: &mut App,
) -> overterm_docker_page::ForAgents {
    let types: overterm_docker_page::TypesInFront = std::rc::Rc::new(move |typed, cx| {
        let Some(window) = windows(cx).into_iter().next() else { return false };
        let folder = typed.folder.unwrap_or_else(|| home.clone());
        window
            .update(cx, |workspace, window, cx| {
                crate::host::type_in(workspace, folder, typed.line, false, window, cx);
            })
            .is_ok()
    });
    overterm_docker_page::ForAgents::new(hub, types, cx)
}

/// Terraform's tools, over the runs and the session that the app has of them.
fn terraform(known: &Arc<Known>, launch: &Launch, terraforms: &Terraforms) -> Terraform {
    let (platform, processes) = (&launch.platform, &launch.processes);
    let (runs, session) = (terraforms.runs().clone(), terraforms.session().clone());
    Terraform::new(known.clone(), platform, processes, &platform.environment(), runs, session)
}

/// A question as it lies over its pane.
struct Shown {
    question: u64,
    pane: PaneId,
    card: Entity<Card>,
    _heard: Subscription,
}

/// One for the app.
pub struct Agents {
    /// None: it couldn't be started, or the app has ended.
    bridge: Option<Arc<Bridge>>,
    folder: Option<PathBuf>,
    known: Arc<Known>,
    /// The panes by their terminals.
    names: HashMap<EntityId, Arc<str>>,
    terminals: HashMap<Arc<str>, WeakEntity<TerminalPane>>,
    /// Why the agent of a pane has no tools.
    without: HashMap<Arc<str>, SharedString>,
    shown: HashMap<Arc<str>, Shown>,
    /// What the agent of a pane finds the bridge by.
    found: HashMap<Arc<str>, Found>,
    /// Those that were started here and haven't ended, by their terminals: one without a
    /// name, and so without tools, is started all the same.
    started: HashMap<EntityId, Started>,
    /// What is done in a terminal before anything else is, until that is over.
    before: HashMap<EntityId, oneshot::Receiver<Before>>,
    /// What runs in each by the last look, or is still to go on there.
    running: HashMap<EntityId, returning::Known>,
    shell: looking::Shell,
    starts: Arc<Starts>,
    /// How long a shell is waited for.
    patience: Duration,
    settings: Entity<Settings>,
    /// What waits for them.
    prompts: Entity<Prompts>,
    /// Who is told of the windows, for the tools that ask whose a pane is.
    panes: Entity<Panes>,
    disk: overterm_disk_page::Reads,
    /// The panes whose tab was closed and may come back.
    closed: Vec<Arc<str>>,
    /// The terminals that an agent's proposal made.
    proposed: HashSet<EntityId>,
    opens_tasks: Option<Opens>,
    /// The windows are looked at once this update is over.
    is_due: bool,
    /// What was set of agents' containers, the last time that anything was.
    contained: container::Set,
    _setting: Subscription,
    _browsing: Task<()>,
    _reviewing: Task<()>,
    _proposing: Task<()>,
    _hearing: Task<()>,
}

impl Agents {
    /// What the disk is read with, for its page: whether a checkout is production, or may
    /// be, is said here, where there is one judge of that.
    pub fn disk(&self) -> &overterm_disk_page::Reads {
        &self.disk
    }

    #[cfg(test)]
    pub fn may_be_production(&self) -> impl Fn(&std::path::Path) -> bool + Send + Sync + use<> {
        self.starts.may_be_production()
    }

    /// The question that lies over this pane, and its buttons in their order.
    #[cfg(any(test, feature = "e2e"))]
    pub fn asked_over(&self, pane: PaneId, cx: &App) -> Option<(String, Vec<String>)> {
        let shown = self.shown.values().find(|it| it.pane == pane)?;
        let question = &shown.card.read(cx).request().question;
        let words = [&question.title, &question.detail].map(String::as_str).join("\n");
        let mut answers = vec![question.cancel.clone(), question.button.clone()];
        answers.extend(question.choices.iter().cloned());
        Some((words, answers))
    }

    /// The card of the question over this pane: what a scenario in a real window presses
    /// a button of, where nothing knows where the card is drawn.
    #[cfg(feature = "e2e")]
    pub fn card_over(&self, pane: PaneId) -> Option<Entity<Card>> {
        self.shown.values().find(|it| it.pane == pane).map(|it| it.card.clone())
    }

    pub fn new(
        launch: &Launch,
        settings: &Entity<Settings>,
        given: Given<'_>,
        cx: &mut App,
    ) -> Entity<Self> {
        let platform = &launch.platform;
        let (changed, mut changes) = unbounded();
        let set = Mutex::new(Set::of(settings.read(cx)));
        let known = Arc::new(Known {
            panes: Mutex::default(),
            set,
            changed,
            judge: given.judge.clone(),
            heard: Mutex::default(),
            proposals: Proposals::default(),
            #[cfg(test)]
            later: Mutex::default(),
            home: launch.platform.folders().path(Folder::Home).to_owned(),
        });
        let (browsing, mut asked) = unbounded::<overterm_browser_column::Asked>();
        let home = launch.platform.folders().path(Folder::Home).to_owned();
        let opens: overterm_notes_view::OpensInFront = std::rc::Rc::new(crate::host::open_in_front);
        let drawer = overterm_notes_view::Drawer::new(opens, cx);
        let databases = overterm_database_page::ForAgents::new(given.databases, cx);
        let api = overterm_api_page::ForAgents::new(given.apis, cx);
        let (reviews, mut reviewed) = unbounded::<overterm_review::Opening>();
        let (tasks, mut proposed) = unbounded::<overterm_agent_tools::task::Opening>();
        let said = proposing::Said::default();
        let docker = docker(given.docker, home, cx);
        let shell = said.clone();
        let asks = Asks { browsing, docker, databases, api, drawer, reviews, tasks, shell };
        let folder = own_folder(platform).map_err(|error| error.to_string());
        let place = given.docker.read(cx).place().cloned();
        let containers = Containers::new(launch, place, &given.began.reserved);
        let starts = Arc::new(Starts::new(folder.clone().ok(), &known, launch, containers));
        let production = starts.may_be_production();
        let sampler = given.activity.sampler(cx);
        let disk =
            overterm_disk_page::Reads::new(platform, &launch.processes, sampler, production, cx);
        let features = features(&known, launch, &given, asks, &disk, cx);
        let bridge = folder.clone().and_then(|folder| {
            let options = Options { folder, version: env!("CARGO_PKG_VERSION").to_owned() };
            Bridge::new(options, features, known.clone()).map_err(|it| it.to_string())
        });
        if let Err(error) = &bridge {
            eprintln!("overterm: no tools for agents: {error}");
        }
        let folder = folder.ok();
        let panes = given.panes.clone();
        let prompts = Prompts::new(cx);
        let containers = container::Set::of(settings.read(cx));
        let this = cx.new(|cx| Self {
            bridge: bridge.ok().map(Arc::new),
            folder,
            known,
            names: HashMap::new(),
            terminals: HashMap::new(),
            without: HashMap::new(),
            shown: HashMap::new(),
            found: HashMap::new(),
            started: HashMap::new(),
            before: HashMap::new(),
            running: HashMap::new(),
            shell: looking::Shell::new(&launch.processes, said),
            starts,
            patience: PATIENCE,
            settings: settings.clone(),
            prompts,
            panes,
            disk,
            closed: Vec::new(),
            proposed: HashSet::new(),
            opens_tasks: None,
            is_due: false,
            _setting: cx.subscribe(settings, |this: &mut Self, settings, _: &Changed, cx| {
                this.takes(Set::of(settings.read(cx)));
                // What is read of the windows may be more now.
                this.changed(cx);
                let set = container::Set::of(settings.read(cx));
                if std::mem::replace(&mut this.contained, set.clone()) != set {
                    this.tells_egresses(cx);
                }
            }),
            _browsing: cx.spawn(async move |this, cx| {
                while let Some(asked) = asked.next().await {
                    if this.update(cx, |this, cx| this.browse(asked, cx)).is_err() {
                        return;
                    }
                }
            }),
            _reviewing: cx.spawn(async move |this, cx| {
                while let Some(opening) = reviewed.next().await {
                    if this.update(cx, |this, cx| this.open_review(opening, cx)).is_err() {
                        return;
                    }
                }
            }),
            _proposing: cx.spawn(async move |this, cx| {
                while let Some(opening) = proposed.next().await {
                    if proposing::opens(&this, opening, cx).is_none() {
                        return;
                    }
                }
            }),
            _hearing: cx.spawn(async move |this, cx| {
                while changes.next().await.is_some() {
                    let hears = |this: &mut Self, cx: &mut Context<Self>| this.hears(cx);
                    if this.update(cx, hears).is_err() {
                        return;
                    }
                }
            }),
            contained: containers,
        });
        this.update(cx, |it, cx| it.sweeps(cx));
        this
    }

    /// An agent's question about its tab's pages, handed to that tab's window.
    fn browse(&self, asked: overterm_browser_column::Asked, cx: &mut Context<Self>) {
        let found = windows(cx).into_iter().find_map(|window| {
            let workspace = window.read(cx).ok()?;
            let mut terminals = workspace.terminals();
            let is_its = |id: EntityId| self.names.get(&id).is_some_and(|it| **it == *asked.pane);
            let (tab, _) = terminals.find(|(_, terminal)| is_its(terminal.entity_id()))?;
            Some((window, tab))
        });
        match found {
            Some((window, tab)) => overterm_browser_column::serve(asked, window, tab, cx),
            None => {
                let _ = asked.answer.send(Err("This pane's tab is gone.".to_owned()));
            }
        }
    }

    /// A review an agent offered and the person opened: its pane's tab brought, and the
    /// review over it — only while the pane still works in the checkout it was asked in.
    fn open_review(&self, opening: overterm_review::Opening, cx: &mut Context<Self>) {
        let now = overterm_terraform_agents::Host::checkout(&*self.known, &opening.pane);
        let now = now.map(|it| std::fs::canonicalize(&it).unwrap_or(it));
        if now.as_ref() != Some(&opening.root) {
            return;
        }
        let found = windows(cx).into_iter().find_map(|window| {
            let workspace = window.read(cx).ok()?;
            let mut terminals = workspace.terminals();
            let is_its = |id: EntityId| self.names.get(&id).is_some_and(|it| **it == *opening.pane);
            let (tab, _) = terminals.find(|(_, terminal)| is_its(terminal.entity_id()))?;
            Some((window, tab))
        });
        let Some((window, tab)) = found else { return };
        overterm_window::go_to_tab(tab, cx);
        let overterm_review::Opening { root, source, .. } = opening;
        let _ = window.update(cx, |workspace, window, cx| {
            if let Some(review) = overterm_review::Review::of(workspace) {
                review.open(root, source, window, cx);
            }
        });
    }

    /// Where agents reach the app. It ends with this, whoever else knows it.
    pub fn bridge(&self) -> Weak<Bridge> {
        self.bridge.as_ref().map(Arc::downgrade).unwrap_or_default()
    }

    pub fn prompts(&self) -> &Entity<Prompts> {
        &self.prompts
    }

    /// The person set something else: every agent whose tools are others now is told.
    fn takes(&mut self, set: Set) {
        let before = std::mem::replace(&mut *self.known.set(), set.clone());
        if before == set {
            return;
        }
        if let Some(Err(error)) = self.bridge.as_ref().map(|it| it.update()) {
            eprintln!("overterm: no tools for agents: {error}");
        }
    }

    /// What the pane of this name is started with, for its agent to find the bridge by.
    /// Without it the pane starts all the same, and its bar says so.
    pub fn enter(&mut self, tag: &Arc<str>) -> Vec<(String, String)> {
        let Some(bridge) = &self.bridge else {
            let why = "Overterm's server for agents didn't start.";
            self.without.insert(tag.clone(), why.into());
            return Vec::new();
        };
        // Somebody is there from the first call on.
        let who = Who { tab: "Terminal".into(), ..Who::default() };
        self.known.panes().insert(tag.clone(), Pane { who, ..Pane::default() });
        match bridge.enter(tag, PaneOptions::default()) {
            Ok(given) => {
                let given = given.iter().map(|(name, it)| (name.to_owned(), it.to_owned()));
                let given: Vec<_> = given.collect();
                self.found.insert(tag.clone(), Found::of(&given));
                given
            }
            Err(error) => {
                eprintln!("overterm: no tools for the agent of a pane: {error}");
                self.without.insert(tag.clone(), error.to_string().into());
                Vec::new()
            }
        }
    }

    /// The terminal that has this name, until it is gone.
    pub fn runs(&mut self, pane: &Entity<TerminalPane>, tag: Arc<str>, cx: &mut Context<Self>) {
        let id = pane.entity_id();
        self.names.insert(id, tag.clone());
        if self.proposed.contains(&id)
            && let Some(pane) = self.known.panes().get_mut(&tag)
        {
            pane.is_proposed = true;
        }
        self.terminals.insert(tag.clone(), pane.downgrade());
        let gone = cx.observe_release(pane, move |this, _, _| {
            this.names.remove(&id);
            this.leave(&tag);
        });
        gone.detach();
    }

    /// The pane is gone, or never came to be.
    pub fn leave(&mut self, tag: &Arc<str>) {
        if let Some(bridge) = &self.bridge {
            bridge.leave(tag);
        }
        self.known.panes().remove(tag);
        self.known.proposals.forget(tag);
        self.terminals.remove(tag);
        self.without.remove(tag);
        self.shown.remove(tag);
        self.found.remove(tag);
        self.closed.retain(|it| it != tag);
    }

    /// Asked while a window is drawn, so it only reads what is here.
    pub fn says_of(&self, pane: &Entity<TerminalPane>) -> Says {
        let started = self.says_of_start(pane.entity_id());
        let Some(tag) = self.names.get(&pane.entity_id()) else {
            return Says { bar: started, card: None };
        };
        let why = self.without.get(tag);
        let line = self.known.panes().get(tag).and_then(|it| it.line.clone());
        let without = why.map(|why| Word {
            word: "No tools".into(),
            says: format!("The agent in this pane has none of Overterm's tools: {why}").into(),
            is: WordIs::Quiet,
        });
        Says {
            bar: started.into_iter().chain(without).chain(self.says_of_proposals(tag)).collect(),
            // Masked, and with every character in sight, by `Line`.
            card: line.map(|it| it.shown(Instant::now()).into()),
        }
    }

    /// A window opened.
    pub fn follow(&mut self, workspace: &Entity<Workspace>, cx: &mut Context<Self>) {
        cx.observe(workspace, |this, _, cx| this.changed(cx)).detach();
        self.changed(cx);
    }

    /// An agent asks or says something, or its question is over.
    fn hears(&mut self, cx: &mut Context<Self>) {
        for (tag, event) in self.known.takes_heard() {
            if let Some(pane) = self.terminals.get(&tag).and_then(WeakEntity::upgrade) {
                self.prompts.update(cx, |it, cx| it.hears(&pane, event, cx));
            }
        }
        self.look(cx);
        for window in windows(cx) {
            let _ = window.update(cx, |_, _, cx| cx.notify());
        }
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.prompts.update(cx, |it, cx| it.soon(cx));
        if std::mem::replace(&mut self.is_due, true) {
            return;
        }
        // Not yet: the window that changed can't be read before it is done.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.look(cx));
        });
    }

    /// Writes down who is where, and lays each pane's oldest question over it.
    fn look(&mut self, cx: &mut Context<Self>) {
        self.is_due = false;
        let is_read = {
            let set = self.known.set();
            set.computer.activity || set.computer.disk || set.proposing.is_on
        };
        if is_read {
            self.panes.update(cx, Panes::tell);
        }
        let mut places = HashMap::new();
        let mut closed = Vec::new();
        for window in windows(cx) {
            let Ok(workspace) = window.read(cx) else { continue };
            let (theme, tabs) = (*workspace.theme(), workspace.tabs());
            for (id, terminal) in workspace.terminals() {
                let Some(tag) = self.names.get(&terminal.entity_id()) else { continue };
                let going = tabs.closing().iter().map(|it| &it.tab).find(|it| it.id == id);
                let Some(tab) = tabs.get(id).or(going) else { continue };
                if going.is_some() {
                    closed.push(tag.clone());
                }
                let called = workspace.called(id, cx);
                let runs = called.iter().find(|(it, _)| it == terminal).map(|it| it.1.as_str());
                let agent = Agent::ALL.iter().map(|it| it.name()).find(|it| Some(*it) == runs);
                let folder = tab.directory.as_ref().and_then(|it| it.file_name());
                let directory = workspace.folder_of(terminal).map(ToOwned::to_owned);
                let is_isolated = self.is_in_its_sandbox(terminal.entity_id());
                if let Some(pane) = self.known.panes().get_mut(tag) {
                    pane.who = Who {
                        tab: overterm_masking::scrub(tab.title()).into_owned(),
                        checkout: folder.map(|it| it.to_string_lossy().into_owned()),
                        agent: agent.map(str::to_owned),
                    };
                    (pane.directory, pane.is_isolated) = (directory, is_isolated);
                }
                if let Some(pane) = workspace.pane_of(terminal) {
                    places.insert(tag.clone(), (pane, theme));
                }
            }
        }
        if let Some(bridge) = &self.bridge {
            let before = std::mem::replace(&mut self.closed, closed);
            for tag in self.closed.iter().filter(|it| !before.contains(it)) {
                bridge.tab_closed(tag);
            }
            for tag in before.iter().filter(|it| !self.closed.contains(it)) {
                bridge.tab_is_back(tag);
            }
        }
        self.show(&places, cx);
    }

    fn show(&mut self, places: &HashMap<Arc<str>, (PaneId, ChromeTheme)>, cx: &mut Context<Self>) {
        let mut waiting: HashMap<Arc<str>, (Request, usize)> = HashMap::new();
        for request in self.bridge.as_ref().map(|it| it.questions()).unwrap_or_default() {
            let first = waiting.entry(request.pane.as_str().into());
            first.and_modify(|(_, behind)| *behind += 1).or_insert((request, 0));
        }
        // Answered, given up, or its time is over.
        let is_over = |tag: &Arc<str>, it: &mut Shown| {
            waiting.get(tag).is_none_or(|(request, _)| request.id != it.question)
        };
        let over: Vec<_> = self.shown.extract_if(is_over).collect();
        for (_, shown) in over {
            if let Some(window) = window_of(shown.pane, cx) {
                let _ = window.update(cx, |it, window, cx| it.hide_over(shown.pane, window, cx));
            }
        }
        for (tag, (request, behind)) in waiting {
            let Some((pane, theme)) = places.get(&tag).copied() else { continue };
            let look = Look { theme, letters: overterm_fonts::TEXT.into(), behind };
            if let Some(shown) = self.shown.get(&tag) {
                shown.card.update(cx, |card, cx| card.set_look(look, cx));
                continue;
            }
            self.lay(tag, pane, request, look, cx);
        }
    }

    /// A new question over its pane.
    fn lay(
        &mut self,
        tag: Arc<str>,
        pane: PaneId,
        request: Request,
        look: Look,
        cx: &mut Context<Self>,
    ) {
        let (question, title) = (request.id, request.question.title.clone());
        let card = cx.new(|cx| Card::new(request, look, cx));
        let heard = cx.subscribe(&card, move |this, card, event, cx| match event {
            CardEvent::Pressed(reply) => this.answers(question, reply, &card, cx),
            CardEvent::Left => goes_back(pane, cx),
        });
        let view = card.clone().into();
        let laid = window_of(pane, cx).and_then(|window| {
            window.update(cx, |it, window, cx| it.show_over(pane, view, window, cx)).ok()
        });
        if laid != Some(true) {
            return;
        }
        // For a person who looks elsewhere: the tab is marked as by a program's own word,
        // and he is told. Where he sees the card there is no mark.
        if let Some(terminal) = self.terminals.get(&tag).and_then(WeakEntity::upgrade) {
            let said = Event::Notification { title: String::new(), body: title };
            terminal.update(cx, |_, cx| cx.emit(PaneEvent::Said(said)));
        }
        self.shown.insert(tag, Shown { question, pane, card, _heard: heard });
    }

    fn answers(&mut self, question: u64, reply: &Reply, card: &Entity<Card>, cx: &mut App) {
        let Some(bridge) = &self.bridge else { return };
        // The bridge says that the question is over, and the card goes with it.
        if let Err(why) = bridge.answer(question, reply) {
            card.update(cx, |card, cx| card.refused(why, cx));
        }
    }

    /// The app ends: whoever still asks hears that nothing was done.
    pub fn quits(&mut self) {
        self.bridge = None;
        if let Some(folder) = self.folder.take() {
            let _ = std::fs::remove_dir_all(folder);
        }
    }
}

/// The keyboard was in a card's field: back to the pane, if that is still in front.
fn goes_back(pane: PaneId, cx: &mut App) {
    cx.defer(move |cx| {
        let Some(window) = window_of(pane, cx) else { return };
        let _ = window.update(cx, |it: &mut Workspace, window: &mut Window, cx| {
            let tab = it.tabs().of_pane(pane).map(|it| it.id);
            if let Some(tab) = tab.filter(|tab| it.tabs().selected_id() == Some(*tab)) {
                it.go_to(tab, window, cx);
            }
        });
    });
}

/// This run's own folder for the panes' config files. Those of runs that have ended go.
fn own_folder(platform: &Platform) -> std::io::Result<PathBuf> {
    let all = platform.folders().make(Folder::Support)?.join(CONFIGS);
    for entry in std::fs::read_dir(&all).into_iter().flatten().flatten() {
        let run = entry.file_name().to_str().and_then(|name| name.parse::<ProcessId>().ok());
        if run.is_some_and(|run| !run.is_running()) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
    let folder = all.join(ProcessId::current().to_string());
    std::fs::create_dir_all(&folder)?;
    Ok(folder)
}

// With shells in the tabs, which on Windows take their time.
#[cfg(all(test, unix))]
pub(crate) mod tests;
