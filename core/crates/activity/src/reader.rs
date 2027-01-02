//! Makes one reading of the computer after the other, and keeps between them
//! what needs no second look: programs, what their counters were, where their
//! sockets are.
//!
//! - A process is itself, not its number: another with the same number begins
//!   anew. One that runs another program (`exec`) is read again.
//! - What was read of a process stays until it ends, also while nobody looks
//!   at it: two panes that are looked at in turn both have their rates.
//! - A reading takes on only so many new programs at once. The ones that were
//!   asked for come first, then the oldest; the rest are named shortly until
//!   a later reading.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::{Duration, Instant};

use crate::agent::Agent;
use crate::command::{Command, Masker};
use crate::context::Context;
use crate::folders::{Folders, Request};
use crate::meters::{Counters, Meters};
use crate::origin::Markers;
use crate::process::{Id, Os, Process, User};
use crate::ring::Ring;
use crate::snapshot::{
    Constants, Cost, Demand, Facts, Folder, PaneSlice, Program, Responsible, Snapshot,
};
use crate::sockets::{SocketReader, Sockets};
use crate::system::{Identity, Listed, System, Wants};
use crate::table::Table;
use crate::text::file_name;
use crate::usage::{Baselines, Rates, Usage};

#[derive(Debug, Clone, Copy)]
pub(crate) struct Limits {
    /// New programs a reading.
    pub programs: usize,
    /// How long those may take: masking is most of it.
    pub panes_time: Duration,
    pub all_time: Duration,
    /// Programs that are remembered. Of a computer that runs more, those that
    /// nobody asked for are named shortly.
    pub known: usize,
    pub folders: usize,
    /// New processes a pane's tree reads at once: most of a build's end
    /// before the next reading.
    pub new_in_pane: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            programs: 200,
            panes_time: Duration::from_millis(4),
            all_time: Duration::from_millis(24),
            known: 32_768,
            folders: 200,
            new_in_pane: 16,
        }
    }
}

enum Read<T> {
    Waiting,
    Got(T),
    Refused,
}

impl<T> Read<T> {
    fn is_waiting(&self) -> bool {
        matches!(self, Self::Waiting)
    }

    fn from(read: Option<T>) -> Self {
        read.map_or(Self::Refused, Self::Got)
    }

    fn get(&self) -> Option<&T> {
        match self {
            Self::Got(read) => Some(read),
            _ => None,
        }
    }
}

struct Known {
    /// It changes when the process runs another program.
    short_name: String,
    identity: Identity,
    command: Read<Command>,
    markers: Read<Markers>,
    program: Arc<Program>,
    responsible: Option<Option<Id>>,
    /// The last reading that wanted it.
    used: u64,
    /// When it is asked once more, on the clock of the starts: it had only just
    /// begun as it said nothing of itself.
    again: Option<u64>,
}

/// Until then a program has only just begun. One that is looked at as it takes
/// another's place has its own name already and is protected as the other was
/// still: a server that `nohup` starts, which is Apple's and says nothing.
const FRESH: Duration = Duration::from_secs(2);

pub(crate) struct Reader {
    system: Arc<dyn System>,
    masker: Arc<dyn Masker>,
    limits: Limits,
    number: u64,
    known: HashMap<Id, Known>,
    /// The clock of the starts at this reading, and what runs another program
    /// than at the last.
    clock: u64,
    changed: HashSet<Id>,
    baselines: Baselines,
    sockets: Box<dyn SocketReader>,
    folders: Folders,
    counters: Option<(Counters, u64)>,
    /// Whatever ran at the last reading, and when that was.
    last: (HashSet<Id>, u64),
    terminals: HashMap<u64, Option<String>>,
    users: HashMap<User, Option<Arc<str>>>,
    history: Arc<Ring>,
    pace: Pace,
    constants: Constants,
}

/// The new programs that a reading may take on.
struct Budget {
    left: usize,
    until: u64,
    /// Those that it couldn't.
    unread: HashSet<Id>,
}

