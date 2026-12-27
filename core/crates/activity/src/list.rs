//! Processes as they are listed: in groups that keep their places whatever
//! the load is, and in each as a tree.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::{Deserialize, Serialize};

use crate::agent::Agent;
use crate::context::{Context, Forward, TabId};
use crate::left_behind::Sign;
use crate::owner::{Owner, Place};
use crate::ports::{Container, PortFold};
use crate::process::{Id, Os};
use crate::role::Role;
use crate::row::Row;
use crate::snapshot::Snapshot;
use crate::text::{count, folder_name, is_inside};

/// How much of the computer is shown.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Scope {
    Tab(TabId),
    /// The tabs of one checkout.
    Checkout(String),
    /// Every tab, and Overterm itself.
    AllTabs,
    #[default]
    Computer,
}

impl Scope {
    /// One step out, from a tab in `checkout`.
    pub fn wider(&self, checkout: Option<&str>) -> Option<Self> {
        match (self, checkout) {
            (Self::Tab(_), Some(checkout)) => Some(Self::Checkout(checkout.to_owned())),
            (Self::Tab(_), None) | (Self::Checkout(_), _) => Some(Self::AllTabs),
            (Self::AllTabs, _) => Some(Self::Computer),
            (Self::Computer, _) => None,
        }
    }

    pub fn narrower(&self, checkout: Option<&str>, tab: Option<TabId>) -> Option<Self> {
        match (self, checkout) {
            (Self::Computer, _) => Some(Self::AllTabs),
            (Self::AllTabs, Some(checkout)) => Some(Self::Checkout(checkout.to_owned())),
            (Self::AllTabs, None) | (Self::Checkout(_), _) => tab.map(Self::Tab),
            (Self::Tab(_), _) => None,
        }
    }

    pub fn has(&self, row: &Row, context: &Context) -> bool {
        if *self == Self::Computer {
            return true;
        }
        let Some(owner) = &row.owner else { return false };
        let checkout = |tab: Option<TabId>| context.tab(tab?)?.checkout.as_deref();
        if owner.place == Place::LeftBehind {
            return match self {
                Self::Computer | Self::AllTabs => true,
                Self::Checkout(path) => {
                    let sign = owner.left_behind.as_ref().and_then(|sign| sign.checkout());
                    sign == Some(path) || checkout(owner.tab) == Some(path)
                }
                Self::Tab(tab) => owner.tab == Some(*tab),
            };
        }
        // A forward that Overterm started is its tab's.
        let is_its = |forward: &&Forward| forward.pid == Some(row.id().pid);
        let forward = || context.forwards.iter().find(is_its).and_then(|forward| forward.tab);
        let tab = row.shown_tab().or_else(forward);
        match self {
            Self::Computer => true,
            Self::AllTabs => {
                tab.is_some() || matches!(owner.place, Place::Overterm | Place::AnotherOverterm)
            }
            Self::Checkout(path) => checkout(tab) == Some(path),
            Self::Tab(id) => tab == Some(*id),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Grouping {
    /// Checkouts, their tabs, and what is in none.
    #[default]
    Checkout,
    Tab,
    Agent,
    /// Apps with their helpers, the rest by program.
    App,
    User,
    None,
}

impl Grouping {
    pub const ALL: [Self; 6] =
        [Self::Checkout, Self::Tab, Self::Agent, Self::App, Self::User, Self::None];

    pub fn title(self) -> &'static str {
        match self {
            Self::Checkout => "Checkout",
            Self::Tab => "Tab",
            Self::Agent => "Agent",
            Self::App => "App",
            Self::User => "User",
            Self::None => "None",
        }
    }
}

/// The groups after the tabs, in their order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Outside {
    Overterm,
    AnotherOverterm,
    LeftBehind,
    Apps,
    Elsewhere,
    System,
    OtherUsers,
}

impl Outside {
    const ALL: [Self; 7] = [
        Self::Overterm,
        Self::AnotherOverterm,
        Self::LeftBehind,
        Self::Apps,
        Self::Elsewhere,
        Self::System,
        Self::OtherUsers,
    ];

