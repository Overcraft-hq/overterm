//! What a page shows of a reading: the rows, made once a reading, and the
//! lists, made again whenever the person sorts, folds or filters.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::column::{Column, PortColumn, Sort};
use crate::context::Context;
use crate::ended::{Ended, Finished, Remembered};
use crate::filter::Filter;
use crate::left_behind::Sign;
use crate::list::{Builder, Fold, Folds, Grouping, Item, LeftIn, Listed, Name, Scope, is_in_tree};
use crate::owner::Owners;
use crate::ports::{Container, Inputs, Launchd, Others, PortFold, PortRow, ports};
use crate::process::Id;
use crate::row::{Calendar, Maker, Row, mark_moved};
use crate::snapshot::Snapshot;
use crate::subject::{Known, Subject};

/// One reading, ready to be shown: a row for each process, whose each is,
/// and what has ended since.
#[derive(Debug, Clone)]
pub struct Census {
    pub snapshot: Arc<Snapshot>,
    pub context: Arc<Context>,
    pub known: Arc<Known>,
    pub owners: Owners,
    pub calendar: Calendar,
    /// In the order of the processes' numbers.
    pub rows: Vec<Arc<Row>>,
    /// Those of the reading before that have ended: shown once more.
    pub gone: Vec<Arc<Row>>,
    /// What ended in the tabs in the last quarter of an hour, newest first.
    pub ended: Vec<Ended>,
    remembered: Vec<Remembered>,
}

impl Census {
    /// How long a new process is marked as one.
    pub const NEW: Duration = Duration::from_secs(3);

    /// `before`: the census shown until now. Without one, nothing is new and
    /// nothing has ended.
    pub fn new(
        snapshot: Arc<Snapshot>,
        context: Arc<Context>,
        known: Arc<Known>,
        zone: TimeZone,
        before: Option<&Self>,
    ) -> Self {
        let now = snapshot.now.wall;
        let calendar = Calendar::new(zone, now);
        let owners = Owners::of(&snapshot, &context);
        let was: HashMap<Id, &Row> = before
            .iter()
            .flat_map(|before| before.rows.iter().map(|row| (row.id(), &**row)))
            .collect();
        let is_same_day = before.is_some_and(|before| before.calendar.is_same_day(&calendar));
        let mut maker = Maker::new(&snapshot, &context, &owners, &known, &calendar);
        let mut rows: Vec<Row> = Vec::with_capacity(snapshot.table.len());
        for process in snapshot.table.processes() {
            let was = was.get(&process.id).copied();
            let mut row = maker.row(process, was.filter(|_| is_same_day));
            row.new_since = match (was, before) {
                (Some(was), _) => was.new_since.filter(|since| {
                    now.duration_since(*since).try_into().unwrap_or(Duration::ZERO) < Self::NEW
                }),
                // One that was there before the last reading and wasn't in it
                // isn't new.
                (None, Some(before)) => (row.started > before.snapshot.now.wall).then_some(now),
                (None, None) => None,
            };
            rows.push(row);
        }
        mark_moved(&mut rows, &context);

        let is_repeated = before.is_some_and(|before| before.snapshot.number == snapshot.number);
        let gone = match before {
            Some(before) if is_repeated => before.gone.clone(),
            Some(before) => before
                .rows
                .iter()
                .filter(|row| snapshot.table.get(row.id()).is_none())
                .map(|row| Arc::new(row.ended()))
                .collect(),
            None => Vec::new(),
        };
        let remembered_before = before.map_or(&[][..], |before| &before.remembered);
        let by_id: HashMap<Id, &Remembered> =
            remembered_before.iter().map(|process| (process.id, process)).collect();
        let remembered = rows
            .iter()
            .filter_map(|row| {
                Remembered::of(row, by_id.get(&row.id()).copied(), &snapshot, &owners)
            })
            .collect();
        let kept = before.map_or(&[][..], |before| &before.ended);
        let ended = Ended::merged(kept, remembered_before, &snapshot);
        Self {
            owners,
            calendar,
            rows: rows.into_iter().map(Arc::new).collect(),
            gone,
            ended,
            remembered,
            snapshot,
            context,
            known,
        }
    }