impl Reader {
    pub fn new(system: Arc<dyn System>, masker: Arc<dyn Masker>, limits: Limits) -> Self {
        let sockets = system.sockets();
        let folders = Folders::new(system.clone());
        let constants = system.constants();
        Self {
            system,
            masker,
            limits,
            number: 0,
            known: HashMap::new(),
            clock: 0,
            changed: HashSet::new(),
            baselines: Baselines::default(),
            sockets,
            folders,
            counters: None,
            last: (HashSet::new(), 0),
            terminals: HashMap::new(),
            users: HashMap::new(),
            history: Arc::default(),
            pace: Pace::default(),
            constants,
        }
    }

    /// `None` where the system doesn't list its processes. `is_lookup`:
    /// somebody waits for the answer, so nothing new is left for later, and
    /// what it costs says nothing of how busy the computer is.
    pub fn read(
        &mut self,
        demand: &Demand,
        context: &Context,
        is_lookup: bool,
    ) -> Option<Snapshot> {
        let begun = Instant::now();
        let system = self.system.clone();
        // Before the list: what starts meanwhile is after this reading.
        let now = system.now();
        let listed = system.processes()?;
        self.number += 1;
        let user = system.user();
        let mut cost = Cost::default();

        let mut usages: HashMap<Id, Usage> = HashMap::new();
        let mut processes = Vec::with_capacity(listed.len());
        for Listed { process, usage } in listed {
            usages.extend(usage.map(|usage| (process.id, usage)));
            processes.push(process);
        }
        let table = Arc::new(Table::new(processes));
        let live: HashSet<Id> = table.processes().iter().map(|process| process.id).collect();
        self.known.retain(|id, _| live.contains(id));
        self.baselines.keep(&live);
        self.sockets.begin(&live);
        self.folders.keep(&live);
        self.clock = now.clock;
        self.changed.clear();
        for process in table.processes() {
            let known = self.known.get(&process.id);
            if known.is_some_and(|known| known.short_name != process.short_name) {
                self.known.remove(&process.id);
                self.changed.insert(process.id);
            }
        }

        let trees: Vec<Vec<Id>> = context
            .panes
            .iter()
            .map(|pane| {
                let root = pane.root.filter(|root| table.get(*root).is_some());
                root.map(|root| table.tree(root)).unwrap_or_default()
            })
            .collect();
        let in_trees: HashSet<Id> = trees.iter().flatten().copied().collect();
        let read: Vec<(usize, &str)> = context
            .panes
            .iter()
            .enumerate()
            .filter(|(_, pane)| demand.reads(pane))
            .map(|(at, pane)| (at, &*pane.tag))
            .collect();
        let helpers = if demand.reads_panes() { helpers(context, &table) } else { Vec::new() };
        let mut focus: Vec<Id> = demand.focus.iter().copied().collect();
        focus.retain(|id| live.contains(id));
        focus.sort_unstable();

        // Programs: first what was asked for, then the rest.
        let time = if demand.everything { self.limits.all_time } else { self.limits.panes_time };
        let mut budget = Budget {
            left: self.limits.programs,
            // The list alone may have taken as long.
            until: system.now().uptime + time.as_nanos() as u64,
            unread: HashSet::new(),
        };
        // Only where the last reading was just now is what it hadn't new.
        let last_time = Rates::MOST.as_nanos() as u64;
        let settles = !is_lookup
            && !demand.everything
            && !self.last.0.is_empty()
            && now.uptime.saturating_sub(self.last.1) <= last_time;
        let mut first = focus.clone();
        let mut waiting = vec![0; context.panes.len()];
        for (pane, _) in &read {
            let mut new = 0;
            for id in &trees[*pane] {
                let is_new = settles
                    && !self.known.contains_key(id)
                    && !self.last.0.contains(id)
                    && !table.get(*id).is_some_and(reads_at_once);
                new += usize::from(is_new);
                if is_new && new > self.limits.new_in_pane && !demand.focus.contains(id) {
                    budget.unread.insert(*id);
                    waiting[*pane] += 1;
                } else {
                    first.push(*id);
                }
            }
        }
        first.extend(&helpers);
        let tags: HashSet<&str> = read.iter().map(|(_, tag)| *tag).collect();
        for roots in self.carrying(&tags).values() {
            for root in roots {
                first.push(*root);
                first.extend(table.tree(*root));
            }
        }
        self.last = (live, now.uptime);
        let mut seen: HashSet<Id> = HashSet::with_capacity(first.len());
        first.retain(|id| seen.insert(*id));
        let reads = |id: &Id, command| {
            let markers = !in_trees.contains(id);
            Wants { command, markers, ..Wants::default() }
        };
        for process in first.iter().filter_map(|id| table.get(*id)) {
            self.learn(process, reads(&process.id, true), &mut budget, &mut cost);
        }
        let has_room = |reader: &Self, id: &Id| {
            reader.known.len() < reader.limits.known || reader.known.contains_key(id)
        };
        if demand.reads_panes() {
            for process in table.processes() {
                let id = &process.id;
                let is_first = seen.contains(id) || in_trees.contains(id);
                if process.is_own(user) && !is_first && has_room(self, id) {
                    self.learn(process, reads(id, demand.everything), &mut budget, &mut cost);
                }
            }
        }
        if demand.everything {
            for process in table.processes() {
                let is_first = seen.contains(&process.id);
                if !process.is_own(user) && !is_first && has_room(self, &process.id) {
                    self.learn(process, Wants::default(), &mut budget, &mut cost);
                }
            }
        }

        // The panes, with what this reading found to carry their tags.
        let mut carrying = self.carrying(&tags);
        let mut panes = Vec::with_capacity(read.len());
        for (at, _) in &read {
            let pane = &context.panes[*at];
            let tree = trees[*at].clone();
            let mut in_pane: HashSet<Id> = tree.iter().copied().collect();
            let mut tagged = Vec::new();
            for root in carrying.remove(&*pane.tag).unwrap_or_default() {
                if in_pane.contains(&root) {
                    continue;
                }
                for id in std::iter::once(root).chain(table.tree(root)) {
                    if in_pane.insert(id) {
                        tagged.push(id);
                        if let Some(process) = table.get(id) {
                            self.learn(process, reads(&id, true), &mut budget, &mut cost);
                        }
                    }
                }
            }
            let agent = tree.iter().find_map(|id| {
                let agent = match self.known.get(id) {
                    Some(known) => known.program.agent(),
                    None => Agent::of_process(&table.get(*id)?.short_name),
                };
                Some((*id, agent?))
            });
            panes.push(PaneSlice {
                tag: pane.tag.clone(),
                tab: pane.tab,
                root: pane.root.filter(|root| table.get(*root).is_some()),
                is_known: pane.root.is_some(),
                tree,
                tagged,
                agent,
                waiting: waiting[*at],
            });
        }

        // What moves: counters, sockets, folders.
        let wanted: Vec<Id> = if demand.everything {
            table.processes().iter().map(|process| process.id).collect()
        } else {
            let mut wanted: Vec<Id> = Vec::new();
            for pane in &panes {
                wanted.extend(pane.placed());
            }
            wanted.extend(helpers.iter().chain(&focus));
            let mut seen = HashSet::with_capacity(wanted.len());
            wanted.retain(|id| seen.insert(*id));
            wanted
        };
        let requests: Vec<Request> = panes
            .iter()
            .filter_map(|pane| Some(Request { id: pane.agent?.0, always: true }))
            .chain(focus.iter().map(|id| Request { id: *id, always: false }))
            .chain(may_be_left(demand, &table, &in_trees, user))
            .filter(|request| table.get(request.id).is_some_and(|process| process.is_own(user)))
            .collect();
        let mut folders = if requests.is_empty() {
            HashMap::new()
        } else {
            self.folders.read(&requests, self.limits.folders)
        };
        let asks_responsible = demand.everything && context.app_services && system.os() == Os::Mac;
        let mut facts = HashMap::with_capacity(wanted.len());
        for process in wanted.iter().filter_map(|id| table.get(*id)) {
            let id = process.id;
            let is_own = process.is_own(user) && !process.is_zombie();
            // macOS tells only of one's own; the others of nearly all.
            let usage = if process.is_zombie() || (system.os() == Os::Mac && !is_own) {
                None
            } else {
                system.usage(id, usages.get(&id))
            };
            cost.usages += usize::from(usage.is_some());
            let rates = usage.and_then(|usage| self.baselines.record(id, usage));
            let sockets = if is_own { self.sockets.read(id) } else { None };
            cost.sockets += usize::from(sockets.is_some());
            let sockets = sockets.map(|mut sockets| {
                if !demand.everything && !demand.focus.contains(&id) {
                    sockets.all.retain(|socket| socket.is_listener());
                }
                Arc::new(sockets)
            });
            let responsible = match (self.known.get_mut(&id), asks_responsible && is_own) {
                (Some(known), true) => responsible(&*system, process, known, &table),
                _ => Responsible::Unread,
            };
            let folder = folders.remove(&id);
            let moving = Moving { usage, rates, sockets, folder, responsible };
            facts.insert(id, Arc::new(self.facts(process, moving)));
        }

        let meters = if demand.reads_meters() { self.meters(now.uptime) } else { None };
        self.forget_oldest(&wanted);
        let (terminals, users) = self.names(&table, demand.everything);
        cost.time = begun.elapsed();
        if !is_lookup {
            self.pace.record(cost.time, demand.everything, cost.usages, now.uptime);
        }
        let mut snapshot = Snapshot {
            number: self.number,
            demand: demand.clone(),
            now,
            os: system.os(),
            user,
            table,
            facts,
            panes,
            helpers,
            foreign: if demand.everything { self.sockets.others() } else { Vec::new() },
            unread: budget.unread.len(),
            is_slowed: self.pace.is_slowed,
            meters,
            awake: if demand.everything { system.awake() } else { None },
            terminals,
            users,
            history: Arc::default(),
            constants: self.constants.clone(),
            cost,
        };
        Arc::make_mut(&mut self.history).merge(&snapshot);
        snapshot.history = self.history.clone();
        snapshot.cost.time = begun.elapsed();
        Some(snapshot)
    }

