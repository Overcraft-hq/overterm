//! The list of ports: who listens on each, who can reach it, and what is
//! surprising about it.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::net::IpAddr;
use std::sync::Arc;

use crate::column::{Column, MISSING};
use crate::context::{Context, Published, Tab, TabId, Title};
use crate::list::Scope;
use crate::owner::{Place, is_published};
use crate::process::{Id, Os};
use crate::row::{Calendar, Note, Row};
use crate::snapshot::Snapshot;
use crate::sockets::{Families, Foreign, Protocol, Socket};
use crate::text::{bytes, count, file_name, folder_name};

mod collisions;
mod connections;
mod known;
mod launchd;
mod others;
mod reach;
mod step;
mod typed;

pub use collisions::Collision;
pub use known::KnownHolder;
pub use launchd::{
    Domain, HeldSocket, Job, JobFile, Services, SocketEntry, is_plain_label, job_process, read_job,
    runs,
};
pub use others::{
    Asked, Expected, NETTOP, NETTOP_ARGUMENTS, Others, Outcome, expected, read_nettop,
};
pub use reach::{Listening, Reach, holders, listening, tab_holding};
pub use step::{AIR_PLAY_SETTINGS, OtherHolder, Plan, Step, changed};
pub(crate) use typed::Forwards;

use collisions::find;
use known::{is_system_file, known};
use reach::{Bound, url};

/// Who has a port.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum PortOwner {
    /// It publishes it; an engine has the socket.
    Container {
        name: String,
        project: Option<String>,
    },
    /// A port-forward of Overterm's.
    Forward(String),
    /// A database connection's.
    Tunnel(String),
    /// Where agents reach Overterm.
    Bridge,
    Pane,
    Overterm,
    AnotherOverterm,
    /// An engine's own, for a container on the computer's network.
    Engine(&'static str),
    Known(KnownHolder),
    /// A launchd job of the user's.
    Service(Job),
    /// launchd itself, for a job that starts when somebody connects.
    Held(HeldSocket),
    App(Arc<str>),
    System,
    /// Another user's, with the name where it is known.
    OtherUser(Option<Arc<str>>),
    Elsewhere,
    LeftBehind,
}

