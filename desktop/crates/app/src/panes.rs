//! The app's terminals by the names that their programs carry. A program that
//! leaves its terminal, or outlives it, is known by them (`overterm-activity`),
//! and what else a pane's programs are given by the app is added here. What a
//! reading of the computer has to know of the app is told from here.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{App, AppContext as _, Context, Entity, EntityId, Subscription, Task, Window};
use jiff::{SignedDuration, Timestamp};
use overterm_activity::agent::Agent;
use overterm_activity::context::{self, Tab, Title, Unknown};
use overterm_activity::origin::{Run, RunKind};
use overterm_activity::pane_set::PaneSet;
use overterm_activity::ports::{Container, PortOwner};
use overterm_activity::process::Id;
use overterm_activity::sampler::Sampler;
use overterm_activity::signal::{Aim, Answer, Signal};
use overterm_activity::signals::{Signals, Started};
use overterm_activity::snapshot::{Demand, Level, Snapshot};
use overterm_activity::system;
use overterm_activity_page::{Holding, Room};
use overterm_info::{Mask, Readings};
use overterm_kubernetes::Clusters;
use overterm_platform::Platform;
use overterm_platform::process::ProcessId;
use overterm_terminal::TerminalPane;
use overterm_window::Workspace;

use crate::owners::Owners;

/// An agent that runs in a pane.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Running {
    pub agent: Agent,
    pub pid: u32,
    /// In microseconds since 1970.
    pub started: u64,
    pub folder: PathBuf,
    /// The conversation that its command line names.
    pub resumes: Option<String>,
}

/// The programs that panes were started with.
type Roots = Vec<(EntityId, (ProcessId, Id))>;

/// The tabs and terminals of some windows, as they are at a moment.
pub struct Open {
    tabs: Vec<Tab>,
    /// Since when the agents of some of them wait for the person.
    waiting: Vec<(context::TabId, Instant)>,
    panes: Vec<(context::TabId, EntityId, Option<ProcessId>)>,
}

impl Open {
    /// Of these windows: one that is at its own work, closing say, is read by nobody
    /// else, and hands itself over.
    pub fn of(windows: &[&Workspace], cx: &App) -> Self {
        let (mut tabs, mut waiting) = (Vec::new(), Vec::new());
        for (window, tab) in
            windows.iter().flat_map(|it| it.tabs().iter().map(move |tab| (it, tab)))
        {
            let id = context::TabId(tab.id.number());
            let (checkout, stands) = (window.checkout(tab), window.standing(tab.id));
            waiting.extend(stands.waiting.map(|since| (id, since)));
            tabs.push(Tab {
                checkout: checkout.map(|it| it.top.to_string_lossy().into_owned()),
                branch: checkout.and_then(|it| it.branch.clone()),
                repository: checkout.and_then(|it| it.repository.clone()),
                agent: stands.agent,
                unknown: Unknown {
                    checkout: !window.knows_checkout(tab),
                    agent: !stands.knows_agent,
                    waiting: !stands.knows_waiting,
                },
                ..Tab::new(id, Title::masked(tab.title(), &Mask))
            });
        }
        let panes = windows
            .iter()
            .flat_map(|it| it.terminals())
            .map(|(tab, it)| (context::TabId(tab.number()), it.entity_id(), it.read(cx).root()));
        Self { tabs, waiting, panes: panes.collect() }
    }
}

pub struct Panes {
    run: Option<Run>,
    /// How many there have been.
    count: u64,
    tags: HashMap<EntityId, Arc<str>>,
    /// What was started in each, by the name that readings have for it; `None`
    /// while that is found out.
    roots: HashMap<EntityId, Option<(ProcessId, Id)>>,
    readings: Entity<Readings>,
    /// The one way by which the app changes what it didn't start itself.
    signals: Arc<Signals>,
    /// What was stopped in each, the shell first.
    stopped: HashMap<EntityId, Vec<Aim>>,
    /// The time of day of each wait, reckoned once: else it is another at every telling.
    waits: HashMap<(context::TabId, Instant), Timestamp>,
    /// Each pane as it was told of last, with its tab: once it is gone nobody
    /// knows what it was.
    last: HashMap<EntityId, (context::Pane, Tab)>,
    /// What outlives a pane.
    holding: Entity<Holding>,
    /// Who has the port forwards.
    clusters: Option<Entity<Clusters>>,
    /// Who has other ports, and the containers.
    owners: Option<Owners>,
    /// A reading may be the first after a pane was opened: what is known of
    /// them is told again after each. While nobody looks there is none. And it
    /// is told when the person keeps what was left behind.
    _telling: [Subscription; 2],
}

