//! One process as a list shows it, and what is said beside it.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

use crate::agent::Agent;
use crate::command::{Command, is_terraform};
use crate::context::{Context, Tab, TabId, Title};
use crate::left_behind::is_bulk_eligible;
use crate::meters::SleepHold;
use crate::owner::{Owner, Owners, PaneRole, Place};
use crate::process::{Id, Process, State};
use crate::ring::Key;
use crate::snapshot::{Facts, Snapshot};
use crate::sockets::{Kind, Protocol, Socket, TcpState};
use crate::subject::Known;
use crate::text::{file_name, folder_name};
use crate::usage::{Rates, Usage};

/// A process with everything that a list, its filter and its detail say of
/// it. Made once a reading, and shared by whatever shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub process: Process,
    pub facts: Option<Arc<Facts>>,
    pub owner: Option<Owner>,
    pub is_own: bool,
    pub state: State,
    pub started: Timestamp,
    /// `14:02` today, `Mar 3` before.
    pub started_text: Arc<str>,
    pub user: Arc<str>,
    pub terminal: Option<Arc<str>>,
    /// The tab it runs in, with its title and its checkout's name.
    pub tab: Option<TabId>,
    pub title: Option<Title>,
    pub checkout: Option<Arc<str>>,
    pub branch: Option<Arc<str>>,
    /// The number of its pane in its tab, from 1.
    pub pane: Option<usize>,
    /// What it listens on.
    pub ports: Vec<u16>,
    pub udp: Vec<u16>,
    /// It has an established connection.
    pub is_connected: bool,
    /// `None` where it wasn't read: macOS alone tells.
    pub awake: Option<SleepHold>,
    pub notes: Vec<Note>,
    /// When it was first shown, for a moment after.
    pub new_since: Option<Timestamp>,
    /// Gone since the last reading, and shown once more.
    pub is_ended: bool,
    /// Activity stopped it, or put it in the background.
    pub is_stopped_here: bool,
    pub is_backgrounded: bool,
    /// Left behind, and surely enough for a Stop of all.
    pub is_certain: bool,
    /// Its tab, checkout and agent, or whose it is.
    pub place: String,
}

impl Row {
    pub fn id(&self) -> Id {
        self.process.id
    }

    pub fn name(&self) -> &str {
        self.facts.as_ref().map_or(&self.process.short_name, |facts| &facts.program.name)
    }

    /// A script's name beside its interpreter's.
    pub fn label(&self) -> Option<&str> {
        self.facts.as_ref()?.command()?.label()
    }

    /// Its masked command line. `None` for another user's, and until it is
    /// read.
    pub fn command(&self) -> Option<&str> {
        self.facts.as_ref()?.command().map(Command::text)
    }

    pub fn path(&self) -> Option<&str> {
        self.facts.as_ref()?.program.path.as_deref()
    }

    /// None of another user's, and none after its end.
    pub fn sockets(&self) -> &[Socket] {
        let facts = self.facts.as_ref().filter(|_| !self.is_ended);
        facts.and_then(|facts| facts.sockets.as_ref()).map_or(&[], |sockets| &sockets.all)
    }

    pub fn usage(&self) -> Option<&Usage> {
        self.facts.as_ref()?.usage.as_ref()
    }

    pub fn rates(&self) -> Option<&Rates> {
        self.facts.as_ref().filter(|_| !self.is_ended)?.rates.as_ref()
    }

    pub fn cpu(&self) -> Option<f64> {
        self.rates().map(|rates| rates.cpu)
    }

    pub fn memory(&self) -> Option<u64> {
        self.usage().map(|usage| usage.memory)
    }

    /// The agent it is, or runs under.
    pub fn agent(&self) -> Option<Agent> {
        Some(self.owner.as_ref()?.agent?.1)
    }

    pub fn is_agent(&self) -> bool {
        self.owner.as_ref().is_some_and(|owner| owner.pane_role == Some(PaneRole::Agent))
    }

    pub fn is_left_behind(&self) -> bool {
        self.owner.as_ref().is_some_and(|owner| owner.place == Place::LeftBehind)
    }

