//! A plan as a list: what can't be undone first, then what grows, then what only gets another
//! address; the same change to many instances as one row. Filtered by words and by kinds of
//! change, and in groups.
//!
//! A row names its changes by their places in the plan, and says its words when it is asked:
//! a plan may have twenty thousand resources, of which forty are on the screen.

use std::collections::{BTreeMap, BTreeSet};

use crate::address;
use crate::cause::{AtLine, Chains};
use crate::plan::{Action, ActionInvocation, Import, Plan, ResourceChange, folded_by};
use crate::said::{SHORT, cut, escaped};
use crate::value::Path;

/// In the order of the list.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Section {
    /// Changed outside of Terraform.
    Drift,
    /// Replaced, destroyed, forgotten, or nobody knows.
    Risky,
    /// Actions that are run beside the changes.
    Actions,
    /// Created and updated.
    Changes,
    /// At another address, and else as they are.
    Moved,
    Imported,
    /// Data sources that are read while it is applied, all in one row.
    Reads,
}

/// It is good for the plan that it was made of, and for no other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub section: Section,
    /// In [`Plan::drift`], in [`Plan::actions`], or for every other section in
    /// [`Plan::changes`]. Never empty.
    of: Vec<usize>,
}

/// By which a row is found again after another filter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(Section, usize);

impl Row {
    pub fn id(&self) -> Id {
        Id(self.section, self.of[0])
    }

    /// How many resources it stands for.
    pub fn count(&self) -> usize {
        self.of.len()
    }

    /// Its changes; none for an action.
    pub fn changes<'p>(&'p self, plan: &'p Plan) -> impl Iterator<Item = &'p ResourceChange> {
        let all: &[ResourceChange] = match self.section {
            Section::Drift => &plan.drift,
            Section::Actions => &[],
            _ => &plan.changes,
        };
        self.of.iter().filter_map(|at| all.get(*at))
    }

    pub fn action<'p>(&self, plan: &'p Plan) -> Option<&'p ActionInvocation> {
        plan.actions.get(self.of[0]).filter(|_| self.section == Section::Actions)
    }

    /// Where its first change is among the plan's, for [`Chains::get`]. `None` for drift and
    /// for actions.
    pub fn change(&self) -> Option<usize> {
        (!matches!(self.section, Section::Drift | Section::Actions)).then(|| self.of[0])
    }

    /// `±`, `-`, `⊘`, `+`, `~`, `→`, `⇣`, `⚠`, `⚡`, `≡`.
    pub fn sign(&self, plan: &Plan) -> char {
        match self.section {
            Section::Drift => '⚠',
            Section::Actions => '⚡',
            Section::Moved => '→',
            Section::Imported => '⇣',
            Section::Reads => '≡',
            Section::Risky | Section::Changes => {
                self.changes(plan).next().map_or(' ', |change| change.action.sign())
            }
        }
    }

    pub fn address(&self, plan: &Plan) -> String {
        if self.section == Section::Reads && self.count() > 1 {
            return format!("{} data sources", self.count());
        }
        let action = self.action(plan).map(|action| &action.address);
        let address = action.or_else(|| self.changes(plan).next().map(|change| &change.address));
        address.map(|address| escaped(address).into_owned()).unwrap_or_default()
    }

    /// What becomes of it: `replace (delete, then create) · can't change in place`.
    pub fn what(&self, plan: &Plan) -> String {
        if let Some(action) = self.action(plan) {
            let trigger = action.trigger.as_ref().map(|it| format!(" · {}", escaped(it)));
            return format!("invoke {}{}", escaped(&action.kind), trigger.unwrap_or_default());
        }
        let Some(first) = self.changes(plan).next() else { return String::new() };
        match self.section {
            Section::Drift => drift(first),
            Section::Risky => risk(first),
            Section::Changes => {
                let mut said = first.action.word().to_owned();
                if first.action == Action::Update {
                    said.push_str(&paths(first));
                }
                if self.count() > 1 {
                    said.push_str(&format!("   ({} resources, same change)", self.count()));
                }
                let moved = first.is_move().then(|| moved(first));
                for more in moved.into_iter().chain(first.import.as_ref().map(imported)) {
                    said.push_str(&format!(" · {more}"));
                }
                said
            }
            Section::Moved => moved(first),
            Section::Imported => first.import.as_ref().map(imported).unwrap_or_default(),
            Section::Reads => "read during apply".to_owned(),
            Section::Actions => String::new(),
        }
    }
}