impl Panes {
    pub fn new(platform: &Platform, cx: &mut App) -> Entity<Self> {
        let kind = match () {
            () if platform.is_isolated() => RunKind::Isolated,
            () if cfg!(debug_assertions) => RunKind::Dev,
            () => RunKind::Release,
        };
        // Without a start it could be another's: then nothing is marked.
        let run = system::id_of(ProcessId::current()).map(|id| Run { kind, id });
        let readings = Readings::new(cx);
        // Asked at each sending: what runs in the panes is the person's.
        let sampler = readings.read(cx).sampler().clone();
        let started = move || Started::of(&sampler.context(), HashSet::new());
        let signals = Signals::here(std::process::id(), started, platform.is_isolated());
        let holding = cx.new(|_| Holding::open(platform));
        cx.new(|cx| Self {
            run,
            count: 0,
            tags: HashMap::new(),
            roots: HashMap::new(),
            signals: Arc::new(signals),
            stopped: HashMap::new(),
            waits: HashMap::new(),
            last: HashMap::new(),
            clusters: None,
            owners: None,
            _telling: [
                cx.observe(&readings, |this: &mut Self, readings, cx| {
                    if let Some(read) = readings.read(cx).sampler().latest() {
                        this.holding.update(cx, |it, cx| it.reads(&read, cx));
                        this.tell_of_lines(&read, cx);
                    }
                    this.tell(cx);
                }),
                cx.observe(&holding, |this: &mut Self, _, cx| this.tell(cx)),
            ],
            holding,
            readings,
        })
    }

    /// A name that no other pane has had, of this run or an earlier one.
    pub fn name(&mut self) -> Option<Arc<str>> {
        let id = self.run?.id;
        self.count += 1;
        Some(format!("{}-{}-{}", id.pid, id.start, self.count).into())
    }

    /// What all that runs in the pane of this name gets in its environment.
    pub fn variables(&self, tag: &str) -> Vec<(String, String)> {
        let own = self.run.iter().flat_map(|run| run.in_pane(tag));
        own.map(|(name, value)| (name.to_owned(), value)).collect()
    }

    /// A terminal has that name until it is gone.
    pub fn enter(&mut self, pane: &Entity<TerminalPane>, tag: Arc<str>, cx: &mut Context<Self>) {
        let id = pane.entity_id();
        self.tags.insert(id, tag);
        // Once it is in its tab: it may be gone before anybody looks at it.
        let this = cx.weak_entity();
        cx.defer(move |cx| drop(this.update(cx, Self::tell)));
        let gone = cx.observe_release(pane, move |this, _, cx| {
            let tag = this.tags.remove(&id);
            this.roots.remove(&id);
            if let Some(tag) = tag {
                let (pane, tab) = this.last.remove(&id).unwrap_or_else(|| nowhere(tag));
                this.holding.update(cx, |it, _| it.retire(&pane, tab));
            }
            // It was told to end, which one that is stopped doesn't hear; and
            // what has left its terminal would stay stopped for good.
            if let Some(aims) = this.stopped.remove(&id) {
                this.signals.send_to_each(Signal::Continue, &aims);
            }
        });
        gone.detach();
    }

    pub fn readings(&self) -> &Entity<Readings> {
        &self.readings
    }

    pub fn holding(&self) -> &Entity<Holding> {
        &self.holding
    }

    /// The forwards of these are no program left behind, and end by their own verb.
    pub fn know_forwards(&mut self, clusters: &Entity<Clusters>, cx: &mut Context<Self>) {
        self.clusters = Some(clusters.clone());
        cx.observe(clusters, |this, _, cx| this.tell(cx)).detach();
    }

    /// What these have is no program like another. It is asked at each telling, so after
    /// every reading.
    pub fn know_owners(&mut self, owners: Owners) {
        self.owners = Some(owners);
    }

    fn tell_of_lines(&self, read: &Snapshot, cx: &mut Context<Self>) {
        let Some(clusters) = &self.clusters else { return };
        clusters.update(cx, |it, cx| {
            for (pane, tag) in &self.tags {
                it.runs_there(*pane, crate::lines::running(read, tag), cx);
            }
        });
    }

    /// Tells the sampler of every window's tabs and panes. Not from inside a
    /// window's own work, which can't be read then.
    pub fn tell(&mut self, cx: &mut Context<Self>) {
        let windows = overterm_window::windows(cx);
        let open: Vec<_> = windows.iter().filter_map(|it| it.read(cx).ok()).collect();
        let open = Open::of(&open, cx);
        self.tell_of(open, cx);
    }

