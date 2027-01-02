//! Agents in a Linux container of their worktree (`overterm-agent-container`): which engine
//! makes them, the line that brings an agent or a task's setup into one, and when one rests
//! or goes.
//!
//! One that was to be in a container and can't be isn't started, as with any isolation
//! ([`starts`](super::starts)): the person reads why, and may start it outside.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};
use std::time::Duration;

use gpui::{App, Context, Entity, EntityId, Task, Window};
use overterm_agent_container::inside::{self, Way};
use overterm_agent_container::network::{WAY, of_way, way};
use overterm_agent_container::offer::{self, Docker};
use overterm_agent_container::running::{Around, Ask, Desk, NO_IMAGE, SILENT, mind};
use overterm_agent_container::store::owner;
use overterm_agent_container::{Checkout, Error, Network, Store, image};
use overterm_agents::denials::Denials;
use overterm_agents::isolation::NotIsolated;
use overterm_agents::start::{Tools, words};
use overterm_bridge::{Bridge, Container, PaneOptions};
use overterm_command_line::typed::Shell;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::Engine;
use overterm_docker::engines::EngineGuard;
use overterm_docker::runtime::Runtime;
use overterm_docker_page::{Place, Wishes};
use overterm_field::here;
use overterm_git::program::Git;
use overterm_net::Net;
use overterm_platform::process::Cancel;
use overterm_platform::{Folder, is_deleted, kept};
use overterm_terminal::{Launch, TerminalPane};
use overterm_window::Workspace;

use super::starts::Wanted;
use super::{Agents, walls};
use crate::host::told_in;
use crate::settings::Settings;
use crate::tasks::{Reserved, say_of};

/// An agent's container is left running for so long once nobody is in it: a tab that is
/// closed may come back, and another may be opened.
const GRACE: Duration = Duration::from_secs(10);
/// As the app starts, the tabs of the last time go back into theirs first.
const SETTLED: Duration = Duration::from_secs(60);

/// How a file calls the way that an agent is held, by what a task says of it. None: it isn't.
pub fn way_of(is_isolated: bool, container: Option<&str>) -> Option<String> {
    match container {
        Some("") => Some(WAY.to_owned()),
        Some(network) => Some(way(Network::of(network))),
        None => is_isolated.then(|| super::starts::SANDBOX.to_owned()),
    }
}

/// What the settings say of them.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Set {
    docker: Wishes,
    allowed: Vec<String>,
    network: Network,
}

impl Set {
    pub(super) fn of(settings: &Settings) -> Self {
        let network = settings.value("agents.containerNetwork");
        let allowed = settings.value("agents.containerAllowedHosts");
        Self {
            docker: settings.docker(),
            allowed: allowed.and_then(|it| it.as_list().map(<[_]>::to_vec)).unwrap_or_default(),
            // One that can't be read is the narrowest.
            network: Network::of(network.as_ref().and_then(|it| it.as_str()).unwrap_or_default()),
        }
    }
}

/// What an agent is started with there.
pub(super) struct Inside<'a> {
    pub wanted: &'a Wanted,
    pub mode: Option<&'a str>,
    /// The person's own, from the settings.
    pub arguments: &'a str,
    pub denials: Denials,
}

/// The pane that one is started in.
#[derive(Clone)]
pub(super) struct Its {
    pub pane: EntityId,
    /// None: it has no tools.
    pub tag: Option<Arc<str>>,
    pub bridge: Weak<Bridge>,
}

/// What is known of them, once for the app. Its functions block, but where it is said.
pub(super) struct Containers {
    place: Option<Place>,
    reserved: Reserved,
    git: Option<Git>,
    store: Store,
    owner: String,
    net: OnceLock<Option<Net>>,
    /// The worktree whose container each pane is in, or is on its way to.
    used: Mutex<HashMap<EntityId, String>>,
    /// Worktrees that were made where there was one before: its container isn't theirs.
    anew: Mutex<HashSet<PathBuf>>,
}