    pub fn title(self, os: Os) -> &'static str {
        match (self, os) {
            (Self::Overterm, _) => "Overterm (the app and its helpers)",
            (Self::AnotherOverterm, _) => "Another Overterm",
            (Self::LeftBehind, _) => "Left Behind",
            (Self::Apps, _) => "Your apps",
            (Self::Elsewhere, _) => "Yours elsewhere",
            (Self::System, Os::Mac) => "macOS",
            (Self::System, Os::Linux) => "The kernel",
            (Self::System, Os::Windows) => "Windows",
            // One that this user started as an administrator is as closed.
            (Self::OtherUsers, Os::Windows) => "Other users and administrators — names only",
            (Self::OtherUsers, _) => "Other users — names only",
        }
    }

    fn of(owner: Option<&Owner>) -> Self {
        match owner.map(|owner| &owner.place) {
            Some(Place::Overterm) => Self::Overterm,
            Some(Place::AnotherOverterm) => Self::AnotherOverterm,
            Some(Place::LeftBehind) => Self::LeftBehind,
            Some(Place::App(_) | Place::Engine(_)) => Self::Apps,
            Some(Place::System) => Self::System,
            Some(Place::OtherUser) => Self::OtherUsers,
            Some(Place::Pane(_) | Place::Elsewhere) | None => Self::Elsewhere,
        }
    }
}

/// Where something that was left behind is listed.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum LeftIn {
    Checkout(Arc<str>),
    TestRun,
    EarlierRun,
    /// Nobody could tell its tab's checkout, so it isn't said to be in none.
    Unknown,
    Nowhere,
}

impl LeftIn {
    pub(crate) fn of(row: &Row, context: &Context) -> Self {
        let owner = row.owner.as_ref();
        let sign = owner.and_then(|owner| owner.left_behind.as_deref());
        let tab = || context.tab(owner?.tab?)?.checkout.as_deref();
        let is_unknown = |sign: &Sign| {
            let tab = owner.and_then(|owner| context.tab(owner.tab?));
            tab.map_or_else(|| sign.is_unplaced(), |tab| tab.unknown.checkout)
        };
        match (sign, sign.and_then(Sign::checkout).or_else(tab)) {
            (None, _) => Self::Nowhere,
            (_, Some(checkout)) => Self::Checkout(checkout.into()),
            (Some(Sign::TestRun), None) => Self::TestRun,
            (Some(sign), None) if sign.is_earlier_run() => Self::EarlierRun,
            (Some(sign), None) if is_unknown(sign) => Self::Unknown,
            (Some(_), None) => Self::Nowhere,
        }
    }

    pub fn title(&self) -> &str {
        match self {
            Self::Checkout(path) => folder_name(path),
            Self::TestRun => "Left by a test run",
            Self::EarlierRun => "Left by an earlier Overterm",
            Self::Unknown => "Checkout not known",
            Self::Nowhere => "Outside a checkout",
        }
    }
}

/// What can be folded. The person's folds are kept by it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Fold {
    /// `None`: the tabs in no checkout.
    Checkout(Option<Arc<str>>),
    /// The tabs of which nobody can tell whether they are in one.
    UnknownCheckout,
    Tab(TabId),
    /// By its tag. Only a tab with several has them.
    Pane(Arc<str>),
    /// What runs under an agent; `None`: under none.
    Agent(Option<Id>),
    Outside(Outside),
    App(Arc<str>),
    User(Arc<str>),
    /// What left its terminal, of a checkout or a tab.
    LeftTerminal(Box<Self>),
    /// A checkout's containers.
    Containers(Arc<str>),
    LeftIn(LeftIn),
    Everything,
    /// The rest of a long group.
    More(Box<Self>),
    /// A process, with what runs under it.
    Process(Id),
    Ports(PortFold),
}

/// What the person folded and unfolded. The rest is as it comes.
pub type Folds = HashMap<Fold, bool>;

/// A heading, with what is under it added up. What has ended is listed, and
/// never counted.
#[derive(Debug, Clone, PartialEq)]
pub struct Group {
    pub key: Fold,
    pub depth: usize,
    pub title: String,
    /// Beside the title: the agents, how many tabs, whose engine.
    pub detail: String,
    pub count: usize,
    pub cpu: Option<f64>,
    pub memory: Option<u64>,
    pub ports: Vec<u16>,
    pub is_folded: bool,
    pub agent: Option<Agent>,
}

impl Group {
    fn new(key: Fold, title: impl Into<String>) -> Self {
        Self {
            key,
            depth: 0,
            title: title.into(),
            detail: String::new(),
            count: 0,
            cpu: None,
            memory: None,
            ports: Vec::new(),
            is_folded: false,
            agent: None,
        }
    }

