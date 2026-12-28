//! What outlived its tab, its agent or the Overterm that started it: why it is
//! thought so, how surely, and what is remembered to know it. Nothing here is
//! ever ended by itself.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::agent::Agent;
use crate::command::is_terraform;
use crate::context::{Context, Pane, Retired, TabId, Title};
use crate::origin::{Run, RunKind, Sign as Named};
use crate::owner::{Certainty, Owner, Owners, Place};
use crate::process::{Id, Process};
use crate::snapshot::Snapshot;
use crate::table::Table;
use crate::text::folder_name;

/// One time an agent ran in a pane. What carries the pane's tag outside its
/// tree and started meanwhile was started by it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct AgentRun {
    pub tag: Arc<str>,
    pub tab: TabId,
    pub agent: Agent,
    /// Its process: the run begins with its start.
    pub id: Id,
    /// The last reading that saw it, on the processes' clock.
    pub last_seen: u64,
    /// The first one that didn't, on both clocks.
    pub ended: Option<(u64, Timestamp)>,
    /// The terminal was its own whenever it was seen: nobody else can have
    /// started anything there.
    pub in_foreground: bool,
    /// The two readings were close to each other. A tab that is looked at
    /// again after an hour says little of when its agent ended.
    pub is_exact: bool,
}

impl AgentRun {
    pub fn covers(&self, id: Id) -> bool {
        self.ended.is_some_and(|(end, _)| (self.id.start..=end).contains(&id.start))
    }
}

/// The agents' runs that readings have seen. A pane that wasn't read says
/// nothing: its agent may run still.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AgentRuns {
    running: HashMap<Arc<str>, AgentRun>,
    ended: Vec<AgentRun>,
}

impl AgentRuns {
    pub const KEPT: usize = 64;
    /// Two readings at the usual pace, and a second.
    pub const GAP: Duration = Duration::from_secs(5);

    /// The runs that ended by this reading. `gap`: how far apart two readings
    /// may be for the end to be known.
    pub fn observe(&mut self, snapshot: &Snapshot, gap: Duration) -> Vec<AgentRun> {
        let now = snapshot.now;
        let gap = gap.as_micros() as u64;
        let mut ended = Vec::new();
        for pane in &snapshot.panes {
            let current = pane
                .agent
                .and_then(|(id, agent)| Some((snapshot.table.get(id)?, agent)))
                .filter(|(process, _)| !process.is_zombie());
            if let Some(run) = self.running.get_mut(&pane.tag) {
                if let Some((process, _)) = current.filter(|(process, _)| process.id == run.id) {
                    run.last_seen = now.clock;
                    run.in_foreground &= has_keyboard(process);
                    continue;
                }
                run.ended = Some((now.clock, now.wall));
                run.is_exact = now.clock.checked_sub(run.last_seen).is_some_and(|by| by <= gap);
                ended.extend(self.running.remove(&pane.tag));
            }
            if let Some((process, agent)) = current {
                let run = AgentRun {
                    tag: pane.tag.clone(),
                    tab: pane.tab,
                    agent,
                    id: process.id,
                    last_seen: now.clock,
                    ended: None,
                    in_foreground: has_keyboard(process),
                    is_exact: true,
                };
                self.running.insert(pane.tag.clone(), run);
            }
        }
        self.ended.extend(ended.iter().cloned());
        let over = self.ended.len().saturating_sub(Self::KEPT);
        self.ended.drain(..over);
        ended
    }

    /// Its pane was closed, which explains what it left from now on.
    pub fn forget(&mut self, tag: &str) {
        self.running.remove(tag);
        self.ended.retain(|run| *run.tag != *tag);
    }

    pub fn is_running(&self, tag: &str) -> bool {
        self.running.contains_key(tag)
    }

    /// Oldest first.
    pub fn ended(&self) -> &[AgentRun] {
        &self.ended
    }
}

fn has_keyboard(process: &Process) -> bool {
    process.terminal_group == Some(process.group)
}