    pub fn row(&self, id: Id) -> Option<&Arc<Row>> {
        // Oldest first, as the table has them: a number may have come round again.
        let at = self.rows.binary_search_by_key(&id, |row| row.id()).ok()?;
        self.rows.get(at)
    }

    /// A process as a verb sees it.
    pub fn subject(&self, id: Id) -> Option<Subject> {
        Subject::read(id, &self.snapshot, &self.owners, &self.context, &self.known)
    }

    /// Where a row that was left behind is listed.
    pub fn left_in(&self, row: &Row) -> LeftIn {
        LeftIn::of(row, &self.context)
    }

    /// The rows that Stop All Certain takes where `row` is listed.
    pub fn certain_beside(&self, row: &Row) -> Vec<Arc<Row>> {
        let place = LeftIn::of(row, &self.context);
        let is_beside = |other: &&Arc<Row>| {
            other.is_left_behind() && other.is_certain && LeftIn::of(other, &self.context) == place
        };
        self.rows.iter().filter(is_beside).cloned().collect()
    }

    /// Finds out how those that ended did ([`Ended`]).
    ///
    /// `finished`: what a pane has finished, by its tag; `None` where it is
    /// closed. `sent`: what Activity sent a process last, and when.
    pub fn settle(
        &mut self,
        finished: impl Fn(&str) -> Option<Vec<Finished>>,
        sent: &HashMap<Id, (String, Timestamp)>,
    ) {
        Ended::settle(&mut self.ended, finished, sent, self.snapshot.now.wall);
    }

    /// It runs in one of this run's tabs, or was left by one: all that a
    /// test run may show.
    pub(crate) fn is_of_this_run(row: &Row) -> bool {
        let sign = row.owner.as_ref().and_then(|owner| owner.left_behind.as_deref());
        row.tab.is_some() || matches!(sign, Some(Sign::ClosedPane(_) | Sign::AgentRun(..)))
    }
}

/// The three lists of the page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Processes,
    Listening,
    LeftBehind,
}

impl Section {
    pub const ALL: [Self; 3] = [Self::Processes, Self::Listening, Self::LeftBehind];

    pub fn title(self) -> &'static str {
        match self {
            Self::Processes => "Processes",
            Self::Listening => "Listening",
            Self::LeftBehind => "Left Behind",
        }
    }

    /// As files have it.
    pub fn word(self) -> &'static str {
        match self {
            Self::Processes => "processes",
            Self::Listening => "listening",
            Self::LeftBehind => "leftBehind",
        }
    }
}

/// How the person looks at it.
#[derive(Debug, Clone, PartialEq)]
pub struct View {
    pub scope: Scope,
    pub grouping: Grouping,
    pub is_tree: bool,
    pub folds: Folds,
    pub filter: String,
    pub port_filter: String,
    pub sort: Sort<Column>,
    pub port_sort: Sort<PortColumn>,
    /// Other users' processes too.
    pub everyone: bool,
    /// Connections beside the listeners, and the file system's sockets.
    pub connections: bool,
    pub unix: bool,
    /// A process that a link leads to.
    pub reveal: Option<Id>,
    /// How many processes a group shows until it is unfolded.
    pub most: usize,
    /// A test run shows its own tabs alone, and counts the rest.
    pub is_isolated: bool,
}

impl Default for View {
    fn default() -> Self {
        Self {
            scope: Scope::default(),
            grouping: Grouping::default(),
            is_tree: true,
            folds: Folds::new(),
            filter: String::new(),
            port_filter: String::new(),
            sort: Sort::down(Column::Cpu),
            port_sort: Sort::up(PortColumn::Port),
            everyone: true,
            connections: false,
            unix: false,
            reveal: None,
            most: 500,
            is_isolated: false,
        }
    }
}