    fn tell_of(&mut self, open: Open, cx: &mut Context<Self>) {
        let mut known = context::Context::new(std::process::id());
        known.run = self.run;
        known.tabs = open.tabs;
        self.waits.retain(|wait, _| open.waiting.contains(wait));
        let (now, today) = (cx.background_executor().now(), Timestamp::now());
        for wait in open.waiting {
            let since = *self.waits.entry(wait).or_insert_with(|| {
                let ago = SignedDuration::try_from(now.saturating_duration_since(wait.1));
                ago.ok().and_then(|ago| today.checked_sub(ago).ok()).unwrap_or(today)
            });
            if let Some(tab) = known.tabs.iter_mut().find(|it| it.id == wait.0) {
                tab.waiting = Some(since);
            }
        }
        known.checkouts = known.tabs.iter().filter_map(|it| it.checkout.clone()).collect();
        known.checkouts.sort();
        known.checkouts.dedup();
        known.stopped = self.stopped.values().flatten().map(|it| it.id).collect();
        for (tab, pane, program) in open.panes {
            let Some(tag) = self.tags.get(&pane).cloned() else { continue };
            let root = program.and_then(|it| self.root(pane, it, cx));
            let told = context::Pane { tag, tab, root, terminal: None };
            if let Some(tab) = known.tab(tab) {
                self.last.insert(pane, (told.clone(), tab.clone()));
            }
            known.panes.push(told);
        }
        let clusters = self.clusters.iter().flat_map(|it| it.read(cx).forwards());
        known.forwards.extend(clusters.filter(|it| !it.state.is_stopped()).map(|it| {
            let goes = &it.kept.goes;
            let (port, target) = (goes.local, goes.target.to_string());
            context::Forward { pid: it.pid, port, target, tab: None, https: goes.is_https }
        }));
        if let Some(owners) = &mut self.owners {
            owners.fill(&mut known, cx);
        }
        self.holding.read(cx).fill(&mut known);
        let sampler = self.readings.read(cx).sampler();
        if *sampler.context() != known {
            sampler.set_context(known);
        }
    }

    /// The one way to send something to what runs in the panes.
    pub fn signals(&self) -> &Arc<Signals> {
        &self.signals
    }

    /// Stops all that runs in these terminals, read now: a program started a
    /// moment ago would go on under a shell that doesn't. An error says why
    /// nothing was stopped.
    pub fn suspend(
        &mut self,
        panes: Vec<EntityId>,
        programs: Vec<ProcessId>,
        cx: &mut Context<Self>,
    ) -> Task<Result<(), String>> {
        let tags: Vec<_> = panes.iter().filter_map(|it| self.tags.get(it).cloned()).collect();
        if tags.len() < panes.len() || programs.len() < panes.len() {
            return Task::ready(Err("What runs in it isn’t known.".into()));
        }
        let (signals, sampler) = (self.signals.clone(), self.readings.read(cx).sampler().clone());
        cx.spawn(async move |this, cx| {
            // Of one that was never looked at yet.
            let find = async move {
                let known = |it: ProcessId| Some((it, system::id_of(it)?));
                programs.into_iter().map(known).collect::<Vec<_>>()
            };
            let found = cx.background_executor().spawn(find).await;
            this.update(cx, |this, cx| {
                let found = panes.iter().zip(found);
                this.roots.extend(found.map(|(pane, root)| (*pane, root)));
                this.tell(cx);
            })
            .map_err(|error| error.to_string())?;
            let stop = async move { stop(&tags, &sampler, &signals) };
            let stopped = cx.background_executor().spawn(stop).await?;
            this.update(cx, |this, cx| {
                this.stopped.extend(panes.into_iter().zip(stopped));
                this.tell(cx);
            })
            .map_err(|error| error.to_string())
        })
    }

    pub fn resume(&mut self, panes: &[EntityId]) {
        for aims in panes.iter().filter_map(|it| self.stopped.remove(it)) {
            self.signals.send_to_each(Signal::Continue, &aims);
        }
    }

    /// Whatever is stopped goes on: the app ends.
    pub fn resume_all(&mut self) {
        let all: Vec<EntityId> = self.stopped.keys().copied().collect();
        self.resume(&all);
    }