fn moved(change: &ResourceChange) -> String {
    format!("moved from {}", escaped(change.previous_address.as_deref().unwrap_or("?")))
}

fn imported(import: &Import) -> String {
    match import {
        Import::Id(id) => format!("import ← {}", cut(&escaped(id), SHORT)),
        Import::Identity => "import by its identity".to_owned(),
        Import::Later => "import ← known after apply".to_owned(),
    }
}

/// ` · tags.a, size`, the first few.
fn paths(change: &ResourceChange) -> String {
    const FIRST: usize = 4;
    let first: Vec<String> = change.changed.iter().take(FIRST).map(Path::to_string).collect();
    let are_more = change.changed.len() > FIRST || change.more_changed;
    match first.is_empty() {
        true => String::new(),
        false => format!(" · {}{}", first.join(", "), if are_more { ", …" } else { "" }),
    }
}

fn drift(change: &ResourceChange) -> String {
    match change.action {
        Action::Delete => "deleted outside Terraform".to_owned(),
        Action::Update => format!("changed outside Terraform{}", paths(change)),
        // Its address is another, by a `moved` block or a command, and nobody touched it.
        Action::None if change.is_move() => moved(change),
        action => format!("{} outside Terraform", action.word()),
    }
}

/// `replace (delete, then create) · can't change in place · engine forces it`.
fn risk(change: &ResourceChange) -> String {
    const FIRST: usize = 3;
    let mut said = match change.action {
        Action::DeleteThenCreate => "replace (delete, then create)",
        Action::CreateThenDelete => "replace (create, then delete)",
        Action::CreateThenForget | Action::ForgetThenCreate => {
            "replace (create, the old one kept in the cloud, out of state)"
        }
        Action::Delete if change.deposed.is_some() => "delete its deposed object",
        Action::Forget => "forget: kept in the cloud, out of state",
        Action::Unknown => "an action Overterm doesn't know: it may destroy it",
        action => action.word(),
    }
    .to_owned();
    if let Some(reason) = &change.reason {
        let ours = change.reason_said().map(Into::into);
        said.push_str(&format!(" · {}", ours.unwrap_or_else(|| escaped(reason))));
    }
    if !change.replace_paths.is_empty() {
        let first: Vec<String> =
            change.replace_paths.iter().take(FIRST).map(Path::to_string).collect();
        said.push_str(&format!(" · {} forces it", first.join(", ")));
    }
    said
}

/// Which rows are shown: with several of them what any one lets through.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Chip {
    Replace,
    /// And what is forgotten, or nobody knows.
    Delete,
    Update,
    Create,
    Drift,
    Moved,
    Imported,
}

impl Chip {
    pub const ALL: [Self; 7] = [
        Self::Replace,
        Self::Delete,
        Self::Update,
        Self::Create,
        Self::Drift,
        Self::Moved,
        Self::Imported,
    ];

    /// Of what is planned.
    fn lets(self, change: &ResourceChange) -> bool {
        match self {
            Self::Replace => change.action.is_replace(),
            Self::Delete => change.action.is_risky() && !change.action.is_replace(),
            Self::Update => change.action == Action::Update,
            Self::Create => change.action == Action::Create,
            Self::Drift => false,
            Self::Moved => change.is_move(),
            Self::Imported => change.import.is_some(),
        }
    }
}

