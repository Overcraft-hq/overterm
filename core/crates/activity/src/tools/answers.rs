//! The answers, each made from one reading.
//!
//! Inside the checkout that asks, an agent reads masked commands, ports, URLs,
//! titles, use. Of anything outside it: names, pids, whose, ports, and the
//! name of the checkout's folder; other apps are only added up. Never a value
//! from an environment, an address in the network, or the home folder.
//!
//! What Overterm says is in fields of its own (`class`, `advice`, `note`,
//! `state`); what another program wrote is in others, masked, on one line, cut.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use serde_json::{Value, json};

use super::{Object, PortScope, Request};
use crate::context::TabId;
use crate::left_behind::Sign;
use crate::list::{LeftIn, Scope};
use crate::owner::{Certainty, Owner, PaneRole, Place};
use crate::page::{Beside, Census, Page, View};
use crate::ports::{Collision, Others, PortKind, PortOwner, PortRow, Reach};
use crate::process::{Id, Os};
use crate::ring::Key;
use crate::role::Role;
use crate::row::{Note, Row};
use crate::sockets::Protocol;
use crate::text::{ForAgents, folder_name, with_folder};

/// The pane that asks. Everything is answered from where it is.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub pane: Arc<str>,
    pub tab: TabId,
    /// Without one, only its own tab is inside.
    pub checkout: Option<String>,
}

/// Ports that New Task keeps for a checkout: `PORT` is the first, the
/// variables are the next ones in their order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortBlock {
    pub checkout: String,
    pub name: String,
    pub first: u16,
    pub size: u16,
    pub variables: Vec<String>,
}

impl PortBlock {
    fn last(&self) -> u16 {
        self.first.saturating_add(self.size.saturating_sub(1))
    }

    fn named(&self) -> impl Iterator<Item = (&str, u16)> {
        let ports = self.first.saturating_add(1)..=self.last();
        self.variables.iter().map(String::as_str).zip(ports)
    }

    fn variable(&self, port: u16) -> Option<&str> {
        let mut all = std::iter::once(("PORT", self.first)).chain(self.named());
        all.find(|(_, its)| *its == port).map(|(name, _)| name)
    }
}

/// What the answers are made from.
#[derive(Clone, Copy)]
pub struct Scene<'a> {
    pub caller: &'a Caller,
    pub census: &'a Census,
    pub beside: &'a Beside,
    pub blocks: &'a [PortBlock],
    pub words: ForAgents<'a>,
    /// A test run lists its own tabs alone.
    pub is_isolated: bool,
}

/// The most entries of a list. The rest is counted.
const LISTED: usize = 200;
const COMMAND: usize = 240;
const REASON: usize = 200;

impl Scene<'_> {
    /// The answer as JSON, its fields always in the same order. `None` for a
    /// request that isn't a question.
    pub fn answer(&self, request: &Request) -> Option<String> {
        let view = View {
            scope: Scope::Computer,
            everyone: true,
            is_isolated: self.is_isolated,
            ..View::default()
        };
        let page = Page::new(self.census, &view, self.beside);
        let rows = page.rows.iter().map(|row| (row.id(), &**row)).collect();
        let listeners: Vec<&PortRow> =
            page.listeners.iter().filter(|row| row.kind == PortKind::Listener).collect();
        let answers = Answers { scene: *self, page: &page, rows, listeners };
        let answer = match *request {
            Request::PortHolder { port, protocol } => answers.port_holder(port, protocol),
            Request::PortList { scope, protocol } => answers.port_list(scope, protocol),
            Request::Mine => answers.mine(),
            Request::LeftBehind { all } => answers.left_behind(all),
            Request::Busiest { by_memory, limit } => answers.busiest(by_memory, limit),
            Request::Stop { .. } => return None,
        };
        Some(Value::from(answer).to_string())
    }
}

struct Answers<'a> {
    scene: Scene<'a>,
    page: &'a Page,
    rows: HashMap<Id, &'a Row>,
    listeners: Vec<&'a PortRow>,
}