    fn add_up(&mut self, rows: &[Listed], containers: &[&Container]) {
        let rows = || rows.iter().filter(|row| !row.row.is_ended).map(|listed| &listed.row);
        let containers = containers.iter();
        self.count = rows().count();
        self.cpu = rows()
            .filter_map(|row| row.cpu())
            .chain(containers.clone().filter_map(|one| one.cpu))
            .reduce(|one, two| one + two);
        self.memory = rows()
            .filter_map(|row| row.memory())
            .chain(containers.filter_map(|one| one.memory))
            .reduce(u64::saturating_add);
        self.ports = rows().flat_map(|row| row.ports.iter().copied()).collect();
        self.ports.sort_unstable();
        self.ports.dedup();
    }

    pub fn spoken(&self) -> String {
        let mut words = vec![self.title.clone()];
        words.extend(Some(&self.detail).filter(|detail| !detail.is_empty()).cloned());
        words.push(count(self.count, "process", "processes"));
        words.extend(self.cpu.map(|cpu| format!("{cpu:.1} percent CPU")));
        words.extend(self.is_folded.then(|| "folded".to_owned()));
        words.join(", ")
    }
}

/// A process at its place in the tree.
#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub row: Arc<Row>,
    pub depth: usize,
    pub has_children: bool,
    pub is_folded: bool,
    /// The filter doesn't ask for it, but for something under it.
    pub is_dimmed: bool,
    /// What an agent has under it: `2 MCP · 1 shell`.
    pub under: String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Item {
    Group(Group),
    Process(Line),
    /// Its processes run in the engine's own computer, and aren't listed.
    Container(Container),
    /// What a long group doesn't show until it is unfolded.
    More {
        key: Fold,
        depth: usize,
        count: usize,
    },
}

/// What an item is, whatever it says by now.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Name {
    Fold(Fold),
    /// By its id.
    Container(String),
}

impl Name {
    pub fn process(&self) -> Option<Id> {
        match self {
            Self::Fold(Fold::Process(id)) => Some(*id),
            _ => None,
        }
    }
}

impl Item {
    pub fn name(&self) -> Name {
        match self {
            Self::Group(group) => Name::Fold(group.key.clone()),
            Self::Process(line) => Name::Fold(Fold::Process(line.row.id())),
            Self::More { key, .. } => Name::Fold(key.clone()),
            Self::Container(container) => Name::Container(container.id.clone()),
        }
    }

    pub fn depth(&self) -> usize {
        match self {
            Self::Group(group) => group.depth,
            Self::Process(line) => line.depth,
            Self::More { depth, .. } => *depth,
            Self::Container(_) => 1,
        }
    }

    /// Whether what is under it is hidden; `None` where there is nothing.
    pub fn is_folded(&self) -> Option<bool> {
        match self {
            Self::Group(group) => Some(group.is_folded),
            Self::Process(line) => line.has_children.then_some(line.is_folded),
            Self::More { .. } => Some(true),
            Self::Container(_) => None,
        }
    }

    pub fn key(&self) -> Option<Fold> {
        match self {
            Self::Group(group) => Some(group.key.clone()),
            Self::Process(line) => Some(Fold::Process(line.row.id())),
            Self::More { key, .. } => Some(key.clone()),
            Self::Container(_) => None,
        }
    }

    pub fn row(&self) -> Option<&Arc<Row>> {
        match self {
            Self::Process(line) => Some(&line.row),
            _ => None,
        }
    }
}

/// A row that is to be listed.
#[derive(Debug, Clone)]
pub(crate) struct Listed {
    pub row: Arc<Row>,
    pub is_dimmed: bool,
}

impl AsRef<Row> for Listed {
    fn as_ref(&self) -> &Row {
        &self.row
    }
}

/// `above` is in the tree that `row` is listed in: a match shows what it runs
/// under up to its pane, and never pulls launchd or Overterm into its group.
pub(crate) fn is_in_tree(above: &Row, row: &Row, grouping: Grouping) -> bool {
    let place = |row: &Row| row.owner.as_ref().map(|owner| owner.place.clone());
    if place(above) != place(row) {
        return false;
    }
    match grouping {
        Grouping::Agent => {
            let agent = |row: &Row| row.owner.as_ref().and_then(|owner| owner.agent);
            agent(above) == agent(row)
        }
        Grouping::User => above.user == row.user,
        Grouping::App => app_of(row).is_some() || above.name() == row.name(),
        Grouping::Checkout | Grouping::Tab | Grouping::None => true,
    }
}