    /// The tab it is shown under: its pane's, never the one an app was only
    /// started from.
    pub fn shown_tab(&self) -> Option<TabId> {
        let owner = self.owner.as_ref()?;
        matches!(owner.place, Place::Pane(_)).then_some(owner.tab).flatten()
    }

    /// Once more, after it has ended.
    pub(crate) fn ended(&self) -> Self {
        Self {
            notes: Vec::new(),
            ports: Vec::new(),
            udp: Vec::new(),
            new_since: None,
            is_ended: true,
            ..self.clone()
        }
    }

    /// What a screen reader says of it.
    pub fn spoken(&self) -> String {
        let mut words = vec![format!("{}, pid {}", self.name(), self.id().pid)];
        words.extend(self.cpu().map(|cpu| format!("{cpu:.1} percent CPU")));
        match (&self.title, self.owner.as_ref().and_then(|owner| owner.place.name())) {
            (Some(title), _) => {
                words.push(format!("in {}", title.quoted()));
                words.extend(self.checkout.as_deref().map(str::to_owned));
            }
            (None, Some(name)) => words.push(name),
            (None, None) if !self.is_own => words.push(self.user.to_string()),
            _ => {}
        }
        if self.is_ended {
            words.push("ended".to_owned());
        } else if self.new_since.is_some() {
            words.push("new".to_owned());
        }
        words.join(", ")
    }
}

impl Place {
    /// What an owner outside the tabs is called.
    pub fn name(&self) -> Option<String> {
        Some(match self {
            Self::Overterm => "Overterm".to_owned(),
            Self::AnotherOverterm => "another Overterm".to_owned(),
            Self::Engine(name) => format!("{name}’s engine"),
            Self::App(name) => name.to_string(),
            Self::System => "the system".to_owned(),
            Self::LeftBehind => "Left Behind".to_owned(),
            Self::OtherUser | Self::Elsewhere | Self::Pane(_) => return None,
        })
    }
}

/// `“web” · shop · Claude`, or whose it is.
fn place(row: &Row) -> String {
    let Some(owner) = &row.owner else { return String::new() };
    match &owner.place {
        Place::Pane(_) => {
            let words = [
                Some(row.title.clone().unwrap_or_default().quoted()),
                row.checkout.as_deref().map(str::to_owned),
                owner.agent.map(|(_, agent)| agent.name().to_owned()),
            ];
            words.into_iter().flatten().collect::<Vec<_>>().join(" · ")
        }
        Place::OtherUser => row.user.to_string(),
        Place::Elsewhere | Place::LeftBehind => {
            owner.reason.as_deref().unwrap_or("elsewhere").to_owned()
        }
        place => place.name().unwrap_or_default(),
    }
}

/// When something was, in the person's time.
#[derive(Debug, Clone)]
pub struct Calendar {
    zone: TimeZone,
    today: Date,
}

impl Calendar {
    pub fn new(zone: TimeZone, now: Timestamp) -> Self {
        let today = now.to_zoned_datetime(zone.clone()).date();
        Self { zone, today }
    }

    /// `14:02`.
    pub fn clock(&self, time: Timestamp) -> String {
        time.to_zoned_datetime(self.zone.clone()).strftime("%H:%M").to_string()
    }

    /// Its time today, its date before.
    pub fn started(&self, time: Timestamp) -> String {
        let time = time.to_zoned_datetime(self.zone.clone());
        let format = if time.date() == self.today { "%H:%M" } else { "%b %-d" };
        time.strftime(format).to_string()
    }

    pub(crate) fn is_same_day(&self, other: &Self) -> bool {
        self.today == other.today && self.zone == other.zone
    }
}

/// What makes the rows of one reading.
pub(crate) struct Maker<'a> {
    pub snapshot: &'a Snapshot,
    pub owners: &'a Owners,
    pub known: &'a Known,
    pub calendar: &'a Calendar,
    tabs: HashMap<TabId, &'a Tab>,
    /// Where each runs: the first pane that has it.
    placed: HashMap<Id, TabId>,
    agents: HashMap<Id, TabId>,
    checkouts: HashMap<TabId, Arc<str>>,
    branches: HashMap<TabId, Arc<str>>,
    terminals: HashMap<u64, Arc<str>>,
    /// The words of a start, by its minute.
    started: HashMap<i64, Arc<str>>,
}