/// What others say of the computer: containers, launchd, other users'
/// listeners.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Beside {
    pub containers: Vec<Container>,
    pub launchd: Launchd,
    pub others: Others,
}

#[derive(Debug, Clone)]
pub struct Page {
    /// Every process in the scope that the filter lets through, in the order
    /// of the sort.
    pub rows: Vec<Arc<Row>>,
    /// The same as they are listed.
    pub items: Vec<Item>,
    pub left_behind: Vec<Item>,
    /// The listeners, and the connections where they are asked for.
    pub ports: Vec<PortRow>,
    /// What isn't listed until it is unfolded, with how many there are and
    /// whether it is folded.
    pub port_folds: Vec<(PortFold, usize, bool)>,
    /// Every listener in the scope, whatever the filter says.
    pub listeners: Vec<PortRow>,
    /// Connections past the most that are listed.
    pub dropped: usize,
    pub summary: Summary,
}

/// What is said around the lists.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Summary {
    /// Every process of the computer, and this user's.
    pub processes: usize,
    pub own: usize,
    /// Those that are shown, and of them those the filter asks for.
    pub shown: usize,
    pub matched: usize,
    pub left_behind: usize,
    pub listening: usize,
    /// Listeners that another computer can reach.
    pub exposed: usize,
    /// Of this user's processes.
    pub threads: u64,
    /// Watts, of this user's processes. `None` where nothing says it.
    pub energy: Option<f64>,
    /// The five that use most.
    pub busiest: Vec<Arc<Row>>,
    /// Ended, and not yet taken note of by their parent.
    pub zombies: usize,
    /// What is stopped in the tabs or was left behind, whoever stopped it.
    pub stopped: Vec<Id>,
    /// How many processes this user may have.
    pub limit: Option<u32>,
    /// Processes left for a later reading.
    pub unread: usize,
    /// This user's programs that don't say who started them. The system's own
    /// aren't counted: macOS shows nobody's environment of those.
    pub untold: usize,
    /// Nothing can be said of what a process uses a second until a second
    /// reading.
    pub has_rates: bool,
}

impl Summary {
    const BUSIEST: usize = 5;
    const STOPPED: usize = 1_000;

    /// Beside what was left behind: what the list can't know.
    pub fn untold_words(&self) -> Option<String> {
        let what = match self.untold {
            0 => return None,
            1 => "1 program of yours doesn’t say who started it".to_owned(),
            all => format!("{} programs of yours don’t say who started them", thousands(all)),
        };
        Some(format!("{what}: one that was left behind isn’t listed as that."))
    }

    /// `9,100 of 10,666 processes`, once a new one may soon be refused.
    pub fn near_limit(&self) -> Option<String> {
        let limit = self.limit.filter(|limit| *limit > 0)? as usize;
        (self.own * 5 > limit * 4)
            .then(|| format!("{} of {} processes", thousands(self.own), thousands(limit)))
    }
}

/// `10,666`.
pub fn thousands(number: usize) -> String {
    let digits = number.to_string();
    let mut words = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            words.push(',');
        }
        words.push(digit);
    }
    words
}

/// How far up a match shows what it runs under.
const ABOVE: usize = 256;