impl PortOwner {
    /// What the filter's `owner:` calls it.
    pub fn word(&self) -> &'static str {
        match self {
            Self::Container { .. } | Self::Engine(_) => "container",
            Self::Forward(_) => "forward",
            Self::Tunnel(_) => "tunnel",
            Self::Bridge | Self::Overterm | Self::AnotherOverterm => "overterm",
            Self::Pane => "tab",
            Self::Known(holder) => holder.word,
            Self::Service(_) => "service",
            Self::Held(socket) if socket.is_apple() => "macos",
            Self::Held(_) | Self::OtherUser(_) => "system",
            Self::App(_) => "app",
            Self::System => "macos",
            Self::Elsewhere => "elsewhere",
            Self::LeftBehind => "left",
        }
    }

    /// Apps open such ports by the dozen, and nobody looks for them. A server
    /// that the user started never goes under them.
    fn is_folded(&self) -> bool {
        matches!(self, Self::App(_) | Self::System | Self::Known(_))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortKind {
    Listener,
    Connection,
    /// A socket of the file system: its address is a path.
    Unix,
}

/// One holder's sockets on one port, v4 and v6 together, with whoever has the
/// same socket; or one connection.
#[derive(Debug, Clone, PartialEq)]
pub struct PortRow {
    pub id: String,
    pub kind: PortKind,
    pub port: u16,
    /// `None` for a socket of the file system.
    pub protocol: Option<Protocol>,
    /// `*`, `127.0.0.1`, `[::1]`.
    pub address: String,
    pub families: Families,
    pub reach: Reach,
    /// The holder's name; empty where the system doesn't say who it is.
    pub process: String,
    pub holder: Option<Id>,
    /// The others with the same socket.
    pub sharing: Vec<Id>,
    pub owner: PortOwner,
    pub owner_text: String,
    /// The tab it opens in, and the checkout it belongs to.
    pub tab: Option<TabId>,
    pub title: Option<Title>,
    pub checkout: Option<Arc<str>>,
    /// `“web” · shop · main · Claude`.
    pub place: String,
    /// Where a browser finds it.
    pub url: Option<String>,
    /// When the holder started.
    pub since: Option<Id>,
    pub since_text: Option<Arc<str>>,
    /// Connections of this user's to it.
    pub clients: usize,
    /// Connections that wait to be taken, of how many may.
    pub backlog: Option<(u32, u32)>,
    /// `cloudflared (pid 4242)`: a tunnel is connected to it, so that it can
    /// be reached from outside.
    pub published_by: Option<String>,
    pub note: Option<String>,
    pub collisions: Vec<Collision>,
    /// Another user's, with the name where it is known.
    pub user: Option<Arc<str>>,
    /// What a forward that was typed in a terminal leads to.
    pub target: Option<String>,
    /// How many connections this line stands for.
    pub count: usize,
    pub(crate) bound: Vec<Option<IpAddr>>,
    pub(crate) handles: Vec<u64>,
    /// Of an app or the system, in the range that ports are taken from when
    /// none is asked for.
    pub(crate) is_folded: bool,
}

impl PortRow {
    pub(crate) fn new(kind: PortKind, id: String) -> Self {
        Self {
            id,
            kind,
            port: 0,
            protocol: None,
            address: String::new(),
            families: Families::default(),
            reach: Reach::ThisComputer,
            process: String::new(),
            holder: None,
            sharing: Vec::new(),
            owner: PortOwner::Elsewhere,
            owner_text: String::new(),
            tab: None,
            title: None,
            checkout: None,
            place: String::new(),
            url: None,
            since: None,
            since_text: None,
            clients: 0,
            backlog: None,
            published_by: None,
            note: None,
            collisions: Vec::new(),
            user: None,
            target: None,
            count: 1,
            bound: Vec::new(),
            handles: Vec::new(),
            is_folded: false,
        }
    }

    pub fn pid(&self) -> Option<u32> {
        self.holder.map(|id| id.pid)
    }

    /// Another computer can reach it: over the network, or by a tunnel. What
    /// a firewall says of it isn't read.
    pub fn is_exposed(&self) -> bool {
        self.kind == PortKind::Listener
            && (self.reach != Reach::ThisComputer || self.published_by.is_some())
    }

    /// The fold it is under until that is unfolded.
    pub(crate) fn fold(&self) -> Option<PortFold> {
        let is_app = matches!(self.owner, PortOwner::App(_));
        self.is_folded.then_some(if is_app { PortFold::Apps } else { PortFold::Others })
    }

    pub fn is_full(&self) -> bool {
        self.backlog.is_some_and(|(waiting, room)| room > 0 && waiting >= room)
    }

    /// The same page over HTTPS, where the server may have a certificate.
    pub fn https_url(&self) -> Option<String> {
        self.url.as_deref()?.strip_prefix("http://").map(|rest| format!("https://{rest}"))
    }

    pub fn said_reach(&self) -> String {
        match (self.kind, &self.published_by) {
            (PortKind::Unix, _) => "This computer · socket file".to_owned(),
            (_, Some(tunnel)) => format!("published by {tunnel}"),
            (PortKind::Connection, _) if self.reach != Reach::ThisComputer => "Network".to_owned(),
            _ => self.reach.words(&self.address),
        }
    }

    /// For one that a tunnel publishes.
    pub const PUBLISHED: &str = "Bound to this computer alone, but a tunnel client is connected \
                                 to it: whoever reaches the tunnel reaches it — for ngrok or \
                                 cloudflared, the internet. Its outside address isn’t read here.";

    pub fn said_protocol(&self) -> String {
        self.protocol.map_or_else(|| "unix".to_owned(), |protocol| protocol.to_string())
    }

    pub fn said_families(&self) -> &'static str {
        match (self.families.v4, self.families.v6) {
            (true, true) => "v4 + v6",
            (true, false) => "v4",
            (false, true) => "v6",
            (false, false) => "",
        }
    }

    /// The same for an agent: without the address, and without the name of
    /// what publishes it.
    pub(crate) fn plain_reach(&self) -> &'static str {
        match self.reach {
            _ if self.published_by.is_some() => "published by a tunnel",
            Reach::ThisComputer => "This computer",
            Reach::Network => "Network",
            Reach::Address => "one address",
        }
    }

    /// Its URL for an agent: none where it would have the computer's address
    /// in the network.
    pub(crate) fn plain_url(&self) -> Option<&str> {
        self.url.as_deref().filter(|_| self.reach != Reach::Address)
    }

    pub(crate) fn said_name(&self) -> &str {
        if self.process.is_empty() { "a process the system doesn’t name" } else { &self.process }
    }

    /// `acme-master +2 holders`.
    pub fn said_process(&self) -> String {
        match self.sharing.len() {
            _ if self.process.is_empty() => "—".to_owned(),
            0 => self.process.clone(),
            others => format!("{} +{}", self.process, count(others, "holder", "holders")),
        }
    }

    /// What a screen reader says of it.
    pub fn spoken(&self) -> String {
        let mut words = vec![match self.kind {
            PortKind::Unix => format!("unix socket {}", self.address),
            PortKind::Connection => format!("connection to :{}", self.port),
            PortKind::Listener => format!(":{} {}", self.port, self.said_protocol()),
        }];
        words.push(match self.sharing.len() {
            0 => self.said_name().to_owned(),
            _ => self.said_process(),
        });
        words.extend(self.pid().map(|pid| format!("pid {pid}")));
        if !self.owner_text.is_empty() && self.owner != PortOwner::Pane {
            words.push(self.owner_text.clone());
        }
        words.push(self.said_reach());
        words.extend(self.title.as_ref().map(|title| format!("in {}", title.quoted())));
        words.extend(self.note.clone());
        words.join(", ")
    }
}