/// Where.
impl Answers<'_> {
    fn holder(&self, port: &PortRow) -> Option<&Row> {
        self.rows.get(&port.holder?).copied()
    }

    fn is_in_pane(&self, row: Option<&Row>) -> bool {
        let owner = row.and_then(|row| row.owner.as_ref());
        owner.is_some_and(
            |owner| matches!(&owner.place, Place::Pane(tag) if *tag == self.scene.caller.pane),
        )
    }

    fn is_inside_tab(&self, tab: Option<TabId>) -> bool {
        let caller = self.scene.caller;
        let Some(tab) = tab else { return false };
        tab == caller.tab
            || caller.checkout.is_some() && self.checkout_of_tab(tab) == caller.checkout.as_deref()
    }

    fn checkout_of_tab(&self, tab: TabId) -> Option<&str> {
        self.scene.census.context.tab(tab)?.checkout.as_deref()
    }

    fn left_in(&self, row: &Row) -> Option<Arc<str>> {
        let is_left = row.is_left_behind();
        match is_left.then(|| LeftIn::of(row, &self.scene.census.context))? {
            LeftIn::Checkout(checkout) => Some(checkout),
            _ => None,
        }
    }

    /// In a tab of the caller's checkout, or left behind by one.
    fn is_inside(&self, row: &Row) -> bool {
        let left = self.left_in(row);
        self.is_inside_tab(tab_of(row))
            || left.is_some() && left.as_deref() == self.scene.caller.checkout.as_deref()
    }

    fn is_port_inside(&self, port: &PortRow) -> bool {
        if self.holder(port).is_some_and(|row| self.is_inside(row)) || self.is_inside_tab(port.tab)
        {
            return true;
        }
        // By its project's folder: two clones called `web` are two checkouts.
        let PortOwner::Container { name, project } = &port.owner else { return false };
        let containers = &self.scene.beside.containers;
        let own = containers.iter().find(|one| one.name == *name);
        let folder = own.and_then(|one| one.folder.as_ref()).or_else(|| {
            let with_folder = containers.iter().filter(|one| one.folder.is_some());
            let mut same = with_folder.filter(|one| project.is_some() && one.project == *project);
            same.next()?.folder.as_ref()
        });
        port.tab.is_none()
            && folder.is_some_and(|folder| {
                Some(folder.trim_end_matches('/')) == self.scene.caller.checkout.as_deref()
            })
    }

    /// The name of the checkout's folder that a process outside belongs to.
    fn checkout_name(&self, row: &Row) -> Option<String> {
        let tab = tab_of(row).and_then(|tab| self.checkout_of_tab(tab));
        let left = self.left_in(row);
        tab.or(left.as_deref()).map(|checkout| folder_name(checkout).to_owned())
    }
}

fn tab_of(row: &Row) -> Option<TabId> {
    row.tab.or_else(|| row.owner.as_ref()?.tab)
}

const ELSEWHERE: &str = "yours, outside Overterm's tabs";
const OTHERS: &str = "another user's";

/// Whose, in Overterm's words.
impl Answers<'_> {
    fn system(&self) -> &'static str {
        match self.scene.census.snapshot.os {
            Os::Mac => "macOS",
            Os::Linux => "the system",
            Os::Windows => "Windows",
        }
    }

    fn class(&self, row: &Row) -> &'static str {
        let Some(owner) = &row.owner else {
            return if row.is_own { ELSEWHERE } else { OTHERS };
        };
        match &owner.place {
            Place::Pane(tag) if *tag == self.scene.caller.pane => "your pane",
            Place::Pane(_) if tab_of(row) == Some(self.scene.caller.tab) => {
                "another pane of your tab"
            }
            Place::Pane(_) if self.is_inside(row) => "another tab of your checkout",
            Place::Pane(_) if self.checkout_name(row).is_some() => "another checkout",
            Place::Pane(_) => "another tab",
            Place::Overterm => "Overterm",
            Place::AnotherOverterm => "another Overterm",
            Place::Engine(_) => "container engine",
            Place::App(_) => "app",
            Place::System => self.system(),
            Place::OtherUser => OTHERS,
            Place::Elsewhere => ELSEWHERE,
            Place::LeftBehind => "left behind",
        }
    }

    fn port_class(&self, port: &PortRow) -> String {
        let class = match &port.owner {
            PortOwner::Container { .. } => "container",
            PortOwner::Forward(_) => "Kubernetes port-forward",
            PortOwner::Tunnel(_) => "database tunnel",
            PortOwner::Bridge => "Overterm's MCP bridge",
            PortOwner::Pane => self.holder(port).map_or("not readable", |row| self.class(row)),
            PortOwner::Overterm => "Overterm",
            PortOwner::AnotherOverterm => "another Overterm",
            PortOwner::Engine(_) => "container engine (host network)",
            PortOwner::Known(known) => &known.name,
            PortOwner::Service(_) => "launchd job",
            PortOwner::Held(_) => "launchd, for a system job",
            PortOwner::App(_) => "app",
            PortOwner::System => self.system(),
            PortOwner::OtherUser(_) => OTHERS,
            PortOwner::Elsewhere => ELSEWHERE,
            PortOwner::LeftBehind => "left behind",
        };
        class.to_owned()
    }
}