impl Page {
    pub fn new(census: &Census, view: &View, beside: &Beside) -> Self {
        let Census { snapshot, context, calendar, .. } = census;
        let now = snapshot.now.wall;
        let is_in = |row: &&Arc<Row>| {
            (view.everyone || row.is_own)
                && (!view.is_isolated || Census::is_of_this_run(row))
                && view.scope.has(row, context)
        };
        let in_scope: Vec<Arc<Row>> = census.rows.iter().filter(is_in).cloned().collect();
        let shown: Vec<Arc<Row>> =
            in_scope.iter().chain(census.gone.iter().filter(is_in)).cloned().collect();

        let filter = Filter::new(&view.filter);
        let listed = listed(&shown, &filter, now, view, snapshot);
        let listed = view.sort.rows(&listed, snapshot);
        let builder = |containers: Vec<_>| Builder {
            snapshot,
            context,
            folds: &view.folds,
            containers,
            is_tree: view.is_tree,
            is_filtered: !filter.is_empty(),
            reveal: view.reveal,
            most: view.most,
            items: Vec::new(),
        };
        // A tab has its panes alone, and a filtered list what matches.
        let has_containers = filter.is_empty() && !matches!(view.scope, Scope::Tab(_));
        let containers = beside.containers.iter().filter(|_| has_containers).collect();
        let mut list = builder(containers);
        list.list(&listed, view.grouping);
        let mut left = builder(Vec::new());
        left.left_behind(&listed);

        let port_filter = Filter::new(&view.port_filter);
        let made = ports(
            &in_scope,
            &Inputs {
                snapshot,
                context,
                containers: &beside.containers,
                launchd: &beside.launchd,
                others: &beside.others,
                scope: &view.scope,
                calendar,
                everyone: view.everyone && !view.is_isolated,
                connections: view.connections || port_filter.asks_connections(),
                unix: view.unix,
            },
        );
        let (shown_ports, port_folds) = folded(&made.listeners, view, &port_filter);
        let mut ports = view.port_sort.ports(&shown_ports);
        let connections = view.port_sort.ports(&made.connections);
        ports.extend(connections.into_iter().filter(|row| port_filter.fits_port(row)));

        let summary = Summary {
            shown: shown.iter().filter(|row| !row.is_ended).count(),
            matched: listed.iter().filter(|one| !one.is_dimmed && !one.row.is_ended).count(),
            left_behind: in_scope.iter().filter(|row| row.is_left_behind()).count(),
            listening: made.listeners.len(),
            exposed: made.listeners.iter().filter(|row| row.is_exposed()).count(),
            busiest: busiest(&in_scope),
            ..census.summary()
        };
        Self {
            rows: listed.into_iter().map(|listed| listed.row).collect(),
            items: list.items,
            left_behind: left.items,
            ports,
            port_folds,
            listeners: made.listeners,
            dropped: made.dropped,
            summary,
        }
    }
}

/// Each of `shown` as `next` has it, in its place still. One that is gone says
/// what it said last, one that came isn't there yet.
fn held<T: Clone, K: Eq + Hash>(shown: &[T], next: &[T], name: impl Fn(&T) -> K) -> Vec<T> {
    let next: HashMap<K, &T> = next.iter().map(|it| (name(it), it)).collect();
    shown.iter().map(|it| (*next.get(&name(it)).unwrap_or(&it)).clone()).collect()
}

impl Page {
    /// What `next` says in the order of this one, for as long as the
    /// person works the list. What is counted is `next`'s.
    #[must_use]
    pub fn held(&self, next: &Self) -> Self {
        Self {
            rows: held(&self.rows, &next.rows, |row| row.id()),
            items: held(&self.items, &next.items, Item::name),
            left_behind: held(&self.left_behind, &next.left_behind, Item::name),
            ports: held(&self.ports, &next.ports, |row| row.id.clone()),
            port_folds: next.port_folds.clone(),
            listeners: next.listeners.clone(),
            dropped: next.dropped,
            summary: next.summary.clone(),
        }
    }

    /// Where each item of a list is.
    pub fn places(items: &[Item]) -> HashMap<Name, usize> {
        items.iter().enumerate().map(|(at, item)| (item.name(), at)).collect()
    }
}