/// A row's tab, checkout, branch and agent; of one in no tab, whose it is.
pub(crate) fn place_of(row: &Row) -> String {
    let Some(title) = &row.title else { return row.place.clone() };
    let agent = row.agent().map(|agent| agent.name().to_owned());
    [
        Some(title.quoted()),
        row.checkout.as_deref().map(str::to_owned),
        row.branch.as_deref().map(str::to_owned),
        agent,
    ]
    .into_iter()
    .flatten()
    .collect::<Vec<_>>()
    .join(" · ")
}

/// A running container, as the Docker page has it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Container {
    pub id: String,
    pub name: String,
    /// Its Compose project, and the folder that has it.
    pub project: Option<String>,
    pub folder: Option<String>,
    /// 100 is one core. `None` until it was read.
    pub cpu: Option<f64>,
    pub memory: Option<u64>,
}

impl Container {
    /// The words of a column. What is a process's alone is empty.
    pub fn cell(&self, column: Column) -> String {
        let number = |known: Option<String>| known.unwrap_or_else(|| MISSING.to_owned());
        match column {
            Column::Name => self.name.clone(),
            Column::Cpu => number(self.cpu.map(|cpu| format!("{cpu:.1}"))),
            Column::Memory => number(self.memory.map(bytes)),
            _ => String::new(),
        }
    }
}

/// What launchd was told, on macOS.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Launchd {
    pub jobs: Vec<JobFile>,
    pub sockets: Vec<HeldSocket>,
}

/// Ports of apps and of the system that nobody asked for by number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum PortFold {
    Apps,
    /// Those of the system's and of other users.
    Others,
}

impl PortFold {
    /// `2 ephemeral listeners of your apps`.
    pub fn title(self, number: usize) -> String {
        let whose = match self {
            Self::Apps => "of your apps",
            Self::Others => "of the system and other users",
        };
        format!("{} {whose}", count(number, "ephemeral listener", "ephemeral listeners"))
    }
}

