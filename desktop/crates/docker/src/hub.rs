//! Docker for the whole app: one model of the engine, one reader of what the
//! containers use and one log of their events, whatever window shows them.
//! The model's threads say what changed; here it is heard on the interface's
//! thread, and the pages read it from the last [`Snapshot`].
//!
//! Nothing is asked of the engine before a page is on screen: the model starts
//! at the first page shown and keeps only its event stream once the last one
//! goes ([`DockerModel::hide`]). The use is read only while a page on screen
//! shows Containers.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{App, AppContext as _, Context, Entity, EntityId, Task};
use jiff::Timestamp;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engines::{EngineGuard, EngineSettings};
use overterm_docker::events::EventLog;
use overterm_docker::image_updates::Updates;
use overterm_docker::model::{Change, DockerModel, Options, Resource, Snapshot};
use overterm_docker::scans::Scans;
use overterm_docker::stats::Usage;
use overterm_docker::usage::UsageMonitor;
use overterm_net::Net;
use overterm_platform::process::{Cancel, Environment, Processes};

/// Changes that come at once are drawn at once: no more often than this.
const APART: Duration = Duration::from_millis(100);

/// What the person set for Docker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wishes {
    /// Off: no engine is asked anything.
    pub is_on: bool,
    /// Empty: the one the terminal's `docker` reaches.
    pub endpoint: String,
    /// Empty: the one `docker` uses now.
    pub context: String,
    /// The rail's panel lists what runs outside the checkout too.
    pub show_all: bool,
    /// Each engine's own settings (`docker.engines`), by its context's name
    /// or its host: production, read-only, agents' writes.
    pub engines: BTreeMap<String, EngineSettings>,
}

impl Wishes {
    /// The same engine either way: nothing to connect to again.
    fn reaches_as(&self, other: &Self) -> bool {
        (self.is_on, &self.endpoint, &self.context)
            == (other.is_on, &other.endpoint, &other.context)
    }
}

impl Default for Wishes {
    fn default() -> Self {
        Self {
            is_on: true,
            endpoint: String::new(),
            context: String::new(),
            show_all: true,
            engines: BTreeMap::new(),
        }
    }
}

/// How a remote engine's socket is forwarded here by the system's ssh.
#[derive(Clone)]
pub struct SshPlace {
    /// Where the near ends are: this person's alone.
    pub folder: PathBuf,
    /// A near end's name from its host's key: the app's says its run, so what
    /// a crashed run left is known (`overterm_activity::origin::docker_socket`).
    pub name: Arc<dyn Fn(&str) -> String + Send + Sync>,
}

/// Where the engine is looked for.
#[derive(Clone)]
pub struct Place {
    pub environment: Environment,
    pub home: PathBuf,
    /// A test's or a scenario's run: no engine but `OVERTERM_DOCKER_HOST`'s,
    /// no `docker` but `OVERTERM_DOCKER_CLI`'s.
    pub is_isolated: bool,
    /// What starts `docker` when the page asks it something: Scout,
    /// buildx.
    pub processes: Processes,
    /// Overterm's own folder: the stacks' overrides go in `Compose/Ports`.
    pub support: PathBuf,
    /// None: an `ssh://` engine isn't reached (a test's run).
    pub ssh: Option<SshPlace>,
}

impl Place {
    /// The engine these wishes lead to here; None while Docker is off, or a
    /// run must not reach the person's.
    pub fn endpoint(&self, wishes: &Wishes) -> Option<Endpoint> {
        if !wishes.is_on {
            return None;
        }
        let said = |name: &str| {
            let value = self.environment.get(name)?.to_str()?.trim();
            (!value.is_empty()).then(|| value.to_owned())
        };
        if self.is_isolated {
            let host = said("OVERTERM_DOCKER_HOST")?;
            let address = Endpoint::address_of(&host);
            return Some(Endpoint {
                address,
                context: None,
                source: "OVERTERM_DOCKER_HOST".into(),
            });
        }
        let folder = said("DOCKER_CONFIG").map_or_else(|| self.home.join(".docker"), PathBuf::from);
        let (endpoint, context) = (wishes.endpoint.trim(), wishes.context.trim());
        if !endpoint.is_empty() {
            let (address, source) = (Endpoint::address_of(endpoint), "docker.endpoint".to_owned());
            return Some(Endpoint { address, context: None, source });
        }
        let chosen = Some(context).filter(|it| !it.is_empty());
        let chosen = chosen.and_then(|it| Endpoint::chosen(it, &folder));
        Some(chosen.unwrap_or_else(|| {
            let names = ["DOCKER_HOST", "DOCKER_CONTEXT"];
            let said: BTreeMap<String, String> =
                names.iter().filter_map(|it| Some(((*it).to_owned(), said(it)?))).collect();
            Endpoint::current(&said, &folder)
        }))
    }
}