fn app_of(row: &Row) -> Option<Arc<str>> {
    match &row.owner.as_ref()?.place {
        Place::App(name) => Some(name.clone()),
        Place::Engine(name) => Some((*name).into()),
        Place::Overterm => Some("Overterm".into()),
        Place::AnotherOverterm => Some("Another Overterm".into()),
        _ => None,
    }
}

fn has_left(row: &Row) -> bool {
    row.owner.as_ref().is_some_and(|owner| owner.marks.left_terminal)
}

/// Groups in the order that each came first.
fn grouped<K: PartialEq + Clone + Eq + std::hash::Hash>(
    rows: &[Listed],
    key: impl Fn(&Row) -> K,
) -> Vec<(K, Vec<Listed>)> {
    let mut places: HashMap<K, usize> = HashMap::new();
    let mut groups: Vec<(K, Vec<Listed>)> = Vec::new();
    for row in rows {
        let key = key(&row.row);
        let at = *places.entry(key.clone()).or_insert_with(|| {
            groups.push((key, Vec::new()));
            groups.len() - 1
        });
        groups[at].1.push(row.clone());
    }
    groups
}

/// Lays the rows out. They come in the order of the sort, which each group
/// and each parent's children keep.
pub(crate) struct Builder<'a> {
    pub snapshot: &'a Snapshot,
    pub context: &'a Context,
    pub folds: &'a Folds,
    pub containers: Vec<&'a Container>,
    pub is_tree: bool,
    /// A group that is folded as it comes opens on what the filter finds.
    pub is_filtered: bool,
    /// A link leads to it: the groups around it open.
    pub reveal: Option<Id>,
    /// How many processes a group shows.
    pub most: usize,
    pub items: Vec<Item>,
}