impl<'a> Maker<'a> {
    pub fn new(
        snapshot: &'a Snapshot,
        context: &'a Context,
        owners: &'a Owners,
        known: &'a Known,
        calendar: &'a Calendar,
    ) -> Self {
        let mut placed = HashMap::new();
        for pane in &snapshot.panes {
            for id in pane.everything(snapshot) {
                placed.entry(id).or_insert(pane.tab);
            }
        }
        let agents = snapshot.panes.iter().filter_map(|pane| Some((pane.agent?.0, pane.tab)));
        let of_tabs = |of: fn(&Tab) -> Option<&str>| {
            context.tabs.iter().filter_map(|tab| Some((tab.id, of(tab)?.into()))).collect()
        };
        let terminals = snapshot.terminals.iter();
        Self {
            snapshot,
            owners,
            known,
            calendar,
            tabs: context.tabs.iter().map(|tab| (tab.id, tab)).collect(),
            placed,
            agents: agents.collect(),
            checkouts: of_tabs(|tab| tab.checkout.as_deref().map(folder_name)),
            branches: of_tabs(|tab| tab.branch.as_deref()),
            terminals: terminals.map(|(id, name)| (*id, name.as_str().into())).collect(),
            started: HashMap::new(),
        }
    }

    pub fn tab(&self, id: TabId) -> Option<&'a Tab> {
        self.tabs.get(&id).copied()
    }

    pub fn tab_of(&self, id: Id) -> Option<TabId> {
        self.placed.get(&id).copied()
    }

    /// `before`: the same process as it was shown last, today.
    pub fn row(&mut self, process: &Process, before: Option<&Row>) -> Row {
        let (snapshot, id) = (self.snapshot, process.id);
        let facts = snapshot.facts.get(&id).cloned();
        let owner = self.owners.get(id).cloned();
        let is_own = process.is_own(snapshot.user);
        let tab = self.tab_of(id);
        let started = snapshot.wall_of(id);
        let started_text = match before {
            Some(before) => before.started_text.clone(),
            None => {
                let calendar = self.calendar;
                let words = || calendar.started(started).into();
                self.started.entry(started.as_second() / 60).or_insert_with(words).clone()
            }
        };
        let user = process.users.effective;
        let mut row = Row {
            is_own,
            state: State::of(
                process.status,
                facts.as_ref().filter(|_| is_own).and_then(|facts| facts.usage?.running_threads),
            ),
            started,
            started_text,
            user: match snapshot.users.get(&user) {
                Some(name) => name.clone(),
                None => user.0.to_string().into(),
            },
            terminal: process.terminal.and_then(|id| self.terminals.get(&id).cloned()),
            tab,
            title: tab.and_then(|tab| Some(self.tab(tab)?.title.clone())),
            checkout: tab.and_then(|tab| self.checkouts.get(&tab).cloned()),
            branch: tab.and_then(|tab| self.branches.get(&tab).cloned()),
            pane: None,
            ports: Vec::new(),
            udp: Vec::new(),
            is_connected: false,
            awake: snapshot
                .awake
                .as_ref()
                .map(|awake| awake.get(&id.pid).copied().unwrap_or_default()),
            notes: Vec::new(),
            new_since: None,
            is_ended: false,
            is_stopped_here: process.is_stopped() && self.known.stopped.contains(&id),
            is_backgrounded: self.known.backgrounded.contains(&id),
            is_certain: false,
            place: String::new(),
            process: process.clone(),
            facts,
            owner,
        };
        if let Some(sockets) = row.facts.as_ref().and_then(|facts| facts.sockets.as_ref()) {
            row.ports = sockets.ports();
            let udp = sockets.all.iter().filter(|socket| socket.is_bound_udp());
            row.udp = udp.map(|socket| socket.local_port).collect();
            row.udp.sort_unstable();
            row.udp.dedup();
            row.is_connected = sockets.all.iter().any(is_connection);
        }
        if let Some(owner) = &row.owner {
            if let (Place::Pane(tag), Some(tab)) = (&owner.place, owner.tab) {
                row.pane = snapshot
                    .panes_of(tab)
                    .position(|pane| pane.tag == *tag)
                    .map(|position| position + 1);
            }
            if owner.place == Place::LeftBehind {
                let program = snapshot.program(id);
                let is_writing = is_terraform(program.map_or("", |program| program.executable()));
                row.is_certain = is_bulk_eligible(owner, process, is_writing);
            }
        }
        if is_own {
            row.notes = self.notes(id);
        }
        row.place = place(&row);
        row
    }

    fn notes(&self, id: Id) -> Vec<Note> {
        let snapshot = self.snapshot;
        let since = |key: Key, least: f64| {
            let start = snapshot.history.sustained(key, least, snapshot.now.continuous)?;
            Some(snapshot.now.wall_at(start))
        };
        let lasted = |since: Timestamp| elapsed(since, snapshot.now.wall) >= Note::LASTING;
        if let Some(tab) = self.agents.get(&id) {
            // An agent that worked hard and asked its question a moment ago
            // isn't idle: the later of the two counts.
            let waiting = self.tab(*tab).and_then(|tab| tab.waiting);
            let burning = waiting.and_then(|_| since(Key::Agent(id), Note::BURNING));
            if let Some(since) = waiting.zip(burning).map(|(one, two)| one.max(two))
                && lasted(since)
            {
                let cpu = snapshot.history.last_cpu(Key::Agent(id)).unwrap_or(Note::BURNING);
                return vec![Note::IdleButBusy { cpu, since }];
            }
        }
        let held = since(Key::Process(id), Note::CORE).filter(|since| lasted(*since));
        held.map(|since| Note::HeldCore { since }).into_iter().collect()
    }
}