enum Heard {
    Model(Change),
    Usage,
}

/// The model and what follows it, made at the first page shown.
struct Live {
    model: DockerModel,
    usage: UsageMonitor,
    _hears: Task<()>,
}

type Make = Box<dyn FnOnce() -> std::io::Result<(DockerModel, UsageMonitor)>>;

/// The app's Docker.
pub struct Docker {
    live: Option<Live>,
    /// What makes it, until it is made.
    make: Option<Make>,
    /// Why it couldn't be made.
    pub cannot: Option<String>,
    /// What the last change left.
    pub snapshot: Snapshot,
    /// By container id.
    pub usages: HashMap<String, Usage>,
    pub events: EventLog,
    /// The engine the events are of.
    events_of: Option<String>,
    /// The pages on screen.
    shown: HashSet<EntityId>,
    /// Pages of others that want to know what runs on this computer, and whether what
    /// it uses too. Those for which an engine is shown are in `shown` as well.
    pub(crate) here: HashMap<EntityId, bool>,
    /// Those of them that show Containers.
    reading_use: HashSet<EntityId>,
    /// What each page's section lists besides containers.
    wanted: HashMap<EntityId, Resource>,
    /// What leads to the engine, as the settings say now.
    wishes: Arc<Mutex<Wishes>>,
    place: Option<Place>,
    /// What Scout found in the images the person scanned, by image ID.
    pub scans: Scans,
    /// The scans running, each stopped by its own.
    pub(crate) scanning: HashMap<String, Cancel>,
    /// What the registries said of each tag, when asked.
    pub updates: Updates,
    /// The check running.
    pub(crate) checking: Option<Cancel>,
    /// What the last check said, until another.
    pub checked: Option<String>,
    /// A test's `docker`, in place of the person's.
    pub(crate) stand_in: Option<(PathBuf, Processes)>,
    /// The stacks on ports of their own, read at first use.
    pub(crate) ports: Option<overterm_docker::port_store::PortStore>,
    /// A test's folder for them.
    pub(crate) ports_folder: Option<PathBuf>,
    /// `docker compose version --short`, once it answered.
    pub compose_version: Option<String>,
    /// A test's Apple `container`, in place of any the computer has.
    pub apple_stand_in: Option<(PathBuf, Processes)>,
    /// The stops someone asked for lately, from the events: their exits are
    /// no failure.
    pub stops: overterm_docker::elsewhere::StopsAsked,
    /// The model, once made, as the agents' calls reach it from their threads.
    pub for_agents: Arc<Mutex<Option<DockerModel>>>,
    /// Shown for an agent's calls, until a while after the last.
    pub(crate) agent_hold: Option<Task<()>>,
}

impl Docker {
    /// The engine the settings lead to, found from `place`. Nothing is made —
    /// no network, no thread — before a page shows it.
    pub fn new(wishes: Wishes, place: Place, cx: &mut App) -> Entity<Self> {
        let shared = Arc::new(Mutex::new(wishes));
        let (theirs, found) = (shared.clone(), place.clone());
        let (refusing, forwarding) = (shared.clone(), place.clone());
        let make: Make = Box::new(move || {
            let resolve = Arc::new(move || {
                let wishes = theirs.lock().unwrap_or_else(PoisonError::into_inner).clone();
                found.endpoint(&wishes)
            });
            let mut options = Options::new(Net::new()?, resolve);
            // A read-only engine refuses every write, whoever asks.
            options.write_refusal = Arc::new(move |endpoint| {
                let wishes = refusing.lock().unwrap_or_else(PoisonError::into_inner);
                let runtime = overterm_docker::runtime::Runtime::of(endpoint, None);
                EngineGuard::new(endpoint, runtime, &wishes.engines).read_only_reason()
            });
            if let Some(ssh) = forwarding.ssh.clone() {
                let name = ssh.name.clone();
                let ssh = overterm_docker::ssh::Ssh::new(
                    forwarding.environment.clone(),
                    &forwarding.home,
                    &ssh.folder,
                    move |key| name(key),
                );
                let forwards =
                    overterm_docker::ssh::Forwards::new(forwarding.processes.clone(), ssh);
                options.forwards = Some(Arc::new(forwards));
            }
            let model = DockerModel::new(options);
            let usage = UsageMonitor::new(model.clone());
            Ok((model, usage))
        });
        cx.new(|_| {
            let mut this = Self::empty();
            (this.make, this.wishes, this.place) = (Some(make), shared, Some(place));
            this
        })
    }