impl Builder<'_> {
    pub fn list(&mut self, rows: &[Listed], grouping: Grouping) {
        match grouping {
            Grouping::Checkout => self.by_checkout(rows),
            Grouping::Tab => {
                let (tabs, rest) = self.by_tab(rows);
                for (tab, rows) in tabs {
                    self.tab(tab, &rows, 0, true);
                }
                self.outside(&rest);
            }
            Grouping::Agent => self.by_agent(rows),
            Grouping::App => self.by_app(rows),
            Grouping::User => self.by_user(rows),
            Grouping::None => self.tree(rows, 0, Fold::Everything),
        }
    }

    /// The heading, and unless it is folded what `body` lists.
    fn group(
        &mut self,
        mut group: Group,
        rows: &[Listed],
        containers: &[&Container],
        is_folded: bool,
        body: impl FnOnce(&mut Self),
    ) {
        group.add_up(rows, containers);
        let asked = self.folds.get(&group.key).copied();
        let is_asked_for = self.reveal.is_some_and(|id| rows.iter().any(|row| row.row.id() == id));
        let has_match = || self.is_filtered && rows.iter().any(|row| !row.is_dimmed);
        group.is_folded = !is_asked_for && asked.unwrap_or_else(|| is_folded && !has_match());
        let is_folded = group.is_folded;
        self.items.push(Item::Group(group));
        if !is_folded {
            body(self);
        }
    }

    /// The tabs' rows in the order of their strips, and those of no tab.
    fn by_tab(&self, rows: &[Listed]) -> (Vec<(TabId, Vec<Listed>)>, Vec<Listed>) {
        let mut tabs = Vec::new();
        let mut rest = Vec::new();
        for (tab, rows) in grouped(rows, Row::shown_tab) {
            match tab {
                Some(tab) => tabs.push((tab, rows)),
                None => rest = rows,
            }
        }
        let order: HashMap<TabId, usize> =
            self.context.tabs.iter().enumerate().map(|(at, tab)| (tab.id, at)).collect();
        tabs.sort_by_key(|(tab, _)| (order.get(tab).copied().unwrap_or(usize::MAX), *tab));
        (tabs, rest)
    }

    fn by_checkout(&mut self, rows: &[Listed]) {
        let (tabs, rest) = self.by_tab(rows);
        // None: in none. The second: that isn't known.
        let checkout = |tab: TabId| {
            let tab = self.context.tab(tab);
            let checkout = tab.and_then(|tab| tab.checkout.as_deref());
            (checkout, checkout.is_none() && tab.is_some_and(|tab| tab.unknown.checkout))
        };
        let mut checkouts: Vec<(Option<&str>, bool)> = Vec::new();
        for (tab, _) in &tabs {
            if !checkouts.contains(&checkout(*tab)) {
                checkouts.push(checkout(*tab));
            }
        }
        // The tabs in no checkout come after all that are in one.
        checkouts.sort_by_key(|(checkout, is_unknown)| (checkout.is_none(), *is_unknown));
        for (path, is_unknown) in checkouts {
            let is_its = |tab: TabId| checkout(tab) == (path, is_unknown);
            let tabs: Vec<_> = tabs.iter().filter(|(tab, _)| is_its(*tab)).collect();
            let rows: Vec<Listed> = tabs.iter().flat_map(|(_, rows)| rows).cloned().collect();
            let is_here = |one: &&&Container| {
                let folder = one.folder.as_deref();
                path.is_some() && folder.and_then(|folder| self.context.checkout_of(folder)) == path
            };
            let containers: Vec<&Container> =
                self.containers.iter().filter(is_here).copied().collect();
            let (key, title) = if is_unknown {
                (Fold::UnknownCheckout, "Tabs whose checkout isn’t known".to_owned())
            } else {
                (Fold::Checkout(path.map(Into::into)), self.checkout_title(path, tabs[0].0))
            };
            let detail = self.checkout_detail(&rows, tabs.len());
            let group = Group { detail, ..Group::new(key.clone(), title) };
            self.group(group, &rows, &containers, false, |list| {
                for (tab, rows) in tabs {
                    list.tab(*tab, rows, 1, false);
                }
                list.left_terminal(&rows, 1, &key);
                list.stack(&containers, path);
            });
        }
        self.outside(&rest);
    }

    fn checkout_title(&self, checkout: Option<&str>, tab: TabId) -> String {
        let Some(checkout) = checkout else { return "Tabs outside a checkout".to_owned() };
        let tab = self.context.tab(tab);
        let repository = tab.and_then(|tab| tab.repository.as_deref());
        let name = repository.unwrap_or_else(|| folder_name(checkout));
        match tab.and_then(|tab| tab.branch.as_deref()) {
            Some(branch) if branch != name => format!("{name} · {branch}"),
            _ => name.to_owned(),
        }
    }

    fn checkout_detail(&self, rows: &[Listed], tabs: usize) -> String {
        let running: HashSet<Agent> = rows
            .iter()
            .filter(|row| row.row.is_agent() && !row.row.is_ended)
            .filter_map(|row| row.row.agent())
            .collect();
        let agents = Agent::ALL.into_iter().filter(|agent| running.contains(agent));
        let mut words: Vec<String> = agents.map(|agent| format!("✳ {}", agent.name())).collect();
        words.push(count(tabs, "tab", "tabs"));
        words.join("  ")
    }

    /// A tab, with its panes where it has several. What left its terminal is
    /// listed here or under its checkout.
    fn tab(&mut self, tab: TabId, rows: &[Listed], depth: usize, with_left: bool) {
        let shown: Vec<Listed> = rows.iter().filter(|row| !has_left(&row.row)).cloned().collect();
        let title = self.context.tab(tab).map(|tab| tab.title.clone()).unwrap_or_default();
        let key = Fold::Tab(tab);
        let mut group = Group { depth, ..Group::new(key.clone(), title.quoted()) };
        let agent = shown.iter().find(|row| row.row.is_agent() && !row.row.is_ended);
        if let Some((row, agent)) = agent.and_then(|row| Some((row, row.row.agent()?))) {
            group.agent = Some(agent);
            let words = [agent.product().to_owned(), roles_under(&row.row, rows)];
            group.detail =
                words.into_iter().filter(|word| !word.is_empty()).collect::<Vec<_>>().join("  ");
        }
        self.group(group, rows, &[], false, |list| {
            let panes: Vec<Arc<str>> =
                list.snapshot.panes_of(tab).map(|pane| pane.tag.clone()).collect();
            if panes.len() > 1 {
                for (at, tag) in panes.into_iter().enumerate() {
                    let is_in = |row: &&Listed| {
                        let owner = row.row.owner.as_ref();
                        owner.is_some_and(|owner| owner.place == Place::Pane(tag.clone()))
                    };
                    let rows: Vec<Listed> = shown.iter().filter(is_in).cloned().collect();
                    if rows.is_empty() {
                        continue;
                    }
                    let key = Fold::Pane(tag);
                    let title = format!("Pane {}", at + 1);
                    let group = Group { depth: depth + 1, ..Group::new(key.clone(), title) };
                    list.group(group, &rows, &[], false, |list| list.tree(&rows, depth + 2, key));
                }
            } else {
                list.tree(&shown, depth + 1, key.clone());
            }
            if with_left {
                list.left_terminal(rows, depth + 1, &key);
            }
        });
    }

    fn left_terminal(&mut self, rows: &[Listed], depth: usize, of: &Fold) {
        let left: Vec<Listed> = rows.iter().filter(|row| has_left(&row.row)).cloned().collect();
        if left.is_empty() {
            return;
        }
        let key = Fold::LeftTerminal(Box::new(of.clone()));
        let title = format!("Left its terminal ({})", live(&left));
        let group = Group { depth, ..Group::new(key.clone(), title) };
        self.group(group, &left, &[], false, |list| list.tree(&left, depth + 1, key));
    }

    /// A checkout's containers: their processes run in the engine's own
    /// computer, or as the engine's.
    fn stack(&mut self, containers: &[&Container], checkout: Option<&str>) {
        let Some(checkout) = checkout.filter(|_| !containers.is_empty()) else { return };
        let mut containers = containers.to_vec();
        containers.sort_by(|one, two| one.name.cmp(&two.name));
        let names: Vec<&str> = containers.iter().map(|one| one.name.as_str()).collect();
        let mut projects: Vec<&str> =
            containers.iter().filter_map(|one| one.project.as_deref()).collect();
        projects.sort_unstable();
        projects.dedup();
        let title = format!("In containers: {}", names.join(", "));
        let mut group = Group { depth: 1, ..Group::new(Fold::Containers(checkout.into()), title) };
        if !projects.is_empty() {
            group.detail = format!("compose project {}", projects.join(", "));
        }
        self.group(group, &[], &containers, false, |list| {
            list.items.extend(containers.iter().map(|one| Item::Container((*one).clone())));
        });
    }

    fn outside(&mut self, rows: &[Listed]) {
        let mut groups: HashMap<Outside, Vec<Listed>> =
            grouped(rows, |row| Outside::of(row.owner.as_ref())).into_iter().collect();
        for outside in Outside::ALL {
            let Some(rows) = groups.remove(&outside) else { continue };
            let title = format!("{} ({})", outside.title(self.snapshot.os), live(&rows));
            let key = Fold::Outside(outside);
            let is_folded = matches!(
                outside,
                Outside::Apps | Outside::Elsewhere | Outside::System | Outside::OtherUsers
            );
            self.group(Group::new(key.clone(), title), &rows, &[], is_folded, |list| {
                if outside == Outside::Apps {
                    list.apps(&rows);
                } else {
                    list.tree(&rows, 1, key);
                }
            });
        }
    }

    fn apps(&mut self, rows: &[Listed]) {
        let name = |row: &Row| app_of(row).unwrap_or_else(|| row.name().into());
        for (name, rows) in by_name(grouped(rows, name)) {
            let owners = || rows.iter().filter_map(|row| row.row.owner.as_ref());
            let engine = owners().find(|owner| matches!(owner.place, Place::Engine(_)));
            // What was opened from a pane itself, and not what runs under it.
            let opened = || owners().find(|owner| owner.marks.from_pane && owner.reason.is_some());
            let reason = engine.or_else(opened).and_then(|owner| owner.reason.as_deref());
            let key = Fold::App(name.clone());
            let group = Group {
                depth: 1,
                detail: reason.unwrap_or_default().to_owned(),
                ..Group::new(key.clone(), &*name)
            };
            self.group(group, &rows, &[], false, |list| list.tree(&rows, 2, key));
        }
    }

    fn by_agent(&mut self, rows: &[Listed]) {
        let order = |tab: Option<TabId>| {
            let at = |tab| self.context.tabs.iter().position(|other| other.id == tab);
            tab.and_then(at).unwrap_or(usize::MAX)
        };
        let mut agents: Vec<&Arc<Row>> = rows
            .iter()
            .map(|listed| &listed.row)
            .filter(|row| row.is_agent() && !row.is_ended)
            .collect();
        agents.sort_by_key(|row| (order(row.shown_tab()), row.id()));
        let agent_of =
            |row: &Row| row.owner.as_ref().and_then(|owner| owner.agent).map(|(id, _)| id);
        let mut claimed = HashSet::new();
        for agent in agents {
            let is_its = |row: &&Listed| agent_of(&row.row) == Some(agent.id());
            let members: Vec<Listed> = rows.iter().filter(is_its).cloned().collect();
            claimed.insert(agent.id());
            let words = [
                Some(agent.agent().map_or(agent.name(), |agent| agent.name()).to_owned()),
                agent.title.as_ref().map(|title| title.quoted()),
                agent.checkout.as_deref().map(str::to_owned),
            ];
            let title: Vec<String> = words.into_iter().flatten().collect();
            let key = Fold::Agent(Some(agent.id()));
            let group = Group {
                agent: agent.agent(),
                detail: roles_under(agent, rows),
                ..Group::new(key.clone(), title.join(" · "))
            };
            self.group(group, &members, &[], false, |list| list.tree(&members, 1, key));
        }
        let is_claimed = |row: &Listed| agent_of(&row.row).is_some_and(|id| claimed.contains(&id));
        let rest: Vec<Listed> = rows.iter().filter(|row| !is_claimed(row)).cloned().collect();
        if !rest.is_empty() {
            let key = Fold::Agent(None);
            self.group(Group::new(key.clone(), "No agent"), &rest, &[], false, |list| {
                list.tree(&rest, 1, key);
            });
        }
    }

    fn by_app(&mut self, rows: &[Listed]) {
        let name = |row: &Row| app_of(row).unwrap_or_else(|| row.name().into());
        for (name, rows) in by_name(grouped(rows, name)) {
            let is_app = rows.iter().any(|row| app_of(&row.row).is_some());
            let title = match live(&rows) {
                number if number > 1 && !is_app => format!("{name} ×{number}"),
                _ => name.to_string(),
            };
            let key = Fold::App(name);
            self.group(Group::new(key.clone(), title), &rows, &[], false, |list| {
                list.tree(&rows, 1, key);
            });
        }
    }

    fn by_user(&mut self, rows: &[Listed]) {
        let mine = rows.iter().find(|row| row.row.is_own).map(|row| row.row.user.clone());
        let order = |user: &Arc<str>| match &**user {
            _ if Some(user) == mine.as_ref() => 0,
            "root" | "SYSTEM" => 1,
            _ => 2,
        };
        let mut users = grouped(rows, |row| row.user.clone());
        users.sort_by(|(one, _), (two, _)| (order(one), one).cmp(&(order(two), two)));
        for (user, rows) in users {
            let is_mine = Some(&user) == mine.as_ref();
            let title = if is_mine { format!("Yours ({user})") } else { user.to_string() };
            let key = Fold::User(user);
            self.group(Group::new(key.clone(), title), &rows, &[], !is_mine, |list| {
                list.tree(&rows, 1, key);
            });
        }
    }

    /// What was left behind, by checkout.
    pub fn left_behind(&mut self, rows: &[Listed]) {
        let left: Vec<Listed> =
            rows.iter().filter(|row| row.row.is_left_behind()).cloned().collect();
        let mut groups = grouped(&left, |row| LeftIn::of(row, self.context));
        let order = |one: &LeftIn| match one {
            LeftIn::Checkout(_) => (0, one.title().to_lowercase()),
            LeftIn::EarlierRun => (1, String::new()),
            LeftIn::TestRun => (2, String::new()),
            LeftIn::Unknown => (3, String::new()),
            LeftIn::Nowhere => (4, String::new()),
        };
        groups.sort_by_key(|(one, _)| order(one));
        for (place, rows) in groups {
            let certain = rows.iter().filter(|row| row.row.is_certain && !row.row.is_ended).count();
            let mut group = Group::new(Fold::LeftIn(place.clone()), place.title());
            group.detail = match live(&rows) {
                all if all == certain => "all certain".to_owned(),
                _ => format!("{certain} certain"),
            };
            self.group(group, &rows, &[], false, |list| {
                list.items.extend(rows.iter().map(|listed| Item::Process(line(listed, 1))));
            });
        }
    }

    /// The rows under their parents, as far as those are among them.
    fn tree(&mut self, rows: &[Listed], depth: usize, group: Fold) {
        let more = Fold::More(Box::new(group));
        let is_cut = self.folds.get(&more).copied().unwrap_or(true);
        let most = if is_cut { self.most.max(1) } else { usize::MAX };
        let mut children: HashMap<Id, Vec<&Listed>> = HashMap::new();
        let mut roots: Vec<&Listed> = Vec::new();
        if self.is_tree {
            let present: HashSet<Id> = rows.iter().map(|row| row.row.id()).collect();
            for row in rows {
                match self.snapshot.table.parent(row.row.id()) {
                    Some(parent) if present.contains(&parent.id) => {
                        children.entry(parent.id).or_default().push(row);
                    }
                    _ => roots.push(row),
                }
            }
        } else {
            roots.extend(rows);
        }
        let mut waiting: Vec<(&Listed, usize)> =
            roots.into_iter().rev().map(|row| (row, depth)).collect();
        let (mut shown, mut folded) = (0, 0);
        while let Some((listed, depth)) = waiting.pop() {
            if shown == most {
                let count = rows.len().saturating_sub(shown + folded);
                self.items.push(Item::More { key: more, depth: depth.min(1), count });
                return;
            }
            shown += 1;
            let id = listed.row.id();
            let below = children.remove(&id).unwrap_or_default();
            let is_folded =
                !below.is_empty() && self.folds.get(&Fold::Process(id)).copied().unwrap_or(false);
            self.items.push(Item::Process(Line {
                has_children: !below.is_empty(),
                is_folded,
                under: if listed.row.is_agent() {
                    roles_under(&listed.row, rows)
                } else {
                    String::new()
                },
                ..line(listed, depth)
            }));
            if is_folded {
                // What a fold hides isn't more of the group.
                let mut under = below;
                while let Some(next) = under.pop() {
                    folded += 1;
                    under.extend(children.remove(&next.row.id()).unwrap_or_default());
                }
            } else {
                waiting.extend(below.into_iter().rev().map(|row| (row, depth + 1)));
            }
        }
    }
}