impl Containers {
    /// Reads one small file, which blocks: git here is to mind their worktrees before anybody
    /// asks it anything.
    pub(super) fn new(launch: &Launch, place: Option<Place>, reserved: &Reserved) -> Self {
        let support = launch.platform.folders().path(Folder::Support);
        let store = Store::new(support);
        if let Err(error) = mind(&store) {
            eprintln!("overterm: the agents' containers can't be read: {error}");
        }
        Self {
            place,
            reserved: reserved.clone(),
            git: Git::new(&launch.processes, &launch.platform.environment()),
            owner: owner(support),
            store,
            net: OnceLock::new(),
            used: Mutex::default(),
            anew: Mutex::default(),
        }
    }

    fn used(&self) -> MutexGuard<'_, HashMap<EntityId, String>> {
        self.used.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn anew(&self) -> MutexGuard<'_, HashSet<PathBuf>> {
        self.anew.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn endpoint(&self, set: &Set) -> Result<Endpoint, Docker> {
        if !set.docker.is_on {
            return Err(Docker::Off);
        }
        self.place.as_ref().and_then(|it| it.endpoint(&set.docker)).ok_or(Docker::Silent)
    }

    fn desk(&self, set: &Set) -> Result<Desk, Docker> {
        let endpoint = self.endpoint(set)?;
        let net = self.net.get_or_init(|| Net::new().ok()).as_ref().ok_or(Docker::Silent)?;
        // As Docker's page has it: one that is read-only refuses every write, whoever asks.
        let guard = EngineGuard::new(&endpoint, Runtime::of(&endpoint, None), &set.docker.engines);
        let refused = guard.read_only_reason();
        let engine = Engine::new(net, endpoint);
        engine.set_write_refusal(refused);
        Ok(Desk {
            engine,
            store: self.store.clone(),
            owner: self.owner.clone(),
            home: self.place.iter().map(|it| it.home.to_string_lossy()).collect(),
            system: walls::SYSTEM,
        })
    }

    /// What Docker says to one being made.
    fn looks(&self, set: &Set) -> Docker {
        match self.desk(set) {
            Ok(desk) => desk.docker(),
            Err(why) => why,
        }
    }

    fn around(&self, set: &Set, bridge: Option<u16>) -> Around {
        Around { allowed: set.allowed.clone(), bridge }
    }

    /// The container of the folder's worktree, running, and the line that brings `line`'s into
    /// it, for a `shell` here. `word` is the file's for the way.
    fn enters(
        &self,
        place: (&str, &Path),
        set: &Set,
        shell: Shell,
        its: &Its,
        line: impl FnOnce(Option<Tools>) -> Result<String, Error>,
    ) -> Result<(String, Network), Error> {
        let entered = self.opens(place, set, shell, its, line);
        if entered.is_err() {
            // It keeps none awake.
            self.used().remove(&its.pane);
        }
        entered
    }

