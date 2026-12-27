//! One reading of the computer.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};

use crate::agent::Agent;
use crate::command::Command;
use crate::context::{Pane, TabId};
use crate::meters::{Meters, SleepHold};
use crate::origin::Markers;
use crate::process::{Id, Os, Signing, User};
use crate::program::Words;
use crate::ring::Ring;
use crate::sockets::{Foreign, Sockets};
use crate::table::Table;
use crate::usage::{Rates, Usage};

/// What somebody who looks asks to be read. Each costs what it reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Level {
    /// These tabs' processes and Overterm's own; `None` is every tab's.
    Panes(Option<BTreeSet<TabId>>),
    /// These processes with all of their sockets and their folders.
    Focus(HashSet<Id>),
    /// Every process.
    Everything,
    /// The computer as a whole alone.
    Meters,
}

/// Every level that is asked for, as one: a single reading serves all who
/// look.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Demand {
    pub everything: bool,
    /// Whose panes; `None` is every tab's.
    pub tabs: Option<BTreeSet<TabId>>,
    pub focus: HashSet<Id>,
    pub meters: bool,
}

impl Default for Demand {
    fn default() -> Self {
        Self {
            everything: false,
            tabs: Some(BTreeSet::new()),
            focus: HashSet::new(),
            meters: false,
        }
    }
}

impl Demand {
    pub fn of<'a>(levels: impl IntoIterator<Item = &'a Level>) -> Self {
        let mut demand = Self::default();
        for level in levels {
            demand.add(level);
        }
        demand
    }

    pub fn everything() -> Self {
        Self::of([&Level::Everything])
    }

    pub fn add(&mut self, level: &Level) {
        match level {
            Level::Panes(Some(tabs)) => {
                if let Some(mine) = &mut self.tabs {
                    mine.extend(tabs);
                }
            }
            Level::Panes(None) => self.tabs = None,
            Level::Focus(ids) => self.focus.extend(ids),
            Level::Everything => self.everything = true,
            Level::Meters => self.meters = true,
        }
    }

    /// Both.
    pub fn join(&mut self, other: &Self) {
        self.everything |= other.everything;
        self.meters |= other.meters;
        self.focus.extend(&other.focus);
        match (&mut self.tabs, &other.tabs) {
            (Some(mine), Some(theirs)) => mine.extend(theirs),
            (mine, _) => *mine = None,
        }
    }

    pub fn is_empty(&self) -> bool {
        !self.everything && !self.meters && self.focus.is_empty() && !self.reads_panes()
    }

    pub fn reads_meters(&self) -> bool {
        self.everything || self.meters
    }

    pub fn reads_panes(&self) -> bool {
        self.everything || self.tabs.as_ref().is_none_or(|tabs| !tabs.is_empty())
    }

    pub fn reads(&self, pane: &Pane) -> bool {
        self.everything || self.tabs.as_ref().is_none_or(|tabs| tabs.contains(&pane.tab))
    }

    /// A reading for this has everything that `other` asks.
    pub fn covers(&self, other: &Self) -> bool {
        if self.everything {
            return true;
        }
        let tabs = match (&self.tabs, &other.tabs) {
            (None, _) => true,
            (Some(_), None) => false,
            (Some(mine), Some(theirs)) => theirs.is_subset(mine),
        };
        tabs && !other.everything
            && (self.meters || !other.meters)
            && other.focus.is_subset(&self.focus)
    }
}

/// What is read once of a process and holds as long as it runs the same
/// program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    /// What a row calls it: the name it runs as, else its file's.
    pub name: String,
    /// All that this user may know was read. Until then its command line and
    /// its markers are still to come, not refused.
    pub is_read: bool,
    /// It is this user's, and its environment can't be read all the same: who
    /// started it isn't known, and never that it was left behind.
    pub hides_origin: bool,
    pub path: Option<String>,
    /// macOS only, and `None` where it doesn't say.
    pub signing: Option<Signing>,
    /// This user's processes only.
    pub command: Option<Command>,
    /// Which run and pane started it. `None` where nobody may read it, and
    /// for what a pane's tree places anyway.
    pub markers: Option<Markers>,
    pub(crate) words: Words,
}

impl Program {
    pub fn new(name: String, path: Option<String>, command: Option<Command>) -> Self {
        let words = Words::of(&name, path.as_deref(), command.as_ref());
        Self {
            name,
            is_read: true,
            hides_origin: false,
            path,
            signing: None,
            command,
            markers: None,
            words,
        }
    }