/// `3000`, `:3000`, `5353/udp`, as a person types a port.
pub fn typed(text: &str) -> Option<(u16, Protocol)> {
    let text = text.trim();
    let (port, protocol) = match text.split_once('/') {
        Some((port, protocol)) if protocol.eq_ignore_ascii_case("udp") => (port, Protocol::Udp),
        Some((port, protocol)) if protocol.eq_ignore_ascii_case("tcp") => (port, Protocol::Tcp),
        Some(_) => return None,
        None => (text, Protocol::Tcp),
    };
    let port = port.strip_prefix(':').unwrap_or(port);
    let is_number = port.bytes().all(|byte| byte.is_ascii_digit());
    let port = port.parse().ok().filter(|port| is_number && *port != 0)?;
    Some((port, protocol))
}

/// What the list is made with, besides the reading.
pub(crate) struct Inputs<'a> {
    pub snapshot: &'a Snapshot,
    pub context: &'a Context,
    pub containers: &'a [Container],
    pub launchd: &'a Launchd,
    pub others: &'a Others,
    pub scope: &'a Scope,
    pub calendar: &'a Calendar,
    /// Everybody's, and not only this user's.
    pub everyone: bool,
    pub connections: bool,
    pub unix: bool,
}

/// Every listener, whatever is folded, and the connections.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Ports {
    pub listeners: Vec<PortRow>,
    pub connections: Vec<PortRow>,
    /// Connections past the most that are listed.
    pub dropped: usize,
}

/// `rows`: those of the scope.
pub(crate) fn ports(rows: &[Arc<Row>], inputs: &Inputs) -> Ports {
    let by_id: HashMap<Id, &Row> = rows.iter().map(|row| (row.id(), &**row)).collect();
    let mut own: Vec<&Row> = rows
        .iter()
        .map(|row| &**row)
        .filter(|row| row.is_own && !row.sockets().is_empty())
        .collect();
    own.sort_by_key(|row| row.id());

    let mut listeners = holders_of(&own, inputs);
    for row in &mut listeners {
        if let Some(process) = row.holder.and_then(|id| by_id.get(&id)) {
            inputs.attribute(row, process);
        }
    }
    let unseen = inputs.unseen(&listeners);
    listeners.extend(unseen);
    listeners.extend(inputs.others());

    let connections = connections::of(&own, inputs.connections);
    for row in &mut listeners {
        let ends = || row.holder.iter().chain(&row.sharing).map(|id| (*id, row.port));
        let clients = ends().filter_map(|end| connections.clients.get(&end)).sum();
        let tunnel = ends().find_map(|end| connections.tunnels.get(&end)).cloned();
        row.published_by = tunnel.filter(|_| row.reach == Reach::ThisComputer);
        row.clients = clients;
    }
    let mut found = find(&listeners);
    for row in &mut listeners {
        if let Some(said) = found.remove(&row.id) {
            row.note = said.first().map(|(_, sentence)| sentence.clone());
            row.collisions = said.into_iter().map(|(kind, _)| kind).collect();
        } else if let PortOwner::Known(holder) = &row.owner {
            row.note = Some(holder.note.clone());
        } else if let Some(process) = row.holder.and_then(|id| by_id.get(&id)) {
            row.note = Note::of_port(&process.notes, row.port);
        }
        row.is_folded = row.port >= inputs.snapshot.constants.first_ephemeral_port
            && row.tab.is_none()
            && row.owner.is_folded();
    }
    if inputs.unix {
        listeners.extend(inputs.unix(&own));
    }
    Ports { listeners, connections: connections.rows, dropped: connections.dropped }
}