    /// The person's home folder, where the engine is looked for from.
    pub fn home(&self) -> Option<&std::path::Path> {
        self.place.as_ref().map(|it| it.home.as_path())
    }

    /// Over a model made elsewhere: a test's, on its own engine.
    pub fn over(model: DockerModel, usage: UsageMonitor, cx: &mut Context<Self>) -> Self {
        let mut this = Self::empty();
        *this.for_agents.lock().unwrap_or_else(PoisonError::into_inner) = Some(model.clone());
        this.live = Some(Self::follow(model, usage, cx));
        this
    }

    fn empty() -> Self {
        Self {
            live: None,
            make: None,
            cannot: None,
            snapshot: Snapshot::default(),
            usages: HashMap::new(),
            events: EventLog::new(),
            events_of: None,
            shown: HashSet::new(),
            here: HashMap::new(),
            reading_use: HashSet::new(),
            wanted: HashMap::new(),
            wishes: Arc::default(),
            place: None,
            scans: Scans::default(),
            scanning: HashMap::new(),
            updates: Updates::default(),
            checking: None,
            checked: None,
            stand_in: None,
            ports: None,
            ports_folder: None,
            compose_version: None,
            apple_stand_in: None,
            stops: overterm_docker::elsewhere::StopsAsked::default(),
            for_agents: Arc::default(),
            agent_hold: None,
        }
    }

    /// The model's changes, and the use's, heard here.
    fn follow(model: DockerModel, usage: UsageMonitor, cx: &mut Context<Self>) -> Live {
        let (tells, mut told) = mpsc::unbounded::<Heard>();
        let changes = model.subscribe();
        let said = tells.clone();
        std::thread::spawn(move || {
            for change in changes {
                if said.unbounded_send(Heard::Model(change)).is_err() {
                    return;
                }
            }
        });
        let used = usage.subscribe();
        std::thread::spawn(move || {
            for () in used {
                if tells.unbounded_send(Heard::Usage).is_err() {
                    return;
                }
            }
        });
        let _hears = cx.spawn(async move |this, cx| {
            while let Some(first) = told.next().await {
                let mut heard = vec![first];
                cx.background_executor().timer(APART).await;
                while let Ok(more) = told.try_recv() {
                    heard.push(more);
                }
                if this.update(cx, |this, cx| this.heard(heard, cx)).is_err() {
                    return;
                }
            }
        });
        Live { model, usage, _hears }
    }

    /// Made, if it wasn't.
    fn live(&mut self, cx: &mut Context<Self>) -> Option<&Live> {
        if self.live.is_none()
            && let Some(make) = self.make.take()
        {
            match make() {
                Ok((model, usage)) => {
                    *self.for_agents.lock().unwrap_or_else(PoisonError::into_inner) =
                        Some(model.clone());
                    self.live = Some(Self::follow(model, usage, cx));
                    self.forgets_gone_ports(cx);
                }
                Err(error) => self.cannot = Some(format!("Docker can't be reached: {error}")),
            }
        }
        self.live.as_ref()
    }

    /// The model, made if it wasn't.
    pub(crate) fn made(&mut self, cx: &mut Context<Self>) -> Option<&DockerModel> {
        self.live(cx).map(|it| &it.model)
    }

    pub fn model(&self) -> Option<&DockerModel> {
        self.live.as_ref().map(|it| &it.model)
    }

    /// The engine, once connected.
    pub fn engine(&self) -> Option<overterm_docker::engine::Engine> {
        self.model()?.engine()
    }