/// The page's own words name the other holder's tab, which may be outside the
/// checkout.
fn collision(kind: Collision) -> &'static str {
    match kind {
        Collision::Split => {
            "localhost may reach either holder: one listens on IPv4 only, the other on IPv6 only"
        }
        Collision::WildcardBesideSpecific => {
            "another holder listens on the same port on another address"
        }
        Collision::SharedPort => "two servers share this port: connections go to either",
        Collision::KnownHolder => {
            "AirPlay Receiver holds this port too — turned off in System Settings ▸ General ▸ \
             AirDrop & Handoff"
        }
    }
}

fn role(role: PaneRole, process: Role) -> &'static str {
    match (role, process) {
        (PaneRole::Session, _) => "login",
        (PaneRole::Shell, _) => "shell",
        (PaneRole::Foreground, _) => "foreground job",
        (PaneRole::Background, _) => "background job",
        (PaneRole::Agent, _) => "agent",
        (PaneRole::AgentChild, Role::Mcp) => "agent's MCP server",
        (PaneRole::AgentChild, Role::Shell) => "agent's tool shell",
        (PaneRole::AgentChild, Role::Server) => "agent's server",
        (PaneRole::AgentChild, Role::Build) => "agent's build",
        (PaneRole::AgentChild, Role::Other) => "agent's child",
    }
}

fn tenths(number: f64) -> f64 {
    (number * 10.0).round() / 10.0
}

fn megabytes(bytes: u64) -> u64 {
    (bytes + (1 << 19)) >> 20
}