/// A row for a holder and a port. A process whose sockets are all an older
/// one's is a holder more of that one's row. What an engine has on one number
/// for two containers is a row each.
fn holders_of(own: &[&Row], inputs: &Inputs) -> Vec<PortRow> {
    type Port<'a> = (Protocol, u16, Option<&'a str>);
    let mut found: Vec<PortRow> = Vec::new();
    let mut by_port: HashMap<Port, Vec<usize>> = HashMap::new();
    for process in own {
        let mut ports: BTreeMap<Port, Vec<&Socket>> = BTreeMap::new();
        for socket in process.sockets().iter().filter(|socket| socket.is_listener()) {
            let Some(protocol) = socket.protocol() else { continue };
            let published = inputs.context.published.iter().find(|one| is_published(socket, one));
            let container = published.map(|one| one.container.as_str());
            ports.entry((protocol, socket.local_port, container)).or_default().push(socket);
        }
        for (port, sockets) in ports {
            let mut handles: Vec<u64> =
                sockets.iter().map(|socket| socket.handle).filter(|handle| *handle != 0).collect();
            handles.sort_unstable();
            handles.dedup();
            let has_all = |row: &PortRow| handles.iter().all(|one| row.handles.contains(one));
            let rows = by_port.entry(port).or_default();
            let shared = rows.iter().find(|at| !handles.is_empty() && has_all(&found[**at]));
            if let Some(at) = shared {
                found[*at].sharing.push(process.id());
                continue;
            }
            rows.push(found.len());
            let (protocol, number, container) = port;
            let suffix = container.map(|name| format!("@{name}")).unwrap_or_default();
            let id = format!("{}:{protocol}:{number}{suffix}", process.id());
            let backlog = sockets.iter().find_map(|socket| Some((socket.waiting?, socket.room?)));
            found.push(PortRow {
                process: process.name().to_owned(),
                holder: Some(process.id()),
                since: Some(process.id()),
                since_text: Some(process.started_text.clone()),
                backlog: backlog.filter(|(_, room)| *room > 0),
                handles,
                ..listener(id, protocol, number, &sockets)
            });
        }
    }
    found
}

fn listener(id: String, protocol: Protocol, port: u16, sockets: &[&Socket]) -> PortRow {
    let Bound { address, reach, families, host } = Bound::of_sockets(sockets.iter().copied());
    PortRow {
        port,
        protocol: Some(protocol),
        address,
        families,
        reach,
        url: url(protocol, host.as_deref(), port),
        bound: sockets.iter().map(|socket| socket.local).collect(),
        ..PortRow::new(PortKind::Listener, id)
    }
}