    /// The agent that this is.
    pub fn agent(&self) -> Option<Agent> {
        Agent::of_process(&self.name).or_else(|| self.command.as_ref()?.agent())
    }

    /// The name of the file it runs, which a program can't choose; its name
    /// where that isn't known.
    pub fn executable(&self) -> &str {
        self.words.executable()
    }
}

/// Where a process works.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Folder {
    Path(Arc<str>),
    /// It has none, or this user may not know.
    Unknown,
    /// It is on a disk that doesn't answer.
    NotAnswering,
}

impl Folder {
    pub fn path(&self) -> Option<&str> {
        match self {
            Self::Path(path) => Some(path),
            _ => None,
        }
    }
}

/// Whose service a process is, as macOS sees it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Responsible {
    /// Not asked, or not answered: that is never "nobody".
    #[default]
    Unread,
    Nobody,
    By(Id),
}

impl Responsible {
    pub fn id(self) -> Option<Id> {
        match self {
            Self::By(id) => Some(id),
            _ => None,
        }
    }
}

/// What a reading knows of one process beyond the table.
#[derive(Debug, Clone, PartialEq)]
pub struct Facts {
    pub program: Arc<Program>,
    pub usage: Option<Usage>,
    /// `None` at first: one reading has no rate.
    pub rates: Option<Rates>,
    /// For a pane's processes that nobody looks at closely, those that
    /// listen alone.
    pub sockets: Option<Arc<Sockets>>,
    /// Only where a level asks.
    pub folder: Option<Folder>,
    pub responsible: Responsible,
}

impl Facts {
    pub fn new(program: Arc<Program>) -> Self {
        Self {
            program,
            usage: None,
            rates: None,
            sockets: None,
            folder: None,
            responsible: Responsible::Unread,
        }
    }

    pub fn listens_on_tcp(&self) -> bool {
        self.sockets.as_ref().is_some_and(|sockets| sockets.listens_on_tcp())
    }

    /// The TCP ports it listens on.
    pub fn ports(&self) -> Vec<u16> {
        self.sockets.as_ref().map(|sockets| sockets.ports()).unwrap_or_default()
    }

    pub fn markers(&self) -> Option<&Markers> {
        self.program.markers.as_ref()
    }

    pub fn command(&self) -> Option<&Command> {
        self.program.command.as_ref()
    }
}

/// One pane's processes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaneSlice {
    pub tag: Arc<str>,
    pub tab: TabId,
    /// What was started in it, while it runs.
    pub root: Option<Id>,
    /// Whether it is known what was started in it, running or not. Until then
    /// its shell is among the `tagged` with all that is below it, and none of
    /// them is known to have left anything.
    pub is_known: bool,
    /// Everything below the root, each followed by its own.
    pub tree: Vec<Id>,
    /// What carries the pane's tag outside its tree, with everything below:
    /// a place to show it, not what a Stop of the pane acts on
    /// ([`PaneSet`](crate::pane_set::PaneSet)).
    pub tagged: Vec<Id>,
    /// The first agent in the tree.
    pub agent: Option<(Id, Agent)>,
    /// New ones left for the next reading: a build may start hundreds.
    pub waiting: usize,
}

impl PaneSlice {
    pub fn placed(&self) -> impl Iterator<Item = Id> {
        self.tree.iter().chain(&self.tagged).copied()
    }

    /// All that runs in it, with its shell: `placed` leaves out what was
    /// started in it. A `login` above the shell is the system's.
    pub fn everything(&self, snapshot: &Snapshot) -> impl Iterator<Item = Id> {
        let root = self.root.filter(|root| snapshot.name(*root) != "login");
        root.into_iter().chain(self.placed())
    }

    /// The pane itself: its shell, or the `login` that the shell runs under.
    pub fn is_session(&self, id: Id, snapshot: &Snapshot) -> bool {
        let Some(root) = self.root else { return false };
        let is_below = || snapshot.table.parent(id).is_some_and(|parent| parent.id == root);
        id == root || snapshot.name(root) == "login" && is_below()
    }
}

/// The computer's clocks, read together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Now {
    /// The clock that processes' starts are in, in microseconds.
    pub clock: u64,
    /// Nanoseconds on a clock that nobody sets and that stands while the
    /// computer sleeps: rates divide by it.
    pub uptime: u64,
    /// The same going on through sleep: the history's.
    pub continuous: u64,
    pub wall: Timestamp,
}