    /// Every folder that was asked for is known.
    #[cfg(test)]
    pub fn has_folders(&self) -> bool {
        self.folders.is_quiet()
    }

    /// Those whose environment names one of these panes, oldest first.
    fn carrying(&self, tags: &HashSet<&str>) -> HashMap<String, Vec<Id>> {
        let mut found: HashMap<String, Vec<Id>> = HashMap::new();
        for (id, known) in &self.known {
            let tag = known.markers.get().and_then(|markers| markers.tab.as_deref());
            if let Some(tag) = tag.filter(|tag| tags.contains(tag)) {
                found.entry(tag.to_owned()).or_default().push(*id);
            }
        }
        found.values_mut().for_each(|ids| ids.sort_unstable());
        found
    }

    /// Reads what isn't known of a process yet, if the reading may.
    fn learn(&mut self, process: &Process, wants: Wants, budget: &mut Budget, cost: &mut Cost) {
        let id = process.id;
        let is_own = process.is_own(self.system.user()) && !process.is_zombie();
        let wants = Wants {
            command: wants.command && is_own,
            markers: wants.markers && is_own,
            ..Wants::default()
        };
        let known = self.known.get(&id);
        let is_due = known.is_some_and(|it| it.again.is_some_and(|again| again <= self.clock));
        let needs = is_due
            || known.is_none_or(|known| {
                (wants.command && known.command.is_waiting())
                    || (wants.markers && known.markers.is_waiting())
            });
        if !needs {
            return;
        }
        if budget.left == 0 || self.system.now().uptime > budget.until {
            budget.unread.insert(id);
            return;
        }
        budget.left -= 1;
        budget.unread.remove(&id);
        let mut is_first = false;
        let mut known = match self.known.remove(&id) {
            Some(known) if !is_due => known,
            before => {
                is_first = before.is_none();
                cost.programs += 1;
                let identity = self.system.identity(id);
                let is_hidden = identity.signing.is_some_and(|signing| signing.restricted);
                Known {
                    short_name: process.short_name.clone(),
                    program: Arc::new(Program::new(String::new(), None, None)),
                    identity,
                    command: if is_own { Read::Waiting } else { Read::Refused },
                    markers: if is_own && !is_hidden { Read::Waiting } else { Read::Refused },
                    responsible: None,
                    used: 0,
                    again: None,
                }
            }
        };
        let wants = Wants {
            command: wants.command && known.command.is_waiting(),
            markers: wants.markers && known.markers.is_waiting(),
            ..Wants::default()
        };
        let name = name(process, &known.identity);
        if wants.command || wants.markers {
            let arguments = self.system.arguments(id, wants);
            if wants.command {
                cost.commands += 1;
                let program = known.identity.path.as_deref().map_or(&*name, file_name);
                let masked = |raw| Command::masked(raw, Some(program), &*self.masker);
                known.command = Read::from(arguments.command.map(masked));
            }
            if wants.markers {
                known.markers = Read::from(arguments.markers);
            }
        }
        let path = known.identity.path.clone();
        known.program = Arc::new(Program {
            is_read: !known.command.is_waiting(),
            hides_origin: is_own && matches!(known.markers, Read::Refused),
            signing: known.identity.signing,
            markers: known.markers.get().cloned(),
            ..Program::new(name, path, known.command.get().cloned())
        });
        known.used = self.number;
        let fresh = FRESH.as_micros() as u64;
        let is_fresh = self.changed.contains(&id) || self.clock.saturating_sub(id.start) < fresh;
        let said_nothing =
            matches!(known.command, Read::Refused) || matches!(known.markers, Read::Refused);
        if is_first && is_own && is_fresh && said_nothing {
            known.again = Some(self.clock + fresh);
        }
        self.known.insert(id, known);
    }