/// Why a process is left behind.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Sign {
    /// It carries the tag of a pane that was closed.
    ClosedPane(Retired),
    /// It was started while an agent ran that has ended, in a tab with this
    /// title.
    AgentRun(AgentRun, Title),
    /// It names an Overterm that is gone; the kind, where it says it.
    EarlierRun(Option<RunKind>),
    TestRun,
    /// Its group's leader is gone, it has no terminal and no parent, and it
    /// works in a checkout that no tab shows.
    DeadLeader(String),
}

impl Sign {
    pub fn certainty(&self) -> Certainty {
        match self {
            Self::AgentRun(run, _) if run.in_foreground && run.is_exact => Certainty::Certain,
            Self::AgentRun(..) | Self::DeadLeader(_) => Certainty::Probably,
            Self::ClosedPane(_) | Self::EarlierRun(_) | Self::TestRun => Certainty::Certain,
        }
    }

    pub fn checkout(&self) -> Option<&str> {
        match self {
            Self::ClosedPane(pane) => pane.checkout.as_deref(),
            Self::DeadLeader(checkout) => Some(checkout),
            _ => None,
        }
    }

    /// Nobody could tell which checkout its pane was in.
    pub fn is_unplaced(&self) -> bool {
        matches!(self, Self::ClosedPane(pane) if pane.unknown.checkout)
    }

    pub fn tab(&self) -> Option<TabId> {
        match self {
            Self::ClosedPane(pane) => Some(pane.tab),
            Self::AgentRun(run, _) => Some(run.tab),
            _ => None,
        }
    }

    pub fn is_earlier_run(&self) -> bool {
        matches!(self, Self::EarlierRun(_) | Self::TestRun)
    }

    /// `left by Claude in “web”, which exited at 13:10`.
    pub fn reason(&self) -> String {
        match self {
            Self::ClosedPane(pane) => {
                let by = pane.agent.map(|agent| format!("{} in ", agent.name()));
                let (by, title) = (by.unwrap_or_default(), pane.title.quoted());
                format!("left by {by}{title}, closed at {}", clock(pane.closed))
            }
            Self::AgentRun(run, title) => {
                let when = run.ended.map_or("—".to_owned(), |(_, when)| clock(when));
                let at = if run.is_exact { "at" } else { "by" };
                let (agent, title) = (run.agent.name(), title.quoted());
                format!("left by {agent} in {title}, which exited {at} {when}")
            }
            Self::EarlierRun(Some(RunKind::Dev)) => {
                "left by an earlier run of a development Overterm".to_owned()
            }
            Self::EarlierRun(_) => "left by Overterm’s earlier run".to_owned(),
            Self::TestRun => "left by a test run".to_owned(),
            Self::DeadLeader(checkout) => format!(
                "its group’s leader is gone; it runs in {}, which no tab shows",
                folder_name(checkout)
            ),
        }
    }
}

/// `13:10`, where the person is.
pub fn clock(time: Timestamp) -> String {
    time.to_zoned_datetime(TimeZone::system()).strftime("%H:%M").to_string()
}

/// Whatever a process carries, some are never left behind.
fn never(process: &Process, snapshot: &Snapshot, checkouts: &[String]) -> bool {
    let Some(program) = snapshot.program(process.id) else { return false };
    let service = program.markers.as_ref().and_then(|markers| markers.service.as_deref());
    program.words.is_detached
        || program.words.is_app_outside(checkouts)
        || service.is_some_and(|service| !service.is_empty() && service != "0")
}

/// `id` or one that started it was kept: a kept server's workers are kept
/// with it.
pub fn is_kept(id: Id, kept: &HashSet<Id>, table: &Table) -> bool {
    !kept.is_empty()
        && (kept.contains(&id)
            || table
                .ancestors(id)
                .take(64)
                .take_while(|above| above.pid() > 1)
                .any(|above| kept.contains(&above.id)))
}

/// Looks for the signs, one process at a time.
pub(crate) struct Signs<'a> {
    snapshot: &'a Snapshot,
    context: &'a Context,
    live: HashSet<&'a str>,
    /// Only asked for by few: made with the first.
    open: OnceCell<HashSet<&'a str>>,
}