/// One process, one listener.
impl Answers<'_> {
    fn command(&self, text: &str) -> String {
        let checkout = self.scene.caller.checkout.as_deref().filter(|folder| folder.len() > 1);
        let near = checkout.map(|folder| with_folder(folder, ".", text));
        self.scene.words.at_most(COMMAND, near.as_deref().unwrap_or(text))
    }

    fn process(&self, row: &Row, with_usage: bool) -> Object {
        let words = self.scene.words;
        let mut told = Object::new();
        told.insert("name".into(), words.field(row.name()).into());
        told.insert("pid".into(), row.id().pid.into());
        told.insert("start".into(), row.id().start.into());
        told.insert("class".into(), self.class(row).into());
        for (key, ports) in [("ports", &row.ports), ("udp", &row.udp)] {
            if !ports.is_empty() {
                told.insert(key.into(), ports.clone().into());
            }
        }
        if with_usage {
            put(&mut told, "cpu", row.cpu().map(tenths));
            put(&mut told, "footprintMB", row.memory().map(megabytes));
        }
        let owner = row.owner.as_ref();
        if self.is_inside(row) {
            let since = self.scene.census.calendar.clock(row.started);
            told.insert("since".into(), since.into());
            put(&mut told, "command", row.command().map(|text| self.command(text)));
            put(&mut told, "label", row.label().map(|text| words.field(text)));
            put(&mut told, "tab", row.title.as_ref().map(|title| words.field(title.as_str())));
            put(&mut told, "pane", row.pane);
            put(&mut told, "branch", row.branch.as_deref().map(|text| words.field(text)));
            if let Some((owner, pane_role)) =
                owner.and_then(|owner| Some((owner, owner.pane_role?)))
            {
                told.insert("role".into(), role(pane_role, owner.role).into());
                if pane_role == PaneRole::Agent {
                    put(&mut told, "agent", row.agent().map(|agent| agent.name()));
                }
            }
        } else {
            put(&mut told, "checkout", self.checkout_name(row).map(|name| words.field(&name)));
        }
        if let Some(owner) = owner.filter(|_| row.is_left_behind()) {
            told.insert("leftBehind".into(), self.why_left(row, owner).into());
        }
        told
    }

    /// The reason names a closed tab: only for its own checkout.
    fn why_left(&self, row: &Row, owner: &Owner) -> Object {
        let is_certain = owner.certainty == Certainty::Certain;
        let mut told = Object::new();
        told.insert("certainty".into(), if is_certain { "certain" } else { "probably" }.into());
        let sign = owner.left_behind.as_deref();
        if self.is_inside(row) {
            let reason = sign.map(|sign| self.scene.words.at_most(REASON, &sign.reason()));
            put(&mut told, "reason", reason);
        } else {
            let why = match sign {
                Some(Sign::ClosedPane(_)) => "a closed tab's",
                Some(Sign::AgentRun(..)) => "an ended agent run's",
                Some(Sign::EarlierRun(_)) => "an earlier Overterm's",
                Some(Sign::TestRun) => "a test run's",
                Some(Sign::DeadLeader(_)) => "its group's leader is gone",
                None => "left behind",
            };
            told.insert("why".into(), why.into());
        }
        if row.process.ignores_hang_up {
            told.insert("ignoresHangup".into(), true.into());
        }
        told
    }

    fn port(&self, port: &PortRow) -> Object {
        let words = self.scene.words;
        let (holder, is_inside) = (self.holder(port), self.is_port_inside(port));
        let mut told = Object::new();
        told.insert("port".into(), port.port.into());
        told.insert("proto".into(), port.said_protocol().into());
        told.insert("class".into(), self.port_class(port).into());
        let reach = match port.reach {
            Reach::ThisComputer => "This computer",
            Reach::Network => "Network",
            Reach::Address => "one address",
        };
        told.insert("reach".into(), reach.into());
        let families = [(port.families.v4, "v4"), (port.families.v6, "v6")];
        let families: Vec<&str> =
            families.iter().filter(|(has, _)| *has).map(|(_, name)| *name).collect();
        if !families.is_empty() {
            told.insert("families".into(), families.into());
        }
        put(&mut told, "url", port.plain_url());
        if self.is_in_pane(holder) {
            told.insert("yours".into(), true.into());
        }
        if let Some(holder) = holder {
            told.insert("holder".into(), self.process(holder, false).into());
        } else if let Some(id) = port.holder {
            let name = words.field(&port.process);
            told.insert("holder".into(), json!({"name": name, "pid": id.pid}));
        }
        if !port.sharing.is_empty() {
            told.insert("coHolders".into(), port.sharing.len().into());
        }
        match &port.owner {
            PortOwner::Container { name, project } => {
                let mut container = Object::new();
                container.insert("name".into(), words.field(name).into());
                let project = project.as_deref().filter(|_| is_inside);
                put(&mut container, "project", project.map(|name| words.field(name)));
                told.insert("container".into(), container.into());
                let hint = "Docker's docker_ tools say more of a container.";
                told.insert("hint".into(), hint.into());
            }
            PortOwner::Forward(target) if is_inside => {
                told.insert("forwardTo".into(), words.field(target).into());
            }
            PortOwner::Tunnel(name) if is_inside => {
                told.insert("tunnel".into(), words.field(name).into());
            }
            PortOwner::Service(job) => {
                told.insert("service".into(), words.field(&job.title()).into());
            }
            _ => {}
        }
        if !is_inside && holder.is_none() {
            put(&mut told, "checkout", port.checkout.as_deref().map(|name| words.field(name)));
        }
        put(&mut told, "note", port.collisions.first().map(|kind| collision(*kind)));
        told
    }
}

fn put(object: &mut Object, key: &str, value: Option<impl Into<Value>>) {
    if let Some(value) = value {
        object.insert(key.into(), value.into());
    }
}