    fn opens(
        &self,
        (word, folder): (&str, &Path),
        set: &Set,
        shell: Shell,
        its: &Its,
        line: impl FnOnce(Option<Tools>) -> Result<String, Error>,
    ) -> Result<(String, Network), Error> {
        let desk = self.desk(set).map_err(|why| match why {
            Docker::Off => Error::new("Docker is off in Settings ▸ Docker."),
            _ => Error::new(SILENT),
        })?;
        if let Some(why) = offer::refusal(desk.system) {
            return Err(Error::new(why));
        }
        let git = self.git.as_ref().ok_or_else(|| Error::new("There is no git here."))?;
        let worktree = Checkout::read(git, folder)?.worktree;
        // Before it is woken: nobody puts it to rest from now on.
        self.used().insert(its.pane, worktree.clone());
        let top = PathBuf::from(&worktree);
        if self.anew().contains(&top) {
            desk.remove(&top)?;
            self.anew().remove(&top);
        }
        let network = match of_way(word).flatten() {
            Some(network) => network,
            // A saved layout doesn't say which: the one that it has, else the settings'.
            None => desk.store.of(&worktree)?.map_or(set.network, |it| it.network()),
        };
        let branch = git.run(&top, &["branch", "--show-current"], &Cancel::new());
        let branch = branch.map(|it| it.text.trim().to_owned()).unwrap_or_default();
        let folder_name = || top.file_name().map(|it| it.to_string_lossy().into_owned());
        let task = if branch.is_empty() { folder_name().unwrap_or_default() } else { branch };
        let block = self.reserved.around(&top);
        let bridge = its.bridge.upgrade().filter(|_| its.tag.is_some());
        let port = bridge.as_ref().and_then(|it| it.port());
        let ask = Ask {
            folder: &top,
            network,
            task: &task,
            ports: block.iter().flat_map(|it| it.ports.clone()).collect(),
        };
        let record = desk.open(git, &ask, &self.around(set, port))?;

        let mut variables = block.map(|it| it.environment()).unwrap_or_default();
        let mut named = Vec::new();
        let mut config = None;
        if let (Some(bridge), Some(tag)) = (bridge, &its.tag) {
            // From now on the pane's key is one that a container knows: it opens only what is
            // for those, for as long as the pane is there.
            let (host, port) = network.bridge();
            let container = Some(Container { host: host.to_owned(), port });
            let given = bridge.enter(tag, PaneOptions { container });
            let given = given.map_err(|why| Error::new(why.to_string()))?;
            if let (Some(file), Some(address), Some(folder)) =
                (given.config(), given.get(ADDRESS), desk.store.tools(&record.name))
            {
                kept::write(&folder.join(format!("{tag}.json")), file.to_string().as_bytes())?;
                variables.push((ADDRESS.to_owned(), address.to_owned()));
                config = Some((address.to_owned(), inside::config(tag)));
                named.push(inside::KEY);
            }
        }
        let tools = config.as_ref().map(|(address, config)| Tools { address, config });
        let line = line(tools)?;
        // Where the shell is, if that is a folder of the worktree's.
        let real = folder.canonicalize().ok().filter(|it| it.starts_with(&top)).unwrap_or(top);
        let variables: Vec<(&str, &str)> =
            variables.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
        let entered = Way {
            engine: &desk.engine.endpoint().host(),
            container: &record.name,
            folder: &real.to_string_lossy(),
            variables: &variables,
            named: &named,
        };
        let line = inside::enters(shell, &entered, &line);
        let line = line.ok_or_else(|| Error::new("Its line can’t be typed into this shell."))?;
        Ok((line, network))
    }

    /// The line that starts an agent in the container of the folder's worktree.
    pub(super) fn starts(
        &self,
        place: (&str, &Path),
        set: &Set,
        shell: Shell,
        its: &Its,
        with: Inside,
    ) -> Result<(String, Network), NotIsolated> {
        let agent = with.wanted.agent;
        // Each by itself: a quote that one leaves open isn't closed by the other.
        for his in [with.arguments, &with.wanted.arguments] {
            words(his, false, |_| None).map_err(|why| NotIsolated {
                why: format!("its arguments can’t be read: {why}"),
                help: None,
            })?;
        }
        let Inside { wanted, mode, arguments, denials } = with;
        let arguments = format!("{arguments} {}", wanted.arguments);
        let entered = match offer::is_in_image(agent) {
            true => self.enters(place, set, shell, its, |tools| {
                let conversation = wanted.conversation.clone();
                let arguments = arguments.trim();
                inside::agent(
                    agent,
                    inside::Wanted { conversation, mode, arguments, tools, denials },
                )
            }),
            false => Err(Error(format!("{} isn’t in the container’s image.", agent.name()))),
        };
        entered.map_err(|why| not_isolated(&why))
    }

    /// Puts those to rest that no pane is in.
    fn rests(&self, set: &Set) {
        let is_any = self.store.all().is_ok_and(|it| !it.is_empty());
        let Some(desk) = is_any.then(|| self.desk(set).ok()).flatten() else { return };
        let is_used = |worktree: &str| self.used().values().any(|it| it == worktree);
        if let Err(why) = desk.rest(|it| is_used(&it.worktree)) {
            eprintln!("overterm: an agent's container wasn't stopped: {why}");
        }
    }
}