/// What was typed into the filter. `type:`, `module:`, `provider:` and `line:` each want a
/// part of that, `a|b` either of two and `module:root` the root's own; all of them together.
/// What is left is a part of the address, or of the one before.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    text: String,
    kinds: Vec<String>,
    modules: Vec<String>,
    providers: Vec<String>,
    lines: Vec<AtLine>,
}

/// What a query is asked of.
struct Asked<'a> {
    address: &'a str,
    previous: Option<&'a str>,
    kind: &'a str,
    module: Option<&'a str>,
    provider: &'a str,
}

impl<'a> From<&'a ResourceChange> for Asked<'a> {
    fn from(change: &'a ResourceChange) -> Self {
        Self {
            address: &change.address,
            previous: change.previous_address.as_deref(),
            kind: &change.kind,
            module: change.module.as_deref(),
            provider: &change.provider,
        }
    }
}

impl<'a> From<&'a ActionInvocation> for Asked<'a> {
    /// The provider of `aws_lambda_invoke` is `aws`.
    fn from(action: &'a ActionInvocation) -> Self {
        Self {
            address: &action.address,
            previous: None,
            kind: &action.kind,
            module: address::module(&action.address),
            provider: action.kind.split('_').next().unwrap_or(&action.kind),
        }
    }
}

impl Query {
    pub fn read(typed: &str) -> Self {
        let typed = typed.trim().to_lowercase();
        let mut query = Self::default();
        let mut rest = Vec::new();
        let mut has_words = false;
        for word in typed.split([' ', '\t']).filter(|word| !word.is_empty()) {
            let value = word.split_once(':').filter(|(_, value)| !value.is_empty());
            let line = value.filter(|(word, _)| *word == "line");
            match (value, line.and_then(|(_, value)| AtLine::read(value))) {
                (Some(("type", value)), _) => query.kinds.push(value.to_owned()),
                (Some(("module", value)), _) => query.modules.push(value.to_owned()),
                (Some(("provider", value)), _) => query.providers.push(value.to_owned()),
                (_, Some(line)) => query.lines.push(line),
                _ => {
                    rest.push(word);
                    continue;
                }
            }
            has_words = true;
        }
        query.text = if has_words { rest.join(" ") } else { typed };
        query
    }

    fn lets<'a>(&self, asked: impl Into<Asked<'a>>) -> bool {
        let Asked { address, previous, kind, module, provider } = asked.into();
        let has = |text: &str, part: &str| text.to_lowercase().contains(part);
        let is_named = has(address, &self.text) || previous.is_some_and(|it| has(it, &self.text));
        let all = |wanted: &[String], is_so: &dyn Fn(&str) -> bool| {
            wanted.iter().all(|value| {
                let mut either = value.split('|').filter(|one| !one.is_empty()).peekable();
                if either.peek().is_none() { is_so(value) } else { either.any(is_so) }
            })
        };
        is_named
            && all(&self.kinds, &|one| has(kind, one))
            && all(&self.modules, &|one| match one {
                "root" => module.is_none(),
                _ => module.is_some_and(|module| has(module, one)),
            })
            && all(&self.providers, &|one| has(provider, one))
    }
}

/// What the person wants to see of a plan.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Shown {
    pub query: Query,
    /// None of them is all.
    pub chips: BTreeSet<Chip>,
}