const TEST_RUN: &str = "A test run lists only its own tabs' processes.";

/// The tools.
impl Answers<'_> {
    fn port_holder(&self, number: u16, protocol: Protocol) -> Object {
        const SERVERS: usize = 20;
        let is_it = |row: &&&PortRow| row.port == number && row.protocol == Some(protocol);
        let held: Vec<&PortRow> = self.listeners.iter().filter(is_it).copied().collect();
        let mut told = Object::new();
        told.insert("port".into(), number.into());
        told.insert("proto".into(), protocol_word(protocol).into());
        let is_own_server = |row: &&&PortRow| {
            row.port != number
                && row.protocol == Some(Protocol::Tcp)
                && self.is_in_pane(self.holder(row))
        };
        let own = self.listeners.iter().filter(is_own_server).take(SERVERS).map(|row| {
            let mut server = Object::new();
            server.insert("port".into(), row.port.into());
            put(&mut server, "url", row.plain_url());
            server.into()
        });
        let own: Vec<Value> = own.collect();
        if !own.is_empty() {
            told.insert("yourServers".into(), own.into());
        }
        if held.is_empty() {
            told.insert("state".into(), "not listed".into());
            told.insert("yours".into(), false.into());
            told.insert("advice".into(), self.not_listed(number).into());
            return told;
        }
        let is_yours = held.iter().any(|row| self.is_in_pane(self.holder(row)));
        told.insert("state".into(), "held".into());
        told.insert("yours".into(), is_yours.into());
        let holders: Vec<Value> = held.iter().map(|row| self.port(row).into()).collect();
        told.insert("holders".into(), holders.into());
        put(&mut told, "url", held.iter().find_map(|row| row.plain_url()));
        let ask = format!("Ask the person before freeing :{number}, or use another port.");
        let is_container = |row: &&PortRow| matches!(row.owner, PortOwner::Container { .. });
        let advice = if is_yours {
            format!("Yours: a process of your own pane holds :{number}.")
        } else if held.iter().any(is_container) {
            format!("A container's, not yours. {ask}")
        } else if held.iter().all(|row| self.is_port_inside(row)) {
            format!("Your checkout's, but another pane's or tab's: not yours. {ask}")
        } else {
            format!("Not yours. {ask}")
        };
        told.insert("advice".into(), advice.into());
        told
    }

    /// Never "free": how much is known of the others depends on the system.
    fn not_listed(&self, port: u16) -> String {
        const TAKEN: &str = "it may still be taken: binding is the test.";
        const FREE: &str = "it looks free — binding is the test.";
        let mine = if self.scene.is_isolated {
            format!("Nothing in this test run's own tabs listens on :{port}")
        } else {
            format!("None of your processes listens on :{port}")
        };
        let others = &self.scene.beside.others;
        match (others, others.sentence()) {
            (Others::Known { .. }, _) => format!("{mine}, and no other user's does: {FREE}"),
            (Others::Asked { asked, .. }, _) if asked.is_believed() => {
                format!(
                    "{mine}, and nettop lists no other user's or macOS's listener on it: {FREE}"
                )
            }
            (Others::Off, _) | (_, None) if self.scene.is_isolated => {
                format!("{mine}; outside them nothing is read in a test run.")
            }
            (Others::Off, _) | (_, None) => {
                let whose = format!("Other users' and {}'s listeners", self.system());
                format!("{mine}. {whose} aren't read here, so {TAKEN}")
            }
            (_, Some(why)) => format!("{mine}. {}. So {TAKEN}", why.trim_end_matches(['.', '…'])),
        }
    }

    fn port_list(&self, scope: PortScope, protocol: Option<Protocol>) -> Object {
        let is_in_scope = |row: &PortRow| match scope {
            PortScope::Mine => self.is_in_pane(self.holder(row)),
            PortScope::Checkout => self.is_port_inside(row),
            PortScope::All => true,
        };
        let is_of = |row: &PortRow| protocol.is_none() || row.protocol == protocol;
        let mut listed: Vec<&PortRow> = self.listeners.clone();
        listed.retain(|row| is_of(row) && is_in_scope(row));
        listed.sort_by_key(|row| (row.port, row.protocol));
        let mut blocks: Vec<&PortBlock> = self.scene.blocks.iter().collect();
        blocks.sort_by_key(|block| block.first);
        let ports = listed.iter().take(LISTED).map(|row| {
            let mut told = self.port(row);
            let has = |block: &&&PortBlock| (block.first..=block.last()).contains(&row.port);
            if let Some(block) = blocks.iter().find(has) {
                told.insert("block".into(), self.scene.words.field(&block.name).into());
                put(&mut told, "blockVariable", block.variable(row.port));
            }
            told.into()
        });
        let mut told = Object::new();
        told.insert("scope".into(), scope.word().into());
        told.insert("count".into(), listed.len().into());
        told.insert("ports".into(), ports.collect::<Vec<Value>>().into());
        if listed.len() > LISTED {
            told.insert("more".into(), (listed.len() - LISTED).into());
        }
        let checkout = self.scene.caller.checkout.as_deref();
        blocks.retain(|block| scope == PortScope::All || Some(&*block.checkout) == checkout);
        let reserved = blocks.iter().map(|block| {
            let mut told = Object::new();
            told.insert("checkout".into(), self.scene.words.field(&block.name).into());
            told.insert("first".into(), block.first.into());
            told.insert("last".into(), block.last().into());
            told.insert("PORT".into(), block.first.into());
            let named: Object =
                block.named().map(|(name, port)| (name.to_owned(), port.into())).collect();
            if !named.is_empty() {
                told.insert("variables".into(), named.into());
            }
            told.into()
        });
        let reserved: Vec<Value> = reserved.collect();
        if !reserved.is_empty() {
            told.insert("reserved".into(), reserved.into());
        }
        let is_all_known = matches!(self.scene.beside.others, Others::Known { .. });
        if self.scene.is_isolated {
            told.insert("note".into(), TEST_RUN.into());
        } else if scope == PortScope::All && !is_all_known {
            let whose = format!("Other users' and {}'s listeners", self.system());
            told.insert("note".into(), format!("{whose} may be missing here.").into());
        }
        told
    }

    fn mine(&self) -> Object {
        let snapshot = &self.scene.census.snapshot;
        let slice = snapshot.pane(&self.scene.caller.pane);
        let mut told = Object::new();
        if let Some((agent, kind)) = slice.and_then(|slice| slice.agent)
            && let Some(row) = self.rows.get(&agent)
        {
            let mut you = self.process(row, true);
            you.insert("agent".into(), kind.name().into());
            // With everything under it.
            let used = snapshot.history.span_cpu(Key::Agent(agent));
            put(&mut you, "cpuMean15m", used.map(|(range, _)| tenths(range.mean.into())));
            told.insert("you".into(), you.into());
        }
        let mut mine: Vec<&Row> =
            self.rows.values().copied().filter(|row| self.is_in_pane(Some(row))).collect();
        sort_by_most(&mut mine, |row| row.cpu());
        let mut children: BTreeMap<&str, usize> = BTreeMap::new();
        for owner in mine.iter().filter_map(|row| row.owner.as_ref()) {
            if owner.pane_role == Some(PaneRole::AgentChild) {
                let kind = match owner.role {
                    Role::Mcp => "mcp",
                    Role::Shell => "shells",
                    Role::Server => "servers",
                    Role::Build => "builds",
                    Role::Other => "others",
                };
                *children.entry(kind).or_default() += 1;
            }
        }
        if !children.is_empty() {
            told.insert("children".into(), json!(children));
        }
        self.list(&mut told, "processes", "more", &mine, Request::MOST);
        let mut servers = self.listeners.clone();
        servers.retain(|row| self.is_in_pane(self.holder(row)));
        servers.sort_by_key(|row| (row.port, row.protocol));
        let said = servers.iter().map(|server| {
            let mut told = self.port(server);
            if !told.contains_key("note") {
                let notes = self.holder(server).map(|holder| &*holder.notes).unwrap_or_default();
                let moved = Note::of_port(notes, server.port);
                put(&mut told, "note", moved.map(|note| self.scene.words.field(&note)));
            }
            told.into()
        });
        told.insert("servers".into(), said.collect::<Vec<Value>>().into());
        let left: Vec<&Row> = self.left().into_iter().filter(|row| self.is_inside(row)).collect();
        if !left.is_empty() {
            self.list(&mut told, "leftEarlier", "moreLeftEarlier", &left, Request::MOST);
        }
        if servers.is_empty() {
            let advice = "Nothing in your pane listens. Before starting a server, ask port_holder \
                          about its port: another worktree's server may hold it.";
            told.insert("advice".into(), advice.into());
        }
        if slice.is_none() {
            let note = "Your pane's processes weren't read in this census yet.";
            told.insert("note".into(), note.into());
        }
        told
    }

    /// The first `most`, and how many more there are.
    fn list(&self, told: &mut Object, key: &str, more: &str, rows: &[&Row], most: usize) {
        let said = rows.iter().take(most).map(|row| self.process(row, true).into());
        told.insert(key.into(), said.collect::<Vec<Value>>().into());
        if rows.len() > most {
            told.insert(more.into(), (rows.len() - most).into());
        }
    }

    /// The oldest first.
    fn left(&self) -> Vec<&Row> {
        let mut left: Vec<&Row> =
            self.page.rows.iter().map(|row| &**row).filter(|row| row.is_left_behind()).collect();
        left.sort_by_key(|row| row.id());
        left
    }

    fn left_behind(&self, all: bool) -> Object {
        let (mine, others): (Vec<&Row>, Vec<&Row>) =
            self.left().into_iter().partition(|row| self.is_inside(row));
        let mut told = Object::new();
        told.insert("scope".into(), if all { "all" } else { "checkout" }.into());
        self.list(&mut told, "checkout", "moreInCheckout", &mine, LISTED);
        if all {
            self.list(&mut told, "elsewhere", "more", &others, LISTED);
        }
        let note = "Nothing here is stopped on its own; the person stops what was left, from \
                    Activity's Left Behind (its section 3).";
        told.insert("note".into(), note.into());
        told
    }

    fn busiest(&self, by_memory: bool, limit: usize) -> Object {
        let mut ranked: Vec<&Row> = self.page.rows.iter().map(|row| &**row).collect();
        sort_by_most(&mut ranked, |row| {
            if by_memory { row.memory().map(|bytes| bytes as f64) } else { row.cpu() }
        });
        let (mut mine, mut checkouts) = (Vec::new(), Vec::new());
        let mut others: BTreeMap<&str, (usize, f64, u64)> = BTreeMap::new();
        for row in ranked {
            if self.is_inside(row) {
                mine.push(row);
            } else if self.checkout_name(row).is_some() {
                checkouts.push(row);
            } else {
                let (count, cpu, memory) = others.entry(self.class(row)).or_default();
                *count += 1;
                *cpu += row.cpu().unwrap_or_default();
                *memory += row.memory().unwrap_or_default();
            }
        }
        let mut told = Object::new();
        told.insert("sort".into(), if by_memory { "memory" } else { "cpu" }.into());
        self.list(&mut told, "checkout", "moreInCheckout", &mine, limit);
        self.list(&mut told, "otherCheckouts", "moreInOtherCheckouts", &checkouts, limit);
        let others = others.into_iter().map(|(class, (count, cpu, memory))| {
            let (cpu, memory) = (tenths(cpu), megabytes(memory));
            json!({"class": class, "count": count, "cpu": cpu, "footprintMB": memory})
        });
        told.insert("elsewhere".into(), others.collect::<Vec<Value>>().into());
        if self.scene.is_isolated {
            told.insert("note".into(), TEST_RUN.into());
        }
        told
    }
}

/// What isn't known comes last.
fn sort_by_most(rows: &mut [&Row], key: impl Fn(&Row) -> Option<f64>) {
    rows.sort_by(|one, two| {
        let of = |row: &Row| key(row).unwrap_or(-1.0);
        of(two).total_cmp(&of(one)).then(two.id().pid.cmp(&one.id().pid))
    });
}

fn protocol_word(protocol: Protocol) -> &'static str {
    match protocol {
        Protocol::Tcp => "tcp",
        Protocol::Udp => "udp",
    }
}