/// The pane's address of Overterm's server, as the bridge names it.
const ADDRESS: &str = "OVERTERM_MCP_URL";

fn not_isolated(why: &Error) -> NotIsolated {
    // What shows it ends the sentence itself.
    NotIsolated { why: why.0.trim_end_matches('.').to_owned(), help: None }
}

/// Whether only the image is missing, which the person can have built.
pub(super) fn lacks_image(why: &NotIsolated) -> bool {
    *why == not_isolated(&Error::new(NO_IMAGE))
}

impl Agents {
    fn containers(&self) -> &Arc<Containers> {
        &self.starts.containers
    }

    pub(super) fn container_set(&self, cx: &App) -> Set {
        Set::of(self.settings.read(cx))
    }

    pub(super) fn its(&self, pane: EntityId) -> Its {
        Its { pane, tag: self.names.get(&pane).cloned(), bridge: self.bridge() }
    }

    /// What New Task's sheet goes by. `is_mac_project`: of its repository.
    pub fn containers_for_tasks(
        &self,
        cx: &App,
    ) -> impl FnOnce(bool) -> overterm_tasks_view::Containers + Send + use<> {
        let (containers, set) = (self.containers().clone(), self.container_set(cx));
        move |is_mac_project| overterm_tasks_view::Containers {
            system: walls::SYSTEM,
            is_mac_project,
            network: set.network,
            looks: Arc::new(move || containers.looks(&set)),
        }
    }

    /// A worktree was made: a container that one of its path had before isn't its.
    pub fn is_anew(&self, worktree: PathBuf, cx: &App) -> Task<()> {
        let containers = self.containers().clone();
        cx.background_executor().spawn(async move {
            // What can't be read is asked again as one is opened.
            if let Ok(Some(record)) = containers.store.at(&worktree) {
                containers.anew().insert(record.worktree.into());
            }
        })
    }

    /// The line that runs a command in the container of a new task, before its agent starts
    /// there. Why there is none, for the person.
    pub fn in_its_container(
        &mut self,
        pane: &Entity<TerminalPane>,
        (network, worktree): (&str, PathBuf),
        shell: &str,
        command: String,
        cx: &mut Context<Self>,
    ) -> Task<Result<String, String>> {
        self.follows_container(pane, cx);
        let (containers, set) = (self.containers().clone(), self.container_set(cx));
        let (its, word) = (self.its(pane.entity_id()), way(Network::of(network)));
        // It has no tools: they are the agent's.
        let its = Its { tag: None, ..its };
        let shell = Shell::named(shell).ok_or_else(|| format!("{shell} isn’t known here"));
        cx.background_executor().spawn(async move {
            let entered =
                containers.enters((&word, &worktree), &set, shell?, &its, |_| Ok(command));
            entered.map(|it| it.0).map_err(|why| not_isolated(&why).why)
        })
    }

    /// With the pane its place in a container goes, and with the last one it rests.
    pub(super) fn follows_container(
        &mut self,
        pane: &Entity<TerminalPane>,
        cx: &mut Context<Self>,
    ) {
        let id = pane.entity_id();
        cx.observe_release(pane, move |this, _, cx| {
            this.containers().used().remove(&id);
            this.rests_after(GRACE, cx);
        })
        .detach();
    }