impl Inputs<'_> {
    /// Whose `row` is, which `process` holds: the first that fits.
    fn attribute(&self, row: &mut PortRow, process: &Row) {
        let context = self.context;
        let id = process.id();
        row.tab = process.tab;
        row.title.clone_from(&process.title);
        row.checkout.clone_from(&process.checkout);
        row.place = place_of(process);
        let sockets = || {
            process.sockets().iter().filter(|socket| {
                socket.is_listener()
                    && socket.local_port == row.port
                    && (row.handles.is_empty() || row.handles.contains(&socket.handle))
            })
        };
        let published =
            context.published.iter().find(|one| sockets().any(|socket| is_published(socket, one)));
        if let Some(published) = published {
            self.container(row, published);
            row.owner_text += &format!(" · via {}", row.process);
            return;
        }
        let is_forward =
            |one: &&crate::context::Forward| one.pid == Some(id.pid) && one.port == row.port;
        if let Some(forward) = context.forwards.iter().find(is_forward) {
            row.owner = PortOwner::Forward(forward.target.clone());
            row.owner_text = format!("port-forward → {}", forward.target);
            if let Some(tab) = forward.tab {
                row.tab = Some(tab);
                row.title = context.tab(tab).map(|tab| tab.title.clone());
                let from = row.title.as_ref().map(|title| format!("from {}", title.quoted()));
                row.place = from.unwrap_or_default();
            }
            if forward.https {
                row.url = row.https_url();
            }
            return;
        }
        let is_tunnel = |one: &&crate::context::Tunnel| one.pid == id.pid && one.port == row.port;
        if let Some(tunnel) = context.tunnels.iter().find(is_tunnel) {
            row.owner = PortOwner::Tunnel(tunnel.name.clone());
            row.owner_text = format!("the database tunnel “{}”", tunnel.name);
            row.url = None;
            return;
        }
        if id.pid == context.app && context.bridge_port == Some(row.port) {
            row.owner = PortOwner::Bridge;
            row.owner_text = "Overterm — the agents’ MCP bridge".to_owned();
            row.url = None;
            return;
        }
        let place = process.owner.as_ref().map_or(&Place::Elsewhere, |owner| &owner.place);
        let because = |or: &str| {
            let reason = process.owner.as_ref().and_then(|owner| owner.reason.as_deref());
            reason.unwrap_or(or).to_owned()
        };
        (row.owner, row.owner_text) = match place {
            Place::Pane(_) => {
                let title = row.title.clone().unwrap_or_default().quoted();
                let text = match process.agent() {
                    Some(agent) => format!("{} in {title}", agent.name()),
                    None => title,
                };
                (PortOwner::Pane, text)
            }
            Place::Overterm => (PortOwner::Overterm, because("Overterm")),
            Place::AnotherOverterm => (PortOwner::AnotherOverterm, because("another Overterm")),
            Place::Engine(name) => {
                (PortOwner::Engine(name), format!("{name}’s engine — host network"))
            }
            Place::LeftBehind => (PortOwner::LeftBehind, because("left behind")),
            place => self.outside(row, process, place),
        };
        if matches!(row.owner, PortOwner::Pane | PortOwner::Elsewhere | PortOwner::LeftBehind) {
            let command = process.facts.as_ref().and_then(|facts| facts.command());
            if let Some(target) = command.and_then(|command| command.reached(row.port)) {
                row.target = Some(target.to_owned());
                if !row.owner_text.is_empty() {
                    row.owner_text += " · ";
                }
                row.owner_text += target;
            }
        }
    }

    /// Of a process that no part of Overterm knows. The system's own first,
    /// which launchd runs too; then a job, which has a stop of its own.
    fn outside(&self, row: &PortRow, process: &Row, place: &Place) -> (PortOwner, String) {
        let id = process.id();
        let holder = self
            .known(process.path(), row)
            .filter(|holder| !holder.is_system || is_system_file(id, self.snapshot));
        let job = || {
            let markers = process.facts.as_ref().and_then(|facts| facts.markers());
            let service = markers.and_then(|markers| markers.service.as_deref());
            service.and_then(Job::of_service).or_else(|| {
                Job::of_program(process.path()?, process.process.parent, &self.launchd.jobs)
            })
        };
        let job = if self.snapshot.os == Os::Mac { job() } else { None };
        match (holder, job) {
            (Some(holder), None) => {
                let name = holder.name.clone();
                (PortOwner::Known(holder), name)
            }
            (Some(holder), Some(_)) if holder.is_system => {
                let name = holder.name.clone();
                (PortOwner::Known(holder), name)
            }
            (_, Some(job)) => {
                let title = job.title();
                (PortOwner::Service(job), title)
            }
            (None, None) => match place {
                Place::App(name) => (PortOwner::App(name.clone()), name.to_string()),
                Place::System => (PortOwner::System, system_name(self.snapshot.os).to_owned()),
                Place::OtherUser => {
                    (PortOwner::OtherUser(Some(process.user.clone())), process.user.to_string())
                }
                _ => (PortOwner::Elsewhere, "yours elsewhere".to_owned()),
            },
        }
    }

    fn known(&self, path: Option<&str>, row: &PortRow) -> Option<KnownHolder> {
        let os = self.snapshot.os;
        path.and_then(|path| known(file_name(path), row.port, os))
            .or_else(|| known(&row.process, row.port, os))
    }

    fn container(&self, row: &mut PortRow, published: &Published) {
        let (name, project) = (published.container.clone(), published.project.clone());
        let of = project.as_ref().map(|project| format!(" · {project}")).unwrap_or_default();
        row.owner_text = format!("container {name}{of}");
        row.owner = PortOwner::Container { name, project };
        if let Some(folder) = self.folder(published) {
            row.checkout = Some(folder_name(folder).into());
            row.place = folder_name(folder).to_owned();
            let shows = |tab: &&Tab| tab.checkout.as_deref() == Some(folder.trim_end_matches('/'));
            if let Some(tab) = self.context.tabs.iter().find(shows) {
                row.tab = Some(tab.id);
                row.title = Some(tab.title.clone());
            }
        }
    }

    /// The folder of its Compose project.
    fn folder(&self, published: &Published) -> Option<&str> {
        let containers = || self.containers.iter();
        let own = containers().find(|one| one.name == published.container);
        own.and_then(|one| one.folder.as_deref()).or_else(|| {
            let project = published.project.as_ref()?;
            containers()
                .filter(|one| one.project.as_ref() == Some(project))
                .find_map(|one| one.folder.as_deref())
        })
    }

    /// Published ports whose holder isn't seen: a row of the container's own,
    /// wherever its checkout is in the scope.
    fn unseen(&self, listeners: &[PortRow]) -> Vec<PortRow> {
        let context = self.context;
        let held: HashSet<(Protocol, u16, &str)> = listeners
            .iter()
            .filter_map(|row| match &row.owner {
                PortOwner::Container { name, .. } => Some((row.protocol?, row.port, &**name)),
                _ => None,
            })
            .collect();
        let mut found: Vec<PortRow> = Vec::new();
        for published in &context.published {
            let Published { container, port, protocol, .. } = published;
            if held.contains(&(*protocol, *port, container)) {
                continue;
            }
            let folder = self.folder(published);
            let is_in = match self.scope {
                Scope::Computer => true,
                Scope::Tab(_) => false,
                Scope::AllTabs => {
                    folder.is_some_and(|folder| context.open_checkouts().contains(folder))
                }
                Scope::Checkout(checkout) => folder == Some(checkout),
            };
            if !is_in {
                continue;
            }
            // Published on every address of both families is one row.
            let is_also = |address: &str| {
                context.published.iter().any(|other| {
                    other.address == address
                        && other.container == *container
                        && other.port == *port
                        && other.protocol == *protocol
                })
            };
            let is_wild = matches!(&*published.address, "0.0.0.0" | "::");
            let address = if is_wild && is_also("0.0.0.0") && is_also("::") {
                ""
            } else {
                &published.address
            };
            let id = format!("container:{container}:{protocol}:{address}:{port}");
            if found.iter().any(|row| row.id == id) {
                continue;
            }
            let (bound, ends) = Bound::published(address);
            let mut row = PortRow {
                port: *port,
                protocol: Some(*protocol),
                address: bound.address,
                families: bound.families,
                reach: bound.reach,
                process: container.clone(),
                url: url(*protocol, bound.host.as_deref(), *port),
                bound: ends.into_iter().map(|(address, _)| address).collect(),
                ..PortRow::new(PortKind::Listener, id)
            };
            self.container(&mut row, published);
            row.owner_text += " · via the engine";
            found.push(row);
        }
        found
    }

    /// What other users' processes listen on. This user's own are read from
    /// the processes themselves, which say every holder.
    fn others(&self) -> Vec<PortRow> {
        if !self.everyone || *self.scope != Scope::Computer {
            return Vec::new();
        }
        let snapshot = self.snapshot;
        let (listeners, at) = self.others.listeners(snapshot);
        type Holder = (Option<Id>, Option<Arc<str>>);
        let mut found: BTreeMap<(Holder, Protocol, u16), Vec<&Foreign>> = BTreeMap::new();
        for listener in listeners.iter().filter(|listener| listener.socket.is_listener()) {
            let Some(protocol) = listener.socket.protocol() else { continue };
            if self.context.published.iter().any(|one| is_published(&listener.socket, one)) {
                // A row of the container's own.
                continue;
            }
            let process = match listener.pid {
                Some(pid) => {
                    let Some(process) = snapshot.table.with_pid(pid) else { continue };
                    // One that started since has the number of one that ended.
                    if process.is_own(snapshot.user) || snapshot.wall_of(process.id) > at {
                        continue;
                    }
                    Some(process)
                }
                None => None,
            };
            let user = process.map(|process| process.users.effective).or(listener.user);
            let user = user.map(|user| match snapshot.users.get(&user) {
                Some(name) => name.clone(),
                None => user.0.to_string().into(),
            });
            let holder = (process.map(|process| process.id), user);
            found.entry((holder, protocol, listener.socket.local_port)).or_default().push(listener);
        }
        found
            .into_iter()
            .map(|(((holder, user), protocol, port), listeners)| {
                let whose = match (holder, &user) {
                    (Some(id), _) => id.to_string(),
                    (None, Some(user)) => format!("user:{user}"),
                    (None, None) => "nobody".to_owned(),
                };
                let sockets: Vec<&Socket> = listeners.iter().map(|one| &one.socket).collect();
                let named = listeners.iter().find_map(|one| one.name.clone());
                let process = match holder.map(|id| snapshot.name(id)) {
                    Some(name) if !name.is_empty() => name.to_owned(),
                    _ => named.unwrap_or_default(),
                };
                let started = holder.map(|id| self.calendar.started(snapshot.wall_of(id)));
                let mut row = PortRow {
                    process,
                    holder,
                    since: holder,
                    since_text: started.map(Into::into),
                    place: user.as_ref().map(|user| format!("{user}’s")).unwrap_or_default(),
                    user,
                    ..listener(format!("other:{whose}:{protocol}:{port}"), protocol, port, &sockets)
                };
                self.attribute_other(&mut row);
                row
            })
            .collect()
    }

    fn attribute_other(&self, row: &mut PortRow) {
        let snapshot = self.snapshot;
        let user = row.user.clone();
        let path =
            row.holder.and_then(|id| snapshot.program(id)).and_then(|one| one.path.as_deref());
        if snapshot.os == Os::Mac
            && row.pid() == Some(1)
            && let Some(protocol) = row.protocol
            && let Some(socket) = HeldSocket::on(row.port, protocol, &self.launchd.sockets)
        {
            row.note = Some(socket.sentence(snapshot.user));
            if socket.domain == Domain::Mine {
                row.owner_text = format!("launchd, for your job {}", socket.label);
                row.owner = PortOwner::Service(Job { label: socket.label });
            } else {
                let mine = socket.shared_with.as_ref();
                let or = mine.map(|mine| format!(" or your job {mine}")).unwrap_or_default();
                row.owner_text = format!("launchd — {}{or}", socket.label);
                row.owner = PortOwner::Held(socket);
            }
        } else if let Some(holder) = self.known(path, row) {
            row.owner_text.clone_from(&holder.name);
            row.owner = PortOwner::Known(holder);
        } else if row.holder.is_some_and(|id| {
            let signing = snapshot.program(id).and_then(|program| program.signing);
            signing.is_some_and(|signing| signing.system)
        }) {
            row.owner_text = system_name(snapshot.os).to_owned();
            row.owner = PortOwner::System;
        } else {
            row.owner_text = user.as_deref().unwrap_or("another user").to_owned();
            row.owner = PortOwner::OtherUser(user);
        }
    }

    /// The file system's sockets that this user's processes listen on.
    fn unix(&self, own: &[&Row]) -> Vec<PortRow> {
        let mut found: Vec<PortRow> = Vec::new();
        let mut by_handle: HashMap<u64, usize> = HashMap::new();
        for process in own {
            let mut seen = HashSet::new();
            for socket in process.sockets().iter().filter(|socket| socket.is_unix_listener()) {
                let Some(path) = socket.path.as_deref().filter(|path| seen.insert(*path)) else {
                    continue;
                };
                if socket.handle != 0 {
                    if let Some(at) = by_handle.get(&socket.handle) {
                        found[*at].sharing.push(process.id());
                        continue;
                    }
                    by_handle.insert(socket.handle, found.len());
                }
                let mut row = PortRow {
                    address: path.to_owned(),
                    process: process.name().to_owned(),
                    holder: Some(process.id()),
                    since: Some(process.id()),
                    since_text: Some(process.started_text.clone()),
                    ..PortRow::new(PortKind::Unix, format!("unix:{}:{path}", process.id()))
                };
                self.attribute(&mut row, process);
                found.push(row);
            }
        }
        found
    }
}

fn system_name(os: Os) -> &'static str {
    match os {
        Os::Mac => "macOS",
        Os::Linux => "the system",
        Os::Windows => "Windows",
    }
}

#[cfg(test)]
mod tests;