impl Census {
    /// Of the whole computer, whatever is shown of it.
    fn summary(&self) -> Summary {
        let own = || self.rows.iter().filter(|row| row.is_own);
        let is_ours = |row: &&Arc<Row>| row.tab.is_some() || row.is_left_behind();
        let stopped = self.rows.iter().filter(|row| row.process.is_stopped()).filter(is_ours);
        Summary {
            processes: self.rows.len(),
            own: own().count(),
            threads: own()
                .filter_map(|row| row.usage())
                .map(|usage| u64::from(usage.threads))
                .sum(),
            energy: own().filter_map(|row| row.rates()?.energy).reduce(|one, two| one + two),
            zombies: own().filter(|row| row.process.is_zombie()).count(),
            stopped: stopped.map(|row| row.id()).take(Summary::STOPPED).collect(),
            limit: self.snapshot.constants.processes,
            unread: self.snapshot.unread,
            untold: own().filter(|row| is_untold(&self.snapshot, row.id())).count(),
            has_rates: self.rows.iter().any(|row| row.rates().is_some()),
            ..Summary::default()
        }
    }
}

fn is_untold(snapshot: &Snapshot, id: Id) -> bool {
    snapshot.program(id).is_some_and(|program| {
        program.hides_origin && !program.signing.is_some_and(|signing| signing.system)
    })
}

fn busiest(rows: &[Arc<Row>]) -> Vec<Arc<Row>> {
    let mut rows: Vec<(f64, &Arc<Row>)> =
        rows.iter().filter_map(|row| Some(((row.cpu()? * 10.0).round(), row))).collect();
    rows.sort_by(|(one, _), (two, _)| two.total_cmp(one));
    rows.into_iter().take(Summary::BUSIEST).map(|(_, row)| row.clone()).collect()
}

/// What the filter asks for, and in a tree what that runs under.
fn listed(
    rows: &[Arc<Row>],
    filter: &Filter,
    now: Timestamp,
    view: &View,
    snapshot: &Snapshot,
) -> Vec<Listed> {
    let listed = |row: &Arc<Row>, is_dimmed| Listed { row: row.clone(), is_dimmed };
    if filter.is_empty() {
        return rows.iter().map(|row| listed(row, false)).collect();
    }
    let present: HashMap<Id, &Row> = rows.iter().map(|row| (row.id(), &**row)).collect();
    let matches: HashSet<Id> =
        rows.iter().filter(|row| filter.fits(row, now)).map(|row| row.id()).collect();
    let mut above = HashSet::new();
    if view.is_tree {
        for id in &matches {
            let row = present[id];
            for parent in snapshot.table.ancestors(*id).take(ABOVE) {
                match present.get(&parent.id) {
                    // Past one that is in already, so is all above it.
                    Some(parent)
                        if is_in_tree(parent, row, view.grouping) && above.insert(parent.id()) => {}
                    _ => break,
                }
            }
        }
    }
    rows.iter()
        .filter_map(|row| match (matches.contains(&row.id()), above.contains(&row.id())) {
            (true, _) => Some(listed(row, false)),
            (false, true) => Some(listed(row, true)),
            (false, false) => None,
        })
        .collect()
}

/// The listeners that are listed, and the folds with what they hide. A filter
/// goes through all of them.
fn folded(
    listeners: &[PortRow],
    view: &View,
    filter: &Filter,
) -> (Vec<PortRow>, Vec<(PortFold, usize, bool)>) {
    if !filter.is_empty() {
        let fits = listeners.iter().filter(|row| filter.fits_port(row));
        return (fits.cloned().collect(), Vec::new());
    }
    let mut counts = [(PortFold::Apps, 0), (PortFold::Others, 0)];
    let is_folded = |fold: PortFold| view.folds.get(&Fold::Ports(fold)).copied().unwrap_or(true);
    let mut shown = Vec::new();
    for row in listeners {
        let fold = row.fold();
        for (counted, number) in &mut counts {
            *number += usize::from(fold == Some(*counted));
        }
        if fold.is_none_or(|fold| !is_folded(fold)) {
            shown.push(row.clone());
        }
    }
    let folds = counts
        .into_iter()
        .filter(|(_, number)| *number > 0)
        .map(|(fold, number)| (fold, number, is_folded(fold)));
    (shown, folds.collect())
}

#[cfg(test)]
pub(crate) mod tests;