impl Now {
    /// The wall clock's time of a process's start.
    pub fn wall_of(&self, clock: u64) -> Timestamp {
        let ago = i64::try_from(self.clock.saturating_sub(clock)).unwrap_or(i64::MAX);
        self.wall.checked_sub(SignedDuration::from_micros(ago)).unwrap_or(Timestamp::MIN)
    }

    /// The wall clock's time of a moment in the history.
    pub fn wall_at(&self, continuous: u64) -> Timestamp {
        let ago = i64::try_from(self.continuous.saturating_sub(continuous)).unwrap_or(i64::MAX);
        self.wall.checked_sub(SignedDuration::from_nanos(ago)).unwrap_or(Timestamp::MIN)
    }

    /// How long ago that start was.
    pub fn since(&self, clock: u64) -> Duration {
        Duration::from_micros(self.clock.saturating_sub(clock))
    }
}

/// What a reading cost.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Cost {
    pub time: Duration,
    /// Programs read for the first time, command lines among them, counters,
    /// and processes whose sockets were gone through.
    pub programs: usize,
    pub commands: usize,
    pub usages: usize,
    pub sockets: usize,
}

#[derive(Debug, Clone)]
pub struct Snapshot {
    /// Counts the readings from 1.
    pub number: u64,
    pub demand: Demand,
    pub now: Now,
    pub os: Os,
    pub user: User,
    pub table: Arc<Table>,
    pub facts: HashMap<Id, Arc<Facts>>,
    /// Those that were read, in the context's order.
    pub panes: Vec<PaneSlice>,
    /// What Overterm started but for the panes, with everything below.
    pub helpers: Vec<Id>,
    /// Listeners of other users' processes. Read with everything.
    pub foreign: Vec<Foreign>,
    /// New processes left for a later reading: named shortly until then.
    pub unread: usize,
    /// The computer is so busy that readings are further apart.
    pub is_slowed: bool,
    pub meters: Option<Meters>,
    /// Who keeps the computer awake, by pid. macOS only.
    pub awake: Option<HashMap<u32, SleepHold>>,
    /// The names of the terminals that processes hang on.
    pub terminals: HashMap<u64, String>,
    /// The names of those who have processes, where they are known.
    pub users: HashMap<User, Arc<str>>,
    pub history: Arc<Ring>,
    pub constants: Constants,
    pub cost: Cost,
}

/// What stays as it is while the computer runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Constants {
    /// Where the ports begin that are given to whoever asks for none.
    pub first_ephemeral_port: u16,
    /// How many processes this user may have, where that is a number.
    pub processes: Option<u32>,
    /// Which start of the computer this is, where a process's start is counted
    /// from it: an [`Id`] means nothing after the next.
    pub boot: Option<Arc<str>>,
}

impl Default for Constants {
    fn default() -> Self {
        Self { first_ephemeral_port: 49_152, processes: None, boot: None }
    }
}

impl Snapshot {
    pub fn pane(&self, tag: &str) -> Option<&PaneSlice> {
        self.panes.iter().find(|pane| *pane.tag == *tag)
    }

    pub fn panes_of(&self, tab: TabId) -> impl Iterator<Item = &PaneSlice> {
        self.panes.iter().filter(move |pane| pane.tab == tab)
    }

    pub fn program(&self, id: Id) -> Option<&Program> {
        self.facts.get(&id).map(|facts| &*facts.program)
    }

    /// What a row calls it.
    pub fn name(&self, id: Id) -> &str {
        match self.program(id) {
            Some(program) => &program.name,
            None => self.table.get(id).map_or("", |process| &process.short_name),
        }
    }

    pub fn wall_of(&self, id: Id) -> Timestamp {
        self.now.wall_of(id.start)
    }

    /// Its parent ended, and the system's first process has it now.
    pub fn is_adopted(&self, id: Id) -> bool {
        let Some(process) = self.table.get(id) else { return false };
        match (self.os, self.table.parent(id)) {
            // Windows has none.
            (Os::Windows, parent) => parent.is_none() && process.parent != 0,
            (_, None) => process.parent <= 1,
            (Os::Mac, Some(parent)) => parent.pid() == 1,
            // A session's `systemd --user` does it for the user's.
            (Os::Linux, Some(parent)) => {
                parent.pid() == 1 || (parent.parent == 1 && parent.short_name == "systemd")
            }
        }
    }
}