    fn facts(&mut self, process: &Process, moving: Moving) -> Facts {
        let program = match self.known.get_mut(&process.id) {
            Some(known) => {
                known.used = self.number;
                known.program.clone()
            }
            None => Arc::new(Program {
                is_read: false,
                ..Program::new(process.short_name.clone(), None, None)
            }),
        };
        let Moving { usage, rates, sockets, folder, responsible } = moving;
        Facts { program, usage, rates, sockets, folder, responsible }
    }

    fn meters(&mut self, now: u64) -> Option<Meters> {
        let counters = self.system.counters()?;
        let before = self.counters.take().filter(|(_, at)| {
            now.checked_sub(*at).is_some_and(|by| by <= Rates::MOST.as_nanos() as u64)
        });
        let before = before.as_ref().map(|(before, at)| (before, Duration::from_nanos(now - at)));
        let meters = Meters::new(counters, before);
        self.counters = Some((meters.counters.clone(), now));
        Some(meters)
    }

    /// Over the limit, those go that nobody has wanted for longest.
    fn forget_oldest(&mut self, wanted: &[Id]) {
        let over = self.known.len().saturating_sub(self.limits.known);
        if over == 0 {
            return;
        }
        let wanted: HashSet<&Id> = wanted.iter().collect();
        let mut order: Vec<(bool, u64, Id)> =
            self.known.iter().map(|(id, known)| (wanted.contains(id), known.used, *id)).collect();
        order.sort_unstable();
        for (_, _, id) in order.into_iter().take(over) {
            self.known.remove(&id);
        }
    }