pub(crate) fn is_connection(socket: &Socket) -> bool {
    socket.kind == Kind::Ip(Protocol::Tcp) && socket.state == Some(TcpState::Established)
}

fn elapsed(since: Timestamp, now: Timestamp) -> Duration {
    now.duration_since(since).try_into().unwrap_or_default()
}

/// What a row says of itself without being asked.
#[derive(Debug, Clone, PartialEq)]
pub enum Note {
    /// It has used a whole core for minutes.
    HeldCore { since: Timestamp },
    /// An agent waits for the person, and it and what runs under it work on.
    IdleButBusy { cpu: f64, since: Timestamp },
    /// A server asked for one port and has another, probably because it was
    /// taken: by `holder`, where that is known.
    Moved { asked: u16, got: u16, holder: Option<String> },
}

impl Note {
    pub const LASTING: Duration = Duration::from_secs(300);
    pub const CORE: f64 = 90.0;
    pub const BURNING: f64 = 50.0;

    /// `held a core for 5 min, since 14:02`.
    pub fn text(&self, now: Timestamp, calendar: &Calendar) -> String {
        match self {
            Self::HeldCore { since } => {
                let time = minutes(elapsed(*since, now));
                format!("held a core for {time}, since {}", calendar.clock(*since))
            }
            Self::IdleButBusy { cpu, since } => {
                format!("⚠ idle at {cpu:.0}% for {}", minutes(elapsed(*since, now)))
            }
            Self::Moved { asked, got, .. } => format!("asked {asked}, got {got}"),
        }
    }

    pub fn help(&self) -> String {
        match self {
            Self::HeldCore { .. } => {
                "Every sample at 90% or more of a core for 5 minutes or longer".to_owned()
            }
            Self::IdleButBusy { .. } => "Its tab waits for you, yet the agent and what runs under \
                                         it have used 50% or more of a core for 5 minutes or longer"
                .to_owned(),
            Self::Moved { asked, got, holder } => {
                let whose = holder.as_ref().map(|holder| format!(" — :{asked} is {holder}’s"));
                format!(
                    "Probably moved: it asked for :{asked} and listens on :{got}{}",
                    whose.unwrap_or_default()
                )
            }
        }
    }