impl<'a> Signs<'a> {
    pub fn new(snapshot: &'a Snapshot, context: &'a Context) -> Self {
        let live = context.panes.iter().map(|pane| &*pane.tag).collect();
        Self { snapshot, context, live, open: OnceCell::new() }
    }

    pub fn is_kept(&self, id: Id) -> bool {
        is_kept(id, &self.context.kept, &self.snapshot.table)
    }

    /// The first that fits. What an agent left in a pane that is open is
    /// found where the pane's processes are placed.
    pub fn of(&self, process: &Process) -> Option<Sign> {
        let (snapshot, context) = (self.snapshot, self.context);
        if !process.is_own(snapshot.user) || process.pid() <= 1 || process.is_zombie() {
            return None;
        }
        if process.pid() == context.app || never(process, snapshot, &context.checkouts) {
            return None;
        }
        let facts = snapshot.facts.get(&process.id);
        let markers = facts.and_then(|facts| facts.markers());
        if let Some(tag) = markers.and_then(|markers| markers.tab.as_deref())
            && !self.live.contains(tag)
            && let Some(pane) = context.retired.iter().rev().find(|pane| *pane.tag == *tag)
        {
            return Some(Sign::ClosedPane(pane.clone()));
        }
        let gone = |run: Id| !snapshot.table.is_live(run);
        let run = markers.and_then(|markers| markers.run.as_deref()?.parse::<Run>().ok());
        if let Some(run) = run.filter(|run| context.run != Some(*run) && gone(run.id)) {
            return Some(match run.kind {
                RunKind::Isolated => Sign::TestRun,
                kind => Sign::EarlierRun(Some(kind)),
            });
        }
        let command = facts.and_then(|facts| facts.command()).map_or("", |command| command.text());
        for named in Named::all_in(command) {
            match named {
                // A test that runs has its parent still.
                Named::Test if snapshot.is_adopted(process.id) => return Some(Sign::TestRun),
                Named::Run(id) if context.run.map(|run| run.id) != Some(id) && gone(id) => {
                    return Some(Sign::EarlierRun(None));
                }
                _ => {}
            }
        }
        if process.group > 1
            && process.group != process.pid()
            && process.terminal.is_none()
            && snapshot.table.with_pid(process.group).is_none()
            && snapshot.is_adopted(process.id)
        {
            let checkout = context.checkout_of(facts?.folder.as_ref()?.path()?)?;
            let open = self.open.get_or_init(|| context.open_checkouts());
            return (!open.contains(checkout)).then(|| Sign::DeadLeader(checkout.to_owned()));
        }
        None
    }
}

/// A Stop of many may take it: it is certain, and it neither chose to outlive
/// its terminal nor is in the middle of a change.
pub fn is_bulk_eligible(owner: &Owner, process: &Process, is_writing: bool) -> bool {
    owner.place == Place::LeftBehind
        && owner.certainty == Certainty::Certain
        && !owner.is_kept
        && !is_writing
        && !process.ignores_hang_up
        && !owner.marks.nohup
        && !owner.marks.detached
        && !owner.marks.from_pane
}

/// Something that an agent left.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: Id,
    pub name: String,
    /// The TCP ports it listens on.
    pub ports: Vec<u16>,
}

/// What a run left in its pane, those that listen first.
pub fn left_by(run: &AgentRun, snapshot: &Snapshot, context: &Context) -> Vec<Item> {
    let pane = snapshot.pane(&run.tag).filter(|pane| pane.is_known);
    let Some(pane) = pane else { return Vec::new() };
    let mut items: Vec<Item> = pane
        .tagged
        .iter()
        .filter(|id| run.covers(**id) && !is_kept(**id, &context.kept, &snapshot.table))
        .filter_map(|id| snapshot.table.get(*id))
        .filter(|process| !process.is_zombie() && !never(process, snapshot, &context.checkouts))
        .map(|process| Item {
            id: process.id,
            name: snapshot.name(process.id).to_owned(),
            ports: snapshot.facts.get(&process.id).map(|facts| facts.ports()).unwrap_or_default(),
        })
        .collect();
    items.sort_by_key(|item| (item.ports.is_empty(), item.id));
    items
}

