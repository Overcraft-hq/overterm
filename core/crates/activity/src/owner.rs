//! Whose a process is: a pane, an app, an engine, the system, or nobody any
//! more; why, and how surely.
//!
//! The first rule that fits decides, and a child is its parent's where none
//! does. Nothing is read here: a path is a text.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use crate::agent::Agent;
use crate::context::{Context, Published, TabId};
use crate::left_behind::{self, Sign};
use crate::origin::Run;
use crate::pane_set::{Exclusion, PaneSet};
use crate::process::{Id, Os, Process};
use crate::program::{Words, app_name, engine_of_app, system_agent};
use crate::role::Role;
use crate::snapshot::{Facts, PaneSlice, Responsible, Snapshot};
use crate::sockets::Socket;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Place {
    /// Overterm and what it started.
    Overterm,
    /// A pane that is open, by its tag.
    Pane(Arc<str>),
    AnotherOverterm,
    /// A container engine or its virtual machine.
    Engine(&'static str),
    App(Arc<str>),
    /// The system's own.
    System,
    /// Another user's.
    OtherUser,
    /// Anything else of this user's.
    Elsewhere,
    /// It outlived its tab, its agent or an Overterm that is gone.
    LeftBehind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Certainty {
    #[default]
    Certain,
    Probably,
}

/// What a process is in its pane.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PaneRole {
    /// The `login` that the shell runs under.
    Session,
    Shell,
    Foreground,
    Background,
    Agent,
    /// Below the agent: its MCP servers, its tools' shells, its servers.
    AgentChild,
}

/// What is said beside a name.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Marks {
    /// Started to go on without its pane.
    pub detached: bool,
    /// It left its terminal and carries the pane's tag still.
    pub left_terminal: bool,
    /// It ignores a hang-up.
    pub nohup: bool,
    /// It leads a session of its own, with no terminal.
    pub setsid: bool,
    /// An app that was started from a pane.
    pub from_pane: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Owner {
    pub place: Place,
    pub reason: Option<Arc<str>>,
    pub certainty: Certainty,
    pub marks: Marks,
    /// Its pane's tab, or the one it was started from.
    pub tab: Option<TabId>,
    pub pane_role: Option<PaneRole>,
    /// The agent it runs under, or is.
    pub agent: Option<(Id, Agent)>,
    pub role: Role,
    pub left_behind: Option<Arc<Sign>>,
    /// The person said to keep it: no Stop of many takes it, and it isn't
    /// left behind any more.
    pub is_kept: bool,
}

impl Owner {
    fn new(place: Place, reason: Option<Arc<str>>) -> Self {
        Self {
            place,
            reason,
            certainty: Certainty::Certain,
            marks: Marks::default(),
            tab: None,
            pane_role: None,
            agent: None,
            role: Role::Other,
            left_behind: None,
            is_kept: false,
        }
    }

    fn because(place: Place, reason: impl Into<Arc<str>>) -> Self {
        Self::new(place, Some(reason.into()))
    }
}

/// Every process's owner.
#[derive(Debug, Clone, Default)]
pub struct Owners(HashMap<Id, Owner>);

impl Owners {
    pub fn of(snapshot: &Snapshot, context: &Context) -> Self {
        Builder::new(snapshot, context).build()
    }

    pub fn get(&self, id: Id) -> Option<&Owner> {
        self.0.get(&id)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// `socket` is what a container publishes there.
pub fn is_published(socket: &Socket, published: &Published) -> bool {
    if socket.local_port != published.port || socket.protocol() != Some(published.protocol) {
        return false;
    }
    let anywhere = matches!(published.address.as_str(), "" | "0.0.0.0" | "::" | "*");
    match socket.local {
        None => anywhere,
        Some(local) if anywhere => local.is_unspecified(),
        Some(local) => local.to_string() == published.address,
    }
}

struct Builder<'a> {
    snapshot: &'a Snapshot,
    context: &'a Context,
    owners: HashMap<Id, Owner>,
    roots: HashSet<Id>,
    helpers: HashSet<Id>,
    signs: left_behind::Signs<'a>,
    /// Said of very many: made once.
    alone: Arc<str>,
    system_reasons: HashMap<&'static str, Arc<str>>,
}

impl<'a> Builder<'a> {
    fn new(snapshot: &'a Snapshot, context: &'a Context) -> Self {
        let roots = snapshot.panes.iter().filter_map(|pane| pane.root);
        Self {
            snapshot,
            context,
            owners: HashMap::with_capacity(snapshot.table.len()),
            roots: roots.chain(context.panes.iter().filter_map(|pane| pane.root)).collect(),
            helpers: snapshot.helpers.iter().copied().collect(),
            signs: left_behind::Signs::new(snapshot, context),
            alone: match snapshot.os {
                Os::Mac => "no terminal, parent launchd".into(),
                Os::Linux => "no terminal, its parent has ended".into(),
                Os::Windows => "its parent has ended".into(),
            },
            system_reasons: HashMap::new(),
        }
    }

    fn build(mut self) -> Owners {
        self.place_panes();
        // Parents first: a child is no older.
        for process in self.snapshot.table.processes() {
            if !self.owners.contains_key(&process.id) {
                let facts = self.snapshot.facts.get(&process.id);
                let mut owner = self.owner(process, facts.map(|facts| &**facts));
                owner.role = role(process, facts.map(|facts| &**facts));
                self.owners.insert(process.id, owner);
            }
        }
        Owners(self.owners)
    }

    fn words(&self, id: Id) -> Option<&'a Words> {
        self.snapshot.program(id).map(|program| &program.words)
    }

    fn title(&self, tab: TabId) -> String {
        self.context.tab(tab).map(|tab| tab.title.quoted()).unwrap_or_else(|| "a tab".to_owned())
    }

    /// `pane 2 of “web”`, or `“web”` where it has one.
    fn pane_words(&self, pane: &PaneSlice) -> String {
        let title = self.title(pane.tab);
        let mut panes = self.snapshot.panes_of(pane.tab);
        match panes.position(|other| other.tag == pane.tag) {
            Some(at) if self.snapshot.panes_of(pane.tab).count() > 1 => {
                format!("pane {} of {title}", at + 1)
            }
            _ => title,
        }
    }

    // The panes.

    fn place_panes(&mut self) {
        let snapshot = self.snapshot;
        let sets: Vec<(&PaneSlice, String, HashMap<Id, Exclusion>)> = snapshot
            .panes
            .iter()
            .map(|pane| {
                let terminal = self.context.pane(&pane.tag).and_then(|pane| pane.terminal);
                let set = PaneSet::of(pane, snapshot, terminal, &self.context.checkouts);
                (pane, self.pane_words(pane), set.left_out.into_iter().collect())
            })
            .collect();
        // Every tree before what left them: a process is a tree's before it
        // is a tag's.
        for (pane, words, left_out) in &sets {
            for id in pane.root.iter().chain(&pane.tree) {
                self.place_in_pane(*id, pane, words, left_out, true);
            }
        }
        for (pane, words, left_out) in &sets {
            for id in &pane.tagged {
                self.place_in_pane(*id, pane, words, left_out, false);
            }
        }
    }

    fn place_in_pane(
        &mut self,
        id: Id,
        pane: &PaneSlice,
        words: &str,
        left_out: &HashMap<Id, Exclusion>,
        in_tree: bool,
    ) {
        let Some(process) = self.snapshot.table.get(id) else { return };
        if self.owners.contains_key(&id)
            || process.pid() == self.context.app
            || self.helpers.contains(&id)
        {
            return;
        }
        let reason = match left_out.get(&id) {
            Some(Exclusion::Below) => self.snapshot.table.ancestors(id).find_map(|above| {
                left_out.get(&above.id).filter(|reason| **reason != Exclusion::Below)
            }),
            reason => reason,
        };
        let left = matches!(reason, Some(Exclusion::Detached | Exclusion::App));
        let facts = self.snapshot.facts.get(&id).map(|facts| &**facts);
        let mut owner = None;
        if left || !in_tree {
            owner = self.engine(facts).map(|engine| Owner { tab: Some(pane.tab), ..engine });
        }
        if owner.is_none()
            && !in_tree
            && pane.is_known
            && matches!(reason, None | Some(Exclusion::IgnoresHangUp))
        {
            owner = self.left_by_agent(process, pane);
        }
        let mut owner =
            owner.unwrap_or_else(|| self.in_pane(process, pane, words, reason, in_tree));
        owner.role = role(process, facts);
        self.owners.insert(id, owner);
    }

    /// It started while an agent ran in the pane that has ended since, or
    /// under one that did.
    fn left_by_agent(&self, process: &Process, pane: &PaneSlice) -> Option<Owner> {
        if self.signs.is_kept(process.id) {
            return None;
        }
        let run = self.context.agent_runs.iter().rev();
        let run = run.into_iter().find(|run| run.tag == pane.tag && run.covers(process.id));
        let sign = match run {
            Some(run) => {
                let title = self.context.tab(pane.tab).map(|tab| tab.title.clone());
                Arc::new(Sign::AgentRun(run.clone(), title.unwrap_or_default()))
            }
            None => {
                let parent = self.snapshot.table.parent(process.id)?;
                let owner = self.owners.get(&parent.id)?;
                owner.left_behind.clone().filter(|sign| {
                    owner.place == Place::LeftBehind && matches!(**sign, Sign::AgentRun(..))
                })?
            }
        };
        Some(left_owner(process, sign))
    }

    fn in_pane(
        &self,
        process: &Process,
        pane: &PaneSlice,
        words: &str,
        left_out: Option<&Exclusion>,
        in_tree: bool,
    ) -> Owner {
        let id = process.id;
        let place = Place::Pane(pane.tag.clone());
        let marks = marks(process);
        match left_out {
            Some(Exclusion::Detached) => {
                let name = self.snapshot.name(id);
                let reason = format!("{name}, detached on purpose, started in {words}");
                let marks = Marks { detached: true, ..marks };
                return Owner { marks, tab: Some(pane.tab), ..Owner::because(place, reason) };
            }
            Some(Exclusion::App) => {
                // A helper outside the app's bundle, below it, is the app's.
                let above = self.snapshot.table.parent(id).and_then(|parent| {
                    match &self.owners.get(&parent.id)?.place {
                        Place::App(app) => Some(app.clone()),
                        _ => None,
                    }
                });
                let app = self
                    .words(id)
                    .and_then(|words| words.app.clone())
                    .or(above)
                    .unwrap_or_else(|| self.snapshot.name(id).into());
                let reason = format!("{app}, started from {words}");
                let marks = Marks { from_pane: true, ..marks };
                let owner = Owner::because(Place::App(app), reason);
                return Owner { marks, tab: Some(pane.tab), ..owner };
            }
            _ => {}
        }
        let agent = pane
            .agent
            .filter(|(agent, _)| id == *agent || self.snapshot.table.descends(id, *agent));
        // On Windows a program whose parent has ended may have a place in the
        // terminal as before: Git's shells start each that way.
        let left_terminal = !in_tree && pane.is_known && self.snapshot.os != Os::Windows;
        let reason = if !in_tree && !pane.is_known {
            format!("in {words}")
        } else if !in_tree && !left_terminal {
            format!("carries {words}’s tag: what started it has ended")
        } else if !in_tree {
            format!("carries {words}’s tag: it left its terminal (nohup, disown)")
        } else if pane.root == Some(id) {
            format!("the session of {words}")
        } else {
            match agent {
                Some((above, agent)) if above != id => {
                    format!("started by {} in {words}", agent.name())
                }
                _ => format!("in {words}"),
            }
        };
        let mut owner = Owner::because(place, reason);
        owner.marks = Marks { left_terminal, ..marks };
        owner.tab = Some(pane.tab);
        owner.agent = agent;
        owner.pane_role = Some(self.pane_role(process, pane, agent));
        owner
    }

    fn pane_role(
        &self,
        process: &Process,
        pane: &PaneSlice,
        agent: Option<(Id, Agent)>,
    ) -> PaneRole {
        if pane.is_session(process.id, self.snapshot) && agent.is_none() {
            let is_login = self.snapshot.name(process.id) == "login";
            return if is_login { PaneRole::Session } else { PaneRole::Shell };
        }
        if let Some((agent, _)) = agent {
            return if agent == process.id { PaneRole::Agent } else { PaneRole::AgentChild };
        }
        if process.terminal_group == Some(process.group) {
            PaneRole::Foreground
        } else {
            PaneRole::Background
        }
    }

    // The rest, in order.

    fn owner(&mut self, process: &Process, facts: Option<&Facts>) -> Owner {
        if process.pid() == self.context.app {
            return Owner::because(Place::Overterm, "Overterm itself");
        }
        if let Some(reason) = self.helper(process) {
            return Owner::because(Place::Overterm, reason);
        }
        if let Some(owner) = self
            .engine(facts)
            .or_else(|| self.another_overterm(facts))
            .or_else(|| self.left_behind(process))
            .or_else(|| self.app(process, facts))
            .or_else(|| self.service(process, facts))
            .or_else(|| self.inherited(process))
            .or_else(|| self.system(process, facts))
        {
            return owner;
        }
        if !process.is_own(self.snapshot.user) {
            return self.other_user(process);
        }
        Owner::new(Place::Elsewhere, Some(self.elsewhere(process)))
    }

    /// Why it is one of Overterm's own programs.
    fn helper(&self, process: &Process) -> Option<Arc<str>> {
        let id = process.id;
        if let Some(what) = self.context.registered.get(&id) {
            return Some(what.as_str().into());
        }
        let pid = process.pid();
        if let Some(forward) = self.context.forwards.iter().find(|of| of.pid == Some(pid)) {
            let from = forward.tab.map(|tab| format!(" from {}", self.title(tab)));
            let target = &forward.target;
            let from = from.unwrap_or_default();
            let reason = format!("kubectl port-forward to {target} Overterm started{from}");
            return Some(reason.into());
        }
        if let Some(tunnel) = self.context.tunnels.iter().find(|tunnel| tunnel.pid == pid) {
            return Some(format!("the database tunnel “{}”", tunnel.name).into());
        }
        // Overterm's child above it, if that isn't a pane's.
        let mut root = id;
        for above in self.snapshot.table.ancestors(id) {
            if above.pid() == self.context.app {
                break;
            }
            root = above.id;
        }
        let parent = self.snapshot.table.parent(root)?;
        if parent.pid() != self.context.app
            || self.roots.contains(&root)
            || self.snapshot.name(root) == "login"
        {
            return None;
        }
        let above = self.owners.get(&root).filter(|_| root != id);
        above
            .and_then(|owner| owner.reason.clone())
            .or_else(|| Some(format!("{}, started by Overterm", self.snapshot.name(root)).into()))
    }

    /// It listens where a container publishes, is known as an engine's, or is
    /// the virtual machine of an engine's app.
    fn engine(&self, facts: Option<&Facts>) -> Option<Owner> {
        let facts = facts?;
        let words = &facts.program.words;
        if let Some(sockets) = &facts.sockets {
            let held: HashSet<&str> = self
                .context
                .published
                .iter()
                .filter(|port| sockets.listeners().any(|socket| is_published(socket, port)))
                .map(|port| port.container.as_str())
                .collect();
            if !held.is_empty() {
                let count = crate::text::count(held.len(), "container", "containers");
                let reason = format!("holds the published ports of {count}");
                return Some(Owner::because(
                    Place::Engine(words.engine.unwrap_or("Docker")),
                    reason,
                ));
            }
        }
        if let Some(engine) = words.engine {
            return Some(Owner::because(Place::Engine(engine), format!("{engine}’s engine")));
        }
        let app = self.words(facts.responsible.id()?)?.app.as_deref()?;
        let engine = engine_of_app(app).filter(|_| words.is_machine)?;
        let reason = format!("{engine}’s Linux VM — containers run inside it");
        Some(Owner::because(Place::Engine(engine), reason))
    }

    fn another_overterm(&self, facts: Option<&Facts>) -> Option<Owner> {
        let facts = facts?;
        let run = facts.markers().and_then(|markers| markers.run.as_deref()?.parse::<Run>().ok());
        if let Some(run) = run
            && Some(run) != self.context.run
            && run.id.pid != self.context.app
            && self.snapshot.table.get(run.id).is_some()
        {
            return Some(Owner::because(Place::AnotherOverterm, "a tab of another Overterm"));
        }
        let app = facts.program.words.overterm.clone()?;
        Some(Owner::new(Place::AnotherOverterm, Some(app)))
    }

    fn left_behind(&self, process: &Process) -> Option<Owner> {
        let sign = Arc::new(self.signs.of(process)?);
        if self.signs.is_kept(process.id) {
            let reason = format!("kept running — {}", sign.reason());
            let mut owner = Owner::because(Place::Elsewhere, reason);
            owner.certainty = sign.certainty();
            owner.is_kept = true;
            owner.left_behind = Some(sign);
            return Some(owner);
        }
        Some(left_owner(process, sign))
    }

    fn app(&self, process: &Process, facts: Option<&Facts>) -> Option<Owner> {
        let program = facts.map(|facts| &facts.program);
        let path = program.and_then(|program| program.path.as_deref());
        let (app, path) = match path {
            Some(path) => (program?.words.app.clone()?, path),
            // Its file is gone: an app that runs is known by its bundle.
            None => {
                let bundle = self.context.running_apps.get(&process.pid())?;
                (app_name(bundle)?.into(), bundle.as_str())
            }
        };
        let signing = program.and_then(|program| program.signing);
        // macOS's own are the system's.
        if path.starts_with("/System/") && signing.is_some_and(|signing| signing.system) {
            return None;
        }
        Some(Owner::new(Place::App(app), None))
    }

    /// A part of an app that launchd started for it. Only those: whatever is
    /// started in a terminal has the terminal's app as the responsible one,
    /// and isn't the app's.
    fn service(&self, process: &Process, facts: Option<&Facts>) -> Option<Owner> {
        let facts = facts?;
        let above = facts.responsible.id().filter(|above| *above != process.id)?;
        if process.parent != 1 || !facts.program.words.is_service {
            return None;
        }
        let name = &facts.program.name;
        let is_web = name.contains("WebKit") || name.contains("WebContent");
        let owner = match self.owners.get(&above) {
            Some(owner) => owner.clone(),
            None => self.responsible(above)?,
        };
        let (place, reason) = match owner.place {
            Place::Overterm if is_web => {
                (Place::Overterm, "WebKit content of Overterm’s browser column".to_owned())
            }
            Place::Overterm => (Place::Overterm, "a service of Overterm".to_owned()),
            Place::App(app) => match engine_of_app(&app) {
                Some(engine) => (Place::Engine(engine), format!("a service of {engine}")),
                None if is_web => (Place::App(app.clone()), format!("WebKit content of {app}")),
                None => (Place::App(app.clone()), format!("a service of {app}")),
            },
            Place::Engine(engine) => (Place::Engine(engine), format!("a service of {engine}")),
            Place::AnotherOverterm => {
                (Place::AnotherOverterm, "a service of another Overterm".to_owned())
            }
            Place::Pane(tag) => (Place::Pane(tag), "a service of a process in its tab".to_owned()),
            Place::System => {
                let name = self.snapshot.name(above);
                let known = system_agent(name).unwrap_or(name);
                (Place::System, format!("a service of {known}"))
            }
            Place::OtherUser | Place::Elsewhere | Place::LeftBehind => return None,
        };
        let tab = owner.tab.filter(|_| matches!(place, Place::Pane(_)));
        Some(Owner { tab, ..Owner::because(place, reason) })
    }

    /// One that started later than what it is responsible for, which is rare:
    /// it isn't placed yet.
    fn responsible(&self, id: Id) -> Option<Owner> {
        let process = self.snapshot.table.get(id)?;
        if process.pid() == self.context.app || self.helper(process).is_some() {
            return Some(Owner::new(Place::Overterm, None));
        }
        let facts = self.snapshot.facts.get(&id).map(|facts| &**facts);
        let is_system = facts.is_some_and(|facts| is_system(process, facts, self.snapshot));
        self.app(process, facts).or(is_system.then(|| Owner::new(Place::System, None)))
    }

    /// What a child has from its parent: never a pane, those are placed
    /// already.
    fn inherited(&self, process: &Process) -> Option<Owner> {
        let parent = self.snapshot.table.parent(process.id).filter(|parent| parent.pid() > 1)?;
        let owner = self.owners.get(&parent.id)?;
        match owner.place {
            // Its children that aren't helpers are panes'.
            Place::Overterm if parent.pid() == self.context.app => None,
            Place::App(_)
            | Place::Engine(_)
            | Place::Overterm
            | Place::AnotherOverterm
            | Place::System => {
                let from_pane = owner.marks.from_pane;
                let mut child = Owner::new(owner.place.clone(), owner.reason.clone());
                child.tab = owner.tab.filter(|_| from_pane);
                child.marks.from_pane = from_pane;
                Some(child)
            }
            Place::LeftBehind => {
                Some(Owner { marks: Marks::default(), pane_role: None, ..owner.clone() })
            }
            Place::Pane(_) | Place::OtherUser | Place::Elsewhere => None,
        }
    }

    fn system(&mut self, process: &Process, facts: Option<&Facts>) -> Option<Owner> {
        let facts = facts?;
        if !is_system(process, facts, self.snapshot) {
            return None;
        }
        let known = facts.program.words.system_agent;
        let reason = known
            .map(|known| self.system_reasons.entry(known).or_insert_with(|| known.into()).clone());
        Some(Owner::new(Place::System, reason))
    }

    fn other_user(&self, process: &Process) -> Owner {
        let user = process.users.effective;
        Owner::new(Place::OtherUser, self.snapshot.users.get(&user).cloned())
    }

    fn elsewhere(&self, process: &Process) -> Arc<str> {
        if let Some(terminal) = process.terminal {
            return match self.snapshot.terminals.get(&terminal) {
                Some(name) => format!("in another terminal ({name})").into(),
                None => "in another terminal".into(),
            };
        }
        if self.snapshot.is_adopted(process.id) {
            return self.alone.clone();
        }
        let start = if self.snapshot.os == Os::Windows { "" } else { "no terminal, " };
        match self.snapshot.table.parent(process.id) {
            Some(parent) => format!("{start}parent {}", self.snapshot.name(parent.id)).into(),
            None => self.alone.clone(),
        }
    }
}

/// Narrow on purpose. macOS: Apple's own from its own folders, started by
/// launchd, and nobody's service; where that wasn't answered, it isn't known
/// to be nobody's. Linux: the kernel's own threads. Windows says nothing of
/// it.
fn is_system(process: &Process, facts: &Facts, snapshot: &Snapshot) -> bool {
    let words = &facts.program.words;
    match snapshot.os {
        Os::Mac => {
            if !facts.program.signing.is_some_and(|signing| signing.system) {
                return false;
            }
            if words.system_agent.is_some() {
                return true;
            }
            let from_launchd = process.parent == 1 || process.pid() == 1;
            let could_be_an_apps = process.is_own(snapshot.user)
                && facts.responsible == Responsible::Unread
                && words.is_service;
            words.is_system_path
                && from_launchd
                && facts.responsible.id().is_none()
                && !could_be_an_apps
        }
        // `kthreadd` is 2, and they are all its children.
        Os::Linux => process.pid() == 2 || process.parent == 2,
        Os::Windows => false,
    }
}

fn role(process: &Process, facts: Option<&Facts>) -> Role {
    match facts {
        Some(facts) => match facts.program.words.role {
            Role::Build | Role::Other if facts.listens_on_tcp() => Role::Server,
            role => role,
        },
        None => Role::of(&process.short_name, None, false),
    }
}

fn marks(process: &Process) -> Marks {
    Marks {
        nohup: process.ignores_hang_up,
        setsid: process.session_leader && process.terminal.is_none(),
        ..Marks::default()
    }
}

fn left_owner(process: &Process, sign: Arc<Sign>) -> Owner {
    let mut owner = Owner::because(Place::LeftBehind, sign.reason());
    owner.certainty = sign.certainty();
    owner.marks = marks(process);
    owner.tab = sign.tab();
    owner.left_behind = Some(sign);
    owner
}

#[cfg(test)]
mod tests;