    /// The names of terminals and of users: asked for once each.
    fn names(
        &mut self,
        table: &Table,
        everything: bool,
    ) -> (HashMap<u64, String>, HashMap<User, Arc<str>>) {
        let mut terminals = HashMap::new();
        let mut users = HashMap::new();
        if !everything {
            return (terminals, users);
        }
        for process in table.processes() {
            if let Some(terminal) = process.terminal {
                let name = self
                    .terminals
                    .entry(terminal)
                    .or_insert_with(|| self.system.terminal_name(terminal));
                terminals.extend(name.clone().map(|name| (terminal, name)));
            }
            let user = process.users.effective;
            if !users.contains_key(&user) {
                let name = self
                    .users
                    .entry(user)
                    .or_insert_with(|| self.system.user_name(user).map(Arc::from));
                users.extend(name.clone().map(|name| (user, name)));
            }
        }
        (terminals, users)
    }
}

struct Moving {
    usage: Option<Usage>,
    rates: Option<Rates>,
    sockets: Option<Arc<Sockets>>,
    folder: Option<Folder>,
    responsible: Responsible,
}

/// A process with no parent, no terminal and a group whose leader is gone was
/// left behind if it works in a checkout nobody looks at.
fn may_be_left<'a>(
    demand: &Demand,
    table: &'a Table,
    in_trees: &'a HashSet<Id>,
    user: User,
) -> impl Iterator<Item = Request> + 'a {
    let processes = if demand.everything { table.processes() } else { &[] };
    processes
        .iter()
        .filter(move |process| {
            process.is_own(user)
                && process.terminal.is_none()
                && process.group > 1
                && process.group != process.pid()
                && !in_trees.contains(&process.id)
                && table.with_pid(process.group).is_none()
        })
        .map(|process| Request { id: process.id, always: false })
}