    pub fn warns(&self) -> bool {
        !matches!(self, Self::Moved { .. })
    }

    /// What is said of a port that a server moved to.
    pub(crate) fn of_port(notes: &[Self], port: u16) -> Option<String> {
        notes.iter().find_map(|note| match note {
            Self::Moved { asked, got, holder } if *got == port => Some(match holder {
                Some(holder) => format!("moved: :{asked} is {holder}’s (probably)"),
                None => format!("moved: it asked for :{asked} (probably)"),
            }),
            _ => None,
        })
    }
}

/// `12 min`, `1 h 5 min`.
fn minutes(time: Duration) -> String {
    match time.as_secs() / 60 {
        minutes @ 0..60 => format!("{minutes} min"),
        minutes => format!("{} h {} min", minutes / 60, minutes % 60),
    }
}

/// How far up a server looks for a free port.
const REACH: u16 = 10;

/// Whose `-p` is a port they connect to.
const CLIENTS: [&str; 10] =
    ["ssh", "scp", "sftp", "mosh", "psql", "mysql", "redis-cli", "nc", "telnet", "kubectl"];

/// The port that a command line asks for: `--port 3000`, `--port=3000`,
/// `-p 3000`, `-p3000`.
fn asked_port(command: &str) -> Option<u16> {
    let words: Vec<&str> = command.split([' ', '\t']).filter(|word| !word.is_empty()).collect();
    if words.first().is_some_and(|first| CLIENTS.contains(&file_name(first))) {
        return None;
    }
    words.iter().enumerate().find_map(|(at, word)| {
        let value = match *word {
            "--port" | "-p" | "--listen-port" => words.get(at + 1).copied()?,
            word => word.strip_prefix("--port=").or_else(|| word.strip_prefix("-p"))?,
        };
        value.parse().ok().filter(|port| *port != 0)
    })
}

/// Marks the servers that aren't where they were asked to be: one that
/// listens a little above the port of its command line, and the later of two
/// that are the same server in two checkouts of one repository.
pub(crate) fn mark_moved(rows: &mut [Row], context: &Context) {
    let servers: Vec<&Row> =
        rows.iter().filter(|row| row.is_own && !row.ports.is_empty()).collect();
    let mut by_port: HashMap<u16, &Row> = HashMap::new();
    for row in &servers {
        for port in &row.ports {
            by_port.entry(*port).or_insert(row);
        }
    }
    let called = |row: &Row| row.checkout.as_deref().unwrap_or(row.name()).to_owned();
    let above = |row: &Row, port: u16| {
        let near = port.saturating_add(1)..=port.saturating_add(REACH);
        row.ports.iter().copied().find(|got| near.contains(got))
    };
    let from_its_words = |row: &Row| {
        let asked = asked_port(row.command()?).filter(|asked| !row.ports.contains(asked))?;
        let got = above(row, asked)?;
        let holder = by_port.get(&asked).filter(|other| other.id() != row.id());
        Some(Note::Moved { asked, got, holder: holder.map(|other| called(other)) })
    };
    let kind = |row: &Row| row.label().unwrap_or(row.name()).to_lowercase();
    let of = |row: &Row| {
        let tab = context.tab(row.tab?)?;
        Some((tab.repository.as_deref()?, tab.checkout.as_deref()?))
    };
    let from_its_twin = |row: &Row| {
        let (repository, checkout) = of(row)?;
        servers
            .iter()
            .filter(|other| other.id().start < row.id().start && kind(other) == kind(row))
            .filter(|other| of(other).is_some_and(|(its, at)| its == repository && at != checkout))
            .find_map(|other| {
                let (asked, got) =
                    other.ports.iter().find_map(|port| Some((*port, above(row, *port)?)))?;
                Some(Note::Moved { asked, got, holder: Some(called(other)) })
            })
    };
    let moved: HashMap<Id, Note> = servers
        .iter()
        .filter_map(|row| Some((row.id(), from_its_words(row).or_else(|| from_its_twin(row))?)))
        .collect();
    for row in rows {
        row.notes.extend(moved.get(&row.id()).cloned());
    }
}