/// `Claude finished — left node :3001 and 2 more running`.
pub fn note(agent: Agent, left: &[Item]) -> String {
    let agent = agent.name();
    let Some(first) = left.first() else { return format!("{agent} finished") };
    let ports: String = first.ports.iter().take(2).map(|port| format!(" :{port}")).collect();
    let more = match left.len() - 1 {
        0 => String::new(),
        more => format!(" and {more} more"),
    };
    format!("{agent} finished — left {}{ports}{more} running", first.name)
}

/// What is remembered of it as long as the app runs. The kept ones the app
/// writes down, with the time the computer was started.
#[derive(Debug, Clone, Default)]
pub struct Ledger {
    retired: Vec<Retired>,
    kept: HashSet<Id>,
    left: HashMap<TabId, Vec<Item>>,
    runs: AgentRuns,
    swept: Option<u64>,
}

impl Ledger {
    pub const KEPT: usize = 256;
    /// How long after an agent's end what it left is read: until then the
    /// hang-up and the shells' own ends work.
    pub const SETTLE: Duration = Duration::from_secs(2);
    const SWEEP: u64 = 60_000_000_000;

    /// Takes a reading. The runs that ended with it are to be
    /// [`settled`](Self::settled) with a reading [`SETTLE`](Self::SETTLE)
    /// later. `interval`: how far apart readings are now.
    pub fn observe(&mut self, snapshot: &Snapshot, interval: Duration) -> Vec<AgentRun> {
        let now = snapshot.now.continuous;
        if snapshot.demand.everything
            && self.swept.is_none_or(|swept| now.saturating_sub(swept) >= Self::SWEEP)
        {
            self.swept = Some(now);
            self.kept.retain(|id| snapshot.table.is_live(*id));
        }
        self.runs.observe(snapshot, (interval * 2 + Duration::from_secs(1)).max(AgentRuns::GAP))
    }

    /// What `run` left, now that it has settled. Its tab's earlier leftovers
    /// that still run stay.
    pub fn settled(&mut self, run: &AgentRun, snapshot: &Snapshot, context: &Context) -> Vec<Item> {
        let left = left_by(run, snapshot, context);
        let mut all = self.left.remove(&run.tab).unwrap_or_default();
        all.retain(|item| {
            snapshot.table.is_live(item.id) && !left.iter().any(|new| new.id == item.id)
        });
        all.extend(left.iter().cloned());
        all.drain(..all.len().saturating_sub(Self::KEPT));
        if !all.is_empty() {
            self.left.insert(run.tab, all);
        }
        left
    }

    /// A command ended in a pane where an agent runs: a reading after
    /// [`SETTLE`](Self::SETTLE) says whether it was the agent, since nobody
    /// may be looking at the pane.
    pub fn may_have_ended(&self, tag: &str) -> bool {
        self.runs.is_running(tag)
    }

    /// How many of what a tab's agents left run still.
    pub fn count(&self, tab: TabId, snapshot: Option<&Snapshot>) -> usize {
        let left = self.left.get(&tab).map_or(&[][..], Vec::as_slice);
        left.iter()
            .filter(|item| snapshot.is_none_or(|snapshot| snapshot.table.is_live(item.id)))
            .count()
    }

    /// A pane closes.
    pub fn retire(&mut self, pane: &Pane, context: &Context, closed: Timestamp) {
        let tab = context.tab(pane.tab);
        self.retired.push(Retired {
            tag: pane.tag.clone(),
            tab: pane.tab,
            title: tab.map(|tab| tab.title.clone()).unwrap_or_default(),
            checkout: tab.and_then(|tab| tab.checkout.clone()),
            agent: tab.and_then(|tab| tab.agent),
            unknown: tab.map(|tab| tab.unknown).unwrap_or_default(),
            closed,
        });
        self.retired.drain(..self.retired.len().saturating_sub(Self::KEPT));
        self.runs.forget(&pane.tag);
    }