/// Read once, and kept as the process itself: a number would be whoever's has
/// it after the app quit. Once that one is gone, the answer is unread.
fn responsible(
    system: &dyn System,
    process: &Process,
    known: &mut Known,
    table: &Table,
) -> Responsible {
    if known.responsible.is_none() {
        let Some(pid) = system.responsible(process.id) else { return Responsible::Unread };
        // No younger than the process itself, as what started it is.
        let above = table.with_pid(pid).map(|above| above.id);
        known.responsible =
            Some(above.filter(|id| *id != process.id && id.start <= process.id.start));
    }
    match known.responsible.flatten() {
        None => Responsible::Nobody,
        Some(id) if table.get(id).is_some() => Responsible::By(id),
        Some(_) => Responsible::Unread,
    }
}

/// What a row calls it: the name it runs as, completed from its file's where
/// the system cuts it.
fn name(process: &Process, identity: &Identity) -> String {
    let file = identity.path.as_deref().map(file_name).filter(|file| !file.is_empty());
    let short = &process.short_name;
    match (&identity.name, file) {
        (Some(name), Some(file)) if name == short && file.starts_with(name.as_str()) => file.into(),
        (Some(name), _) if !name.is_empty() => name.clone(),
        (_, file) => file.unwrap_or(short).into(),
    }
}

/// A shell, what a person started, and an agent are known at once, however
/// much starts with them.
fn reads_at_once(process: &Process) -> bool {
    process.session_leader
        || process.terminal_group == Some(process.pid())
        || Agent::of_process(&process.short_name).is_some()
}

/// What Overterm started but for the panes, with everything below.
fn helpers(context: &Context, table: &Table) -> Vec<Id> {
    // A context without an app would have everything below the first process.
    let app = table.with_pid(context.app).filter(|app| app.pid() > 1);
    let Some(app) = app else { return Vec::new() };
    let roots: HashSet<Id> = context.panes.iter().filter_map(|pane| pane.root).collect();
    table
        .children(app.id)
        .filter(|child| child.short_name != "login" && !roots.contains(&child.id))
        .flat_map(|child| std::iter::once(child.id).chain(table.tree(child.id)))
        .collect()
}

/// Readings are further apart on a computer that is busy: three slow ones in
/// a row say so, and a minute of quick ones ends it.
#[derive(Debug, Default)]
struct Pace {
    is_slowed: bool,
    slow: u32,
    last_slow: u64,
}

impl Pace {
    const PANES: Duration = Duration::from_millis(4);
    const EVERYTHING: Duration = Duration::from_millis(12);
    const PER_PROCESS: Duration = Duration::from_micros(10);
    const RECOVERY: u64 = 60_000_000_000;

    fn record(&mut self, cost: Duration, everything: bool, processes: usize, now: u64) {
        let budget = if everything {
            // Enough for the thousand of a full computer, and more for more.
            Self::EVERYTHING + Self::PER_PROCESS * processes.saturating_sub(1_000) as u32
        } else {
            Self::PANES + Self::PER_PROCESS * processes as u32
        };
        if cost > budget * 4 {
            self.slow += 1;
            self.last_slow = now;
            self.is_slowed |= self.slow >= 3;
        } else {
            self.slow = 0;
            self.is_slowed &= now < self.last_slow + Self::RECOVERY;
        }
    }
}

#[cfg(test)]
mod tests;