    /// Asked of the system once, which on Windows lists every process for it.
    fn root(&mut self, pane: EntityId, program: ProcessId, cx: &mut Context<Self>) -> Option<Id> {
        if let Some(known) = self.roots.get(&pane) {
            return known.filter(|it| it.0 == program).map(|it| it.1);
        }
        self.roots.insert(pane, None);
        let finding = cx.background_executor().spawn(async move { system::id_of(program) });
        let found: Task<()> = cx.spawn(async move |this, cx| {
            let Some(id) = finding.await else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(root) = this.roots.get_mut(&pane) {
                    *root = Some((program, id));
                    this.tell(cx);
                }
            });
        });
        found.detach();
        None
    }

    /// Finds the programs that these panes were started with and that readings have no name
    /// for yet, on a thread that may wait: for [`knows`](Self::knows).
    pub fn unknown(&self, open: &Open) -> impl FnOnce() -> Roots + Send + use<> {
        let programs =
            open.panes.iter().filter_map(|(_, pane, program)| Some((*pane, (*program)?)));
        let is_unknown = |it: &(EntityId, _)| !matches!(self.roots.get(&it.0), Some(Some(_)));
        let programs: Vec<_> = programs.filter(is_unknown).collect();
        move || {
            let find = |(pane, program)| Some((pane, (program, system::id_of(program)?)));
            programs.into_iter().filter_map(find).collect()
        }
    }

    /// Takes them, and tells the sampler of these windows.
    pub fn knows(&mut self, roots: Roots, open: Open, cx: &mut Context<Self>) {
        let is_there = |it: &(EntityId, _)| self.tags.contains_key(&it.0);
        let roots = roots.into_iter().filter(is_there).map(|(pane, root)| (pane, Some(root)));
        self.roots.extend(roots);
        self.tell_of(open, cx);
    }

    /// Finds the agent of each pane, on a thread that may wait: `None` where there is
    /// none. A pane that this reading knows nothing of isn't among them.
    pub fn agents(&self, cx: &App) -> impl Fn() -> Vec<(EntityId, Option<Running>)> + Send + use<> {
        let sampler = self.readings.read(cx).sampler().clone();
        let tags: Vec<_> = self.tags.iter().map(|(id, tag)| (*id, tag.clone())).collect();
        move || {
            let demand = Demand::of(&[Level::Panes(None)]);
            let Some(snapshot) = sampler.look_up(&demand, Duration::ZERO, |_| true) else {
                return Vec::new();
            };
            let system = system::here();
            let of = |(pane, tag): (EntityId, Arc<str>)| {
                let slice = snapshot.pane(&tag)?;
                let Some((id, agent)) = slice.agent else {
                    let is_read = slice.root.is_some() && slice.waiting == 0;
                    return is_read.then_some((pane, None));
                };
                let started = snapshot.wall_of(id).as_microsecond();
                let command = snapshot.program(id).and_then(|it| it.command.as_ref());
                let running = Running {
                    agent,
                    pid: id.pid,
                    started: started.try_into().unwrap_or_default(),
                    folder: system.folder(id)?.into(),
                    resumes: command.and_then(|it| it.resumes()).map(str::to_owned),
                };
                Some((pane, Some(running)))
            };
            tags.iter().cloned().filter_map(of).collect()
        }
    }

    /// Every terminal's, by its entity.
    pub fn tags(&self) -> HashMap<EntityId, Arc<str>> {
        self.tags.clone()
    }

    pub fn tag(&self, pane: &Entity<TerminalPane>) -> Option<Arc<str>> {
        self.tags.get(&pane.entity_id()).cloned()
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.tags.len()
    }
}

/// A pane that was never told of: nothing is known of where it was.
fn nowhere(tag: Arc<str>) -> (context::Pane, Tab) {
    let id = context::TabId(0);
    let unknown = Unknown { checkout: true, agent: true, waiting: true };
    let tab = Tab { unknown, ..Tab::new(id, Title::masked("a closed tab", &Mask)) };
    (context::Pane { tag, tab: id, root: None, terminal: None }, tab)
}

const NO_OWNER: &str = "Nobody here has it.";

/// What the Activity page changes a process with.
pub struct Hands(pub Entity<Panes>);

impl overterm_activity_page::Hands for Hands {
    fn signals(&self, cx: &App) -> Arc<Signals> {
        self.0.read(cx).signals.clone()
    }