/// The rows of a plan. `chains` are for a `line:` in the query.
pub fn rows(plan: &Plan, shown: &Shown, chains: &Chains) -> Vec<Row> {
    let Shown { query, chips } = shown;
    let is_on = |chip: Chip| chips.is_empty() || chips.contains(&chip);
    let is_shown = |change: &ResourceChange| {
        query.lets(change) && (chips.is_empty() || chips.iter().any(|chip| chip.lets(change)))
    };
    let of = |is_one: &dyn Fn(&ResourceChange) -> bool| -> Vec<usize> {
        let all = plan.changes.iter().enumerate();
        all.filter(|(_, change)| is_one(change) && is_shown(change)).map(|(at, _)| at).collect()
    };
    let mut rows = Vec::new();
    let mut add = |section, all: Vec<Vec<usize>>| {
        rows.extend(all.into_iter().map(|of| Row { section, of }));
    };
    let each = |all: Vec<usize>| all.into_iter().map(|at| vec![at]).collect::<Vec<_>>();

    if is_on(Chip::Drift) {
        let all = plan.drift.iter().enumerate().filter(|(_, change)| query.lets(*change));
        add(Section::Drift, all.map(|(at, _)| vec![at]).collect());
    }
    let mut risky = of(&|change| change.action.is_risky());
    risky.sort_by_key(|at| match plan.changes[*at].action {
        Action::Unknown => 0,
        Action::Delete => 2,
        Action::Forget => 3,
        _ => 1,
    });
    add(Section::Risky, each(risky));
    if is_on(Chip::Delete) || is_on(Chip::Replace) {
        let all = plan.actions.iter().enumerate().filter(|(_, action)| query.lets(*action));
        add(Section::Actions, all.map(|(at, _)| vec![at]).collect());
    }
    let grown = of(&|change| matches!(change.action, Action::Create | Action::Update));
    add(Section::Changes, folded_by(grown, |at| &plan.changes[at]));
    let is_quiet = |change: &ResourceChange| change.action == Action::None;
    if is_on(Chip::Moved) {
        add(Section::Moved, each(of(&|change| is_quiet(change) && change.is_move())));
    }
    if is_on(Chip::Imported) {
        // One that is moved too has its row there already.
        let has_row = |change: &ResourceChange| change.is_move() && is_on(Chip::Moved);
        let all = of(&|change| is_quiet(change) && change.import.is_some() && !has_row(change));
        add(Section::Imported, each(all));
    }
    if chips.is_empty() {
        let reads = of(&|change| change.action == Action::Read);
        add(Section::Reads, if reads.is_empty() { Vec::new() } else { vec![reads] });
    }
    if !query.lines.is_empty() {
        rows.retain(|row| {
            let links = row.change().map_or(&[][..], |change| chains.get(change));
            query.lines.iter().all(|line| line.is_in(links))
        });
    }
    rows
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Grouping {
    /// The list as it is, in no groups.
    #[default]
    Section,
    Module,
    Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Group {
    /// `root module`, `module.net`, `aws_s3_bucket`; `None` where there are no groups.
    pub title: Option<String>,
    pub rows: Vec<Row>,
}

impl Group {
    /// How many resources are in it.
    pub fn count(&self) -> usize {
        self.rows.iter().map(Row::count).sum()
    }
}

/// `rows` in groups by name, the root's own module first.
pub fn groups(plan: &Plan, rows: Vec<Row>, by: Grouping) -> Vec<Group> {
    if by == Grouping::Section {
        return vec![Group { title: None, rows }];
    }
    let name = |asked: Asked| match by {
        Grouping::Module => asked.module.unwrap_or_default().to_owned(),
        _ => asked.kind.to_owned(),
    };
    let mut groups: BTreeMap<String, Vec<Row>> = BTreeMap::new();
    for row in rows {
        // What is folded into one is of one block. Data sources are of any.
        let mut parts: BTreeMap<String, Vec<usize>> = BTreeMap::new();
        for at in row.of {
            let of = match row.section {
                Section::Drift => plan.drift.get(at).map(Asked::from),
                Section::Actions => plan.actions.get(at).map(Asked::from),
                _ => plan.changes.get(at).map(Asked::from),
            };
            parts.entry(of.map(name).unwrap_or_default()).or_default().push(at);
        }
        for (name, of) in parts {
            groups.entry(name).or_default().push(Row { section: row.section, of });
        }
    }
    let title = |name: String| match name.is_empty() {
        true => "root module".to_owned(),
        false => escaped(&name).into_owned(),
    };
    groups.into_iter().map(|(name, rows)| Group { title: Some(title(name)), rows }).collect()
}