    /// Never left behind again, for as long as they run.
    pub fn keep(&mut self, ids: impl IntoIterator<Item = Id>) {
        self.kept.extend(ids);
    }

    pub fn kept(&self) -> &HashSet<Id> {
        &self.kept
    }

    /// Its part of what a reading needs to know.
    pub fn fill(&self, context: &mut Context) {
        context.retired.clone_from(&self.retired);
        context.agent_runs = self.runs.ended().to_vec();
        context.kept.clone_from(&self.kept);
    }
}

/// What an earlier Overterm left, found when this one starts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AtLaunch {
    pub earlier: Vec<Found>,
    /// Left by a test.
    pub test: Vec<Found>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub id: Id,
    pub name: String,
    pub path: Option<String>,
    /// Stop All takes it.
    pub stops: bool,
}

impl AtLaunch {
    pub fn of(snapshot: &Snapshot, owners: &Owners) -> Self {
        let mut all = Self::default();
        for process in snapshot.table.processes() {
            let Some(owner) = owners.get(process.id) else { continue };
            let sign = owner.left_behind.as_deref().filter(|sign| sign.is_earlier_run());
            let (Place::LeftBehind, Some(sign)) = (&owner.place, sign) else { continue };
            let program = snapshot.program(process.id);
            // Whatever it does: terraform is only ever interrupted.
            let is_writing = program.is_some_and(|program| is_terraform(program.executable()));
            let found = Found {
                id: process.id,
                name: snapshot.name(process.id).to_owned(),
                path: program.and_then(|program| program.path.clone()),
                stops: is_bulk_eligible(owner, process, is_writing),
            };
            if *sign == Sign::TestRun { &mut all.test } else { &mut all.earlier }.push(found);
        }
        all
    }

    /// Without those that somebody was asked about.
    #[must_use]
    pub fn without(mut self, is_known: impl Fn(Id) -> bool) -> Self {
        self.earlier.retain(|it| !is_known(it.id));
        self.test.retain(|it| !is_known(it.id));
        self
    }

    pub fn all(&self) -> impl Iterator<Item = &Found> {
        self.earlier.iter().chain(&self.test)
    }

    pub fn is_empty(&self) -> bool {
        self.earlier.is_empty() && self.test.is_empty()
    }

    pub fn title(&self) -> String {
        if self.earlier.is_empty() {
            format!("A test run left {}", counted(self.test.iter()))
        } else {
            format!("Overterm’s earlier run left {}", counted(self.earlier.iter()))
        }
    }

    pub fn detail(&self) -> String {
        let mut lines = Vec::new();
        if !self.earlier.is_empty() && !self.test.is_empty() {
            lines.push(format!("Left by a test run: {}.", counted(self.test.iter())));
        }
        let all = || self.all().filter(|found| !found.stops);
        if all().next().is_some() {
            lines.push(format!(
                "Not in Stop All — they ignore SIGHUP, are terraform’s or are only probably its: \
                 {}. Activity ▸ Left Behind lists them.",
                counted(all())
            ));
        }
        lines.push(
            "Nothing is stopped unless you say so; Activity ▸ Left Behind (3) lists each with its \
             reason."
                .to_owned(),
        );
        lines.join("\n")
    }
}

/// `9 kubectl, 2 acme-server`: the most first.
fn counted<'a>(found: impl Iterator<Item = &'a Found>) -> String {
    let mut counts: HashMap<&str, usize> = HashMap::new();
    for found in found {
        *counts.entry(&found.name).or_default() += 1;
    }
    let mut counts: Vec<(usize, &str)> =
        counts.into_iter().map(|(name, count)| (count, name)).collect();
    counts.sort_by(|one, two| two.0.cmp(&one.0).then(one.1.cmp(two.1)));
    let named: Vec<String> =
        counts.iter().take(4).map(|(count, name)| format!("{count} {name}")).collect();
    let more = match counts.len().saturating_sub(4) {
        0 => String::new(),
        more => format!(" and {more} more names"),
    };
    named.join(", ") + &more
}

#[cfg(test)]
pub(crate) mod tests;