    /// Where it looks now, as the person set it.
    pub fn set(&mut self, wishes: Wishes, cx: &mut Context<Self>) {
        let mut now = self.wishes.lock().unwrap_or_else(PoisonError::into_inner);
        if *now == wishes {
            return;
        }
        let reconnects = !now.reaches_as(&wishes);
        *now = wishes;
        drop(now);
        if reconnects && let Some(model) = self.model() {
            model.reconnect();
        } else if let Some(model) = self.model() {
            model.update_write_refusal();
        }
        if reconnects {
            self.follow_again(cx);
        }
        cx.notify();
    }

    /// Where the engine is looked for, for who asks again.
    pub fn place(&self) -> Option<&Place> {
        self.place.as_ref()
    }

    fn heard(&mut self, heard: Vec<Heard>, cx: &mut Context<Self>) {
        let now = Timestamp::now();
        let mut changed = false;
        for heard in heard {
            match heard {
                Heard::Model(Change::Event(event)) => {
                    self.stops.note(&event, std::time::SystemTime::now());
                    changed |= self.events.add(&event, now);
                }
                Heard::Model(_) => changed = true,
                Heard::Usage => changed = true,
            }
        }
        if !changed {
            return;
        }
        let Some(live) = &self.live else { return };
        let images_before = std::mem::take(&mut self.snapshot.images);
        self.snapshot = live.model.snapshot();
        self.usages = live.usage.by_container();
        let engine = self.snapshot.endpoint.as_ref().map(Endpoint::identity);
        if engine != self.events_of {
            // Another engine's events say nothing of this one, nor its images.
            self.events.clear();
            self.updates.forget_local();
            self.events_of = engine;
        }
        self.images_changed(&images_before);
        cx.notify();
    }

    /// A page is on screen, or not. The first starts the engine's list and its
    /// slow poll; the last leaves the event stream alone running.
    pub fn show(&mut self, page: EntityId, is_shown: bool, cx: &mut Context<Self>) {
        let was = self.shown.contains(&page);
        if was == is_shown {
            return;
        }
        if is_shown {
            self.shown.insert(page);
            let Some(live) = self.live(cx) else { return cx.notify() };
            live.model.show();
        } else {
            self.shown.remove(&page);
            self.read_use(page, false);
            self.want(page, None);
            let Some(live) = &self.live else { return };
            live.model.hide();
        }
        if let Some(live) = &self.live {
            self.snapshot = live.model.snapshot();
        }
        cx.notify();
    }

    /// A page shows Containers, or doesn't.
    pub fn read_use(&mut self, page: EntityId, is_read: bool) {
        let was = self.reading_use.contains(&page);
        if was == is_read {
            return;
        }
        let Some(live) = &self.live else { return };
        if is_read {
            self.reading_use.insert(page);
            live.usage.want();
        } else {
            self.reading_use.remove(&page);
            live.usage.unwant();
            self.usages = live.usage.by_container();
        }
    }

    /// What a page's section lists besides containers; None for none.
    pub fn want(&mut self, page: EntityId, resource: Option<Resource>) {
        if self.wanted.get(&page) == resource.as_ref() {
            return;
        }
        let Some(live) = &self.live else { return };
        if let Some(before) = self.wanted.remove(&page) {
            live.model.unwant(before);
        }
        if let Some(resource) = resource {
            self.wanted.insert(page, resource);
            live.model.want(resource);
        }
    }

    /// Whether the use is read for anybody now.
    pub fn reads_use(&self) -> bool {
        !self.reading_use.is_empty()
    }

    pub(crate) fn shows(&self, page: EntityId) -> bool {
        self.shown.contains(&page)
    }

    pub fn is_shown(&self) -> bool {
        !self.shown.is_empty()
    }

    /// The engine connected now, as its writes see it; None with none.
    pub fn guard(&self) -> Option<EngineGuard> {
        let endpoint = self.snapshot.endpoint.as_ref()?;
        let wishes = self.wishes.lock().unwrap_or_else(PoisonError::into_inner);
        Some(EngineGuard::new(endpoint, self.snapshot.runtime, &wishes.engines))
    }

    /// What the person set, as threads read it as it changes.
    pub(crate) fn shared_wishes(&self) -> Arc<Mutex<Wishes>> {
        self.wishes.clone()
    }

    /// What the person set for Docker now.
    pub fn wishes(&self) -> Wishes {
        self.wishes.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}