fn line(listed: &Listed, depth: usize) -> Line {
    Line {
        row: listed.row.clone(),
        depth,
        has_children: false,
        is_folded: false,
        is_dimmed: listed.is_dimmed,
        under: String::new(),
    }
}

fn live(rows: &[Listed]) -> usize {
    rows.iter().filter(|row| !row.row.is_ended).count()
}

fn by_name(mut groups: Vec<(Arc<str>, Vec<Listed>)>) -> Vec<(Arc<str>, Vec<Listed>)> {
    groups.sort_by_cached_key(|(name, _)| (name.to_lowercase(), name.clone()));
    groups
}

/// What runs under an agent, by role: `2 MCP · 1 shell`.
fn roles_under(agent: &Row, rows: &[Listed]) -> String {
    let id = agent.id();
    let is_under = |row: &&Row| {
        let of = row.owner.as_ref().and_then(|owner| owner.agent);
        of.is_some_and(|(agent, _)| agent == id) && row.id() != id && !row.is_ended
    };
    let mut counts = [(Role::Mcp, 0), (Role::Shell, 0), (Role::Server, 0)];
    for row in rows.iter().map(AsRef::as_ref).filter(is_under) {
        let role = row.owner.as_ref().map(|owner| owner.role);
        for (counted, number) in &mut counts {
            *number += usize::from(role == Some(*counted));
        }
    }
    let counts = counts.into_iter().filter(|(_, number)| *number > 0);
    counts.map(|(role, number)| role.counted(number)).collect::<Vec<_>>().join(" · ")
}

/// Folders as the checkouts write them: Compose notes the path that it was
/// run from, which may lead to the same folder through a link. `real` asks
/// the disk, and only where the spelling differs.
pub fn respell(containers: &mut [Container], checkouts: &[String], real: impl Fn(&str) -> String) {
    let mut known: HashMap<String, String> = HashMap::new();
    for container in containers {
        let Some(folder) = &mut container.folder else { continue };
        if checkouts.iter().any(|checkout| is_inside(folder, checkout)) || checkouts.is_empty() {
            continue;
        }
        let spelled = known.entry(folder.clone()).or_insert_with(|| {
            let at = real(folder);
            let same = checkouts.iter().find(|checkout| real(checkout) == at);
            same.cloned().unwrap_or_else(|| folder.clone())
        });
        folder.clone_from(spelled);
    }
}