    fn rests_after(&self, grace: Duration, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(grace).await;
            let rests = this.read_with(cx, |this, cx| {
                let (containers, set) = (this.containers().clone(), this.container_set(cx));
                cx.background_executor().spawn(async move { containers.rests(&set) })
            });
            if let Ok(rests) = rests {
                rests.await;
            }
        })
        .detach();
    }

    /// As the app starts: what it made and nobody wants goes, and what nobody is in rests.
    /// Where it never made one, nothing is asked.
    pub(super) fn sweeps(&self, cx: &mut Context<Self>) {
        let (containers, set) = (self.containers().clone(), self.container_set(cx));
        cx.background_executor()
            .spawn(async move {
                if !containers.store.folder().exists() {
                    return;
                }
                let Ok(desk) = containers.desk(&set) else { return };
                // Said where somebody looks for it, and tried again the next time.
                if let Err(why) = desk.sweep(|it| is_deleted(Path::new(it))) {
                    eprintln!("overterm: the agents' containers weren't swept: {why}");
                }
            })
            .detach();
        self.rests_after(SETTLED, cx);
    }

    /// The person allows other hosts: every egress is told.
    pub(super) fn tells_egresses(&self, cx: &App) {
        let (containers, set) = (self.containers().clone(), self.container_set(cx));
        let port = self.bridge.as_ref().and_then(|it| it.port());
        cx.background_executor()
            .spawn(async move {
                if !containers.store.folder().exists() {
                    return;
                }
                let Ok(desk) = containers.desk(&set) else { return };
                if let Err(why) = desk.tell_all(&containers.around(&set, port)) {
                    eprintln!("overterm: a container's allowed hosts weren't told: {why}");
                }
            })
            .detach();
    }

    /// A worktree is about to be removed, and then gone: its container is stopped first, so
    /// that nothing in there writes any more, and goes once the worktree did. Each says why
    /// it couldn't.
    pub fn ends_container(&self, worktree: PathBuf, cx: &App) -> Ends {
        Ends { containers: self.containers().clone(), set: self.container_set(cx), worktree }
    }

    /// What builds the image.
    pub fn images(&self, cx: &App) -> Images {
        let (containers, set) = (self.containers().clone(), self.container_set(cx));
        Images { containers, set, home: self.starts.home.clone() }
    }
}

/// The containers' image, built where the person sees it.
pub struct Images {
    containers: Arc<Containers>,
    set: Set,
    home: PathBuf,
}

impl Images {
    /// In a terminal of its own, as he asked for it: it downloads a Linux, its packages and
    /// both agents.
    pub fn builds(self, window: &mut Window, cx: &mut Context<Workspace>) {
        let Self { containers, set, home } = self;
        let written = {
            let containers = containers.clone();
            cx.background_executor().spawn(async move { image::write(&containers.store) })
        };
        cx.spawn_in(window, async move |this, cx| {
            let why = written.await.err().map(|it| it.to_string());
            let engine = containers.endpoint(&set).map(|it| it.host());
            here::update(&this, cx, |it, window, cx| {
                let not = "The containers’ image isn’t built".to_owned();
                let engine = match (why, engine) {
                    (None, Ok(engine)) => engine,
                    (why, _) => {
                        let why = why.unwrap_or_else(|| SILENT.to_owned());
                        return say_of("Agents", it, format!("{not}: {why}"), window, cx);
                    }
                };
                let line = move |shell: &str| {
                    image::builds(&containers.store, &engine, Shell::named(shell)?)
                };
                told_in(it, home, (not, line, true), window, cx);
            });
        })
        .detach();
    }
}

/// A worktree's container, as the worktree goes. Both block.
pub struct Ends {
    containers: Arc<Containers>,
    set: Set,
    worktree: PathBuf,
}

impl Ends {
    /// Where the engine doesn't answer nothing of it runs that could write there.
    pub fn stops(&self) -> Result<(), String> {
        let found = self.containers.store.at(&self.worktree).map_err(|why| why.to_string())?;
        let (Some(record), Ok(desk)) = (found, self.containers.desk(&self.set)) else {
            return Ok(());
        };
        match desk.docker() {
            Docker::Silent => Ok(()),
            _ => desk.stop(&record).map_err(|why| format!("Its container wasn’t stopped: {why}")),
        }
    }

    /// One that can't go now goes as the app starts again: its record stays.
    pub fn removes(&self) -> Result<(), String> {
        let said = |why: String| {
            format!("Its container is still there, and goes the next time Overterm starts: {why}")
        };
        let found = self.containers.store.at(&self.worktree);
        if found.map_err(|why| said(why.to_string()))?.is_none() {
            return Ok(());
        }
        let desk = self.containers.desk(&self.set).map_err(|_| said(SILENT.to_owned()))?;
        desk.remove(&self.worktree).map_err(|why| said(why.to_string()))
    }
}