    fn tag(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<Arc<str>> {
        self.0.read(cx).tag(terminal)
    }

    fn type_in_new_tab(
        &self,
        line: String,
        is_run: bool,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) {
        let folder = std::env::home_dir().unwrap_or_else(|| "/".into());
        crate::host::type_in(workspace, folder, line, is_run, window, cx);
    }

    fn stop_forward(&self, pid: u32, cx: &mut App) -> bool {
        let clusters = self.0.read(cx).clusters.clone();
        clusters.is_some_and(|it| it.update(cx, |it, cx| it.stop_forward_of(pid, cx)))
    }

    fn containers(&self, cx: &App) -> Vec<Container> {
        self.0.read(cx).owners.as_ref().map(|it| it.containers(cx)).unwrap_or_default()
    }

    fn follow_containers(&self, page: EntityId, is_shown: bool, reads_use: bool, cx: &mut App) {
        if let Some(owners) = self.0.read(cx).owners.clone() {
            owners.follow(page, is_shown, reads_use, cx);
        }
    }

    fn may_stop_container(&self, name: &str, cx: &App) -> Result<Option<String>, String> {
        self.0.read(cx).owners.as_ref().ok_or(NO_OWNER)?.may_stop(name, cx)
    }

    fn stop_container(&self, name: &str, cx: &mut App) -> Task<Result<(), String>> {
        match &self.0.read(cx).owners {
            Some(owners) => owners.stop(name, cx),
            None => Task::ready(Err(NO_OWNER.to_owned())),
        }
    }

    fn disconnect(&self, pid: u32, cx: &mut App) -> Result<(), String> {
        self.0.read(cx).owners.clone().ok_or(NO_OWNER)?.disconnect(pid, cx)
    }

    fn show_owner(&self, owner: &PortOwner, window: &mut Window, cx: &mut App) {
        crate::owners::show(owner, window, cx);
    }

    fn open(&self, url: &str, tab: Option<context::TabId>, cx: &mut App) {
        match self.0.read(cx).owners.as_ref().map(|it| it.settings.clone()) {
            Some(settings) => crate::browsing::open(url.to_owned(), tab, &settings, cx),
            None => cx.open_url(url),
        }
    }

    fn has_requests(&self, cx: &App) -> bool {
        let owners = &self.0.read(cx).owners;
        owners.as_ref().is_some_and(|it| it.settings.read(cx).is_on("api.enabled"))
    }

    fn request(&self, url: &str, tab: Option<context::TabId>, cx: &mut App) {
        let url = url.to_owned();
        crate::browsing::beside(tab, cx, |window, cx| {
            overterm_api_page::request_to(url, window, cx);
        });
    }

    fn room(&self, cx: &App) -> Option<Room> {
        let (volume, is_low) = self.0.read(cx).owners.as_ref()?.disk.home()?;
        let size = overterm_disk::text::size;
        let said = format!("{} of {}", size(volume.space.available), size(volume.space.total));
        Some(Room { said, is_low })
    }

    fn reserved_ports(&self, cx: &App) -> Option<String> {
        self.0.read(cx).owners.as_ref()?.reserved.summary()
    }

    fn show_disk(&self, window: &mut Window, cx: &mut App) {
        overterm_disk_page::show(overterm_disk_page::Link::Volume, window, cx);
    }
}

/// Stops each pane's programs, the shell first, and says what was stopped in
/// each. All of them are looked at before the first is stopped.
fn stop(tags: &[Arc<str>], sampler: &Sampler, signals: &Signals) -> Result<Vec<Vec<Aim>>, String> {
    let context = sampler.context();
    let tabs = tags.iter().filter_map(|tag| context.pane(tag)).map(|it| it.tab).collect();
    let demand = Demand::of(&[Level::Panes(Some(tabs))]);
    let snapshot = sampler.look_up(&demand, Duration::ZERO, |_| true);
    let snapshot = snapshot.ok_or("The system doesn’t say what runs.")?;
    let set = |tag: &Arc<str>| {
        let slice = snapshot.pane(tag).ok_or("What runs in it isn’t known.")?;
        PaneSet::to_suspend(slice, &snapshot, &context.checkouts)
    };
    let sets = tags.iter().map(set).collect::<Result<Vec<_>, &str>>()?;
    let mut all: Vec<Vec<Aim>> = Vec::new();
    for aims in sets {
        let answers = signals.suspend(&aims);
        let first = answers.first().map(|it| it.1.clone());
        if !first.as_ref().is_some_and(Answer::was_sent) {
            // None of the tab is, then.
            all.iter().for_each(|it| drop(signals.send_to_each(Signal::Continue, it)));
            return Err(match first {
                Some(Answer::Refused(why)) => why.to_string(),
                Some(Answer::Ended { .. }) | None => "Nothing runs in it any more.".into(),
                Some(_) => "The system didn’t let its shell be stopped.".into(),
            });
        }
        let stopped = answers.into_iter().filter(|it| it.1.was_sent());
        all.push(stopped.map(|it| it.0).collect());
    }
    Ok(all)
}
