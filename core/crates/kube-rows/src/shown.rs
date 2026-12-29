//! Which columns a list shows and how a person left them.

use std::borrow::Cow;
use std::collections::HashMap;
use std::fmt;
use std::str::FromStr;

use serde_json::{Map, Value, json};

use crate::health::{self, Rollout};
use crate::rows::Rows;
use crate::scope::Scope;
use crate::table::{Column, Columns};
use crate::view::Sort;

/// A column of a list: one of the server's, by its place in the Table, or one
/// that is put beside them. As it is kept: `c2`, `namespace`, `hint.status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColumnId {
    Cell(usize),
    /// Where rows of several namespaces are listed, as `kubectl get -A` has it.
    Namespace,
    /// Deployments', read off their counts.
    Status,
    /// What the row's object uses, which the server's rows don't say.
    Used(Used),
}

/// What a pod or a node uses, or which part that is of what it asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Used {
    Cpu,
    Memory,
    CpuOfRequests,
    CpuOfLimits,
    MemoryOfRequests,
    MemoryOfLimits,
    /// What is in a claim's volume.
    Volume,
}

/// Which columns of what is used are offered beside the server's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Beside {
    pub uses: bool,
    /// The parts, among `-o wide`'s.
    pub shares: bool,
    /// What is in the volumes of claims.
    pub volumes: bool,
}

impl Beside {
    pub fn has(self, used: Used) -> bool {
        match used {
            Used::Volume => self.volumes,
            used if used.is_share() => self.shares,
            _ => self.uses,
        }
    }
}

impl Used {
    pub const ALL: [Self; 7] = [
        Self::Cpu,
        Self::Memory,
        Self::CpuOfRequests,
        Self::CpuOfLimits,
        Self::MemoryOfRequests,
        Self::MemoryOfLimits,
        Self::Volume,
    ];

    pub fn is_share(self) -> bool {
        !matches!(self, Self::Cpu | Self::Memory | Self::Volume)
    }

    pub fn is_of_limits(self) -> bool {
        matches!(self, Self::CpuOfLimits | Self::MemoryOfLimits)
    }

    /// As it is kept: the Swift app's names.
    fn name(self) -> &'static str {
        match self {
            Self::Cpu => "metrics.cpu",
            Self::Memory => "metrics.memory",
            Self::CpuOfRequests => "shares.cpu.request",
            Self::CpuOfLimits => "shares.cpu.limit",
            Self::MemoryOfRequests => "shares.memory.request",
            Self::MemoryOfLimits => "shares.memory.limit",
            Self::Volume => "prometheus.volume",
        }
    }

    /// Its title, and what it means.
    fn said(self) -> (&'static str, &'static str) {
        const REQUESTS: &str = "from metrics-server, against what its containers request, from \
            kube-state-metrics by Prometheus. Read a namespace at a time, every 5 min.";
        const LIMITS: &str = "from metrics-server, against its containers' limits, from \
            kube-state-metrics by Prometheus. Orange from 80%, red from 100%.";
        match self {
            Self::Cpu => ("CPU", "CPU used, as metrics-server says it. Read while it shows."),
            Self::Memory => (
                "Memory",
                "Memory used (the working set), as metrics-server says it. Read while \
                    it shows.",
            ),
            Self::CpuOfRequests => ("%CPU/R", REQUESTS),
            Self::CpuOfLimits => ("%CPU/L", LIMITS),
            Self::MemoryOfRequests => ("%MEM/R", REQUESTS),
            Self::MemoryOfLimits => ("%MEM/L", LIMITS),
            Self::Volume => (
                "Used",
                "What the volume holds against its capacity, as the kubelet says it, from \
                    Prometheus. Read while it shows.",
            ),
        }
    }
}

impl fmt::Display for ColumnId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Cell(at) => write!(f, "c{at}"),
            Self::Namespace => f.write_str("namespace"),
            Self::Status => f.write_str("hint.status"),
            Self::Used(used) => f.write_str(used.name()),
        }
    }
}

impl FromStr for ColumnId {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        match text {
            "namespace" => Ok(Self::Namespace),
            "hint.status" => Ok(Self::Status),
            _ => {
                let used = Used::ALL.into_iter().find(|it| it.name() == text).map(Self::Used);
                let cell = || text.strip_prefix('c')?.parse().ok().map(Self::Cell);
                used.or_else(cell).ok_or(())
            }
        }
    }
}

impl Columns {
    /// Where the objects' names are.
    pub fn of_name(&self) -> ColumnId {
        ColumnId::Cell(self.name)
    }

    /// The server's Status, where the kind has one.
    pub fn of_status(&self) -> Option<ColumnId> {
        self.status.map(ColumnId::Cell)
    }
}

/// A column as it is drawn.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub id: ColumnId,
    pub title: String,
    /// What it means, in the server's words where they are the server's.
    pub help: String,
    /// Its cells are numbers, and stand to the right.
    pub numeric: bool,
    /// As a person drew it; `None` for its own.
    pub width: Option<f64>,
}

const ROLLOUT_HELP: &str =
    "Read off Ready, Up-to-date and Available: the server's list has no Status.";

/// The columns of `rows` as `layout` has them: the server's own, `-o wide`'s
/// too where that was asked for; the namespace first where rows of several are
/// listed; a Deployment's Status before its Age, and so what is used.
pub fn columns(rows: &Rows, scope: &Scope, layout: &Layout, beside: Beside) -> Vec<Shown> {
    let mut all = every_column(rows, scope, beside);
    let place: HashMap<String, usize> = {
        let ids: Vec<String> = all.iter().map(|(column, _)| column.id.to_string()).collect();
        arranged(&ids, &layout.order)
            .into_iter()
            .enumerate()
            .map(|(place, id)| (id, place))
            .collect()
    };
    all.sort_by_key(|(column, _)| place.get(&column.id.to_string()).copied());
    let name = ColumnId::Cell(rows.columns().name);
    let is_shown = |column: &Shown, is_wide: bool| {
        // A list without its names is none, however it was left.
        column.id == name
            || (layout.wide || !is_wide) && !layout.hidden.contains(&column.id.to_string())
    };
    let shown = all.into_iter().filter(|(column, is_wide)| is_shown(column, *is_wide));
    shown.map(|(column, _)| Shown { width: layout.width(column.id), ..column }).collect()
}

/// Every column there may be, in the list's own order, and whether it is one
/// of `-o wide`'s.
fn every_column(rows: &Rows, scope: &Scope, beside: Beside) -> Vec<(Shown, bool)> {
    let (kind, server) = (rows.kind(), rows.columns());
    let shown = |id, column: &Column| {
        let (title, help) = (column.name.clone(), column.description.clone());
        (
            Shown { id, title, help, numeric: health::is_numeric(column, kind), width: None },
            column.priority != 0,
        )
    };
    let mut all: Vec<_> =
        server.iter().enumerate().map(|(at, column)| shown(ColumnId::Cell(at), column)).collect();
    if all.is_empty() {
        return all;
    }
    if Rollout::applies(kind, server) {
        let at = server.age.unwrap_or(all.len());
        all.insert(
            at,
            shown(
                ColumnId::Status,
                &Column { description: ROLLOUT_HELP.into(), ..Column::new("Status") },
            ),
        );
    }
    let offered = |it: &Used| beside.has(*it);
    let at = server.age.unwrap_or(all.len()).min(all.len());
    let used = Used::ALL.into_iter().filter(offered).map(|it| {
        let (id, (title, help)) = (ColumnId::Used(it), it.said());
        let column =
            Shown { id, title: title.into(), help: help.into(), numeric: true, width: None };
        (column, it.is_share())
    });
    all.splice(at..at, used);
    if kind.namespaced && scope.spans() && server.namespace.is_none() {
        all.insert(0, shown(ColumnId::Namespace, &Column::new("Namespace")));
    }
    all
}

/// `ids` in the order they were dragged into; one that `order` doesn't name,
/// which came later, stands behind the one it follows of itself.
fn arranged(ids: &[String], order: &[String]) -> Vec<String> {
    if order.is_empty() {
        return ids.to_vec();
    }
    let mut arranged: Vec<String> = order.iter().filter(|id| ids.contains(id)).cloned().collect();
    for (at, id) in ids.iter().enumerate().filter(|(_, id)| !order.contains(id)) {
        let before = at.checked_sub(1).and_then(|at| arranged.iter().position(|id| *id == ids[at]));
        arranged.insert(before.map_or(0, |place| place + 1), id.clone());
    }
    arranged
}

/// How a person left a kind's list. Columns go by their [`ColumnId`] as text,
/// for not every one a list was left with is known to every version.
#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// The column it is sorted by; by namespace and name without one.
    pub sort: Option<String>,
    pub ascending: bool,
    /// With `-o wide`'s columns.
    pub wide: bool,
    pub hidden: Vec<String>,
    /// Every column in the order they were dragged into, hidden ones in their
    /// places; the list's own order when it is empty.
    pub order: Vec<String>,
    pub widths: Vec<(String, f64)>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            sort: None,
            ascending: true,
            wide: false,
            hidden: vec![],
            order: vec![],
            widths: vec![],
        }
    }
}

impl Layout {
    pub fn sort(&self) -> Option<Sort> {
        Some(Sort { column: self.sort.as_ref()?.parse().ok()?, descending: !self.ascending })
    }

    fn width(&self, id: ColumnId) -> Option<f64> {
        let id = id.to_string();
        self.widths.iter().find_map(|(of, width)| (*of == id).then_some(*width))
    }

    /// The shown columns were dragged into the order `shown`: they take the
    /// places they had among all of them, and the others keep theirs.
    pub fn drag(&mut self, rows: &Rows, scope: &Scope, beside: Beside, shown: &[ColumnId]) {
        let ids: Vec<String> = every_column(rows, scope, beside)
            .iter()
            .map(|(column, _)| column.id.to_string())
            .collect();
        let shown: Vec<String> =
            shown.iter().map(ToString::to_string).filter(|id| ids.contains(id)).collect();
        let mut next = shown.iter();
        let place =
            |id: String| if shown.contains(&id) { next.next().cloned().unwrap_or(id) } else { id };
        self.order = arranged(&ids, &self.order).into_iter().map(place).collect();
    }

    fn read(value: &Value) -> Self {
        let words = |key: &str| {
            let list = value[key].as_array().into_iter().flatten().filter_map(Value::as_str);
            list.take(MOST_COLUMNS).map(Into::into).collect()
        };
        let widths = value["widths"].as_object().into_iter().flatten().take(MOST_COLUMNS);
        Self {
            sort: value["sortColumn"].as_str().map(Into::into),
            ascending: value["ascending"].as_bool().unwrap_or(true),
            wide: value["wide"].as_bool().unwrap_or(false),
            hidden: words("hidden"),
            order: words("columnOrder"),
            widths: widths
                .filter_map(|(id, width)| Some((id.clone(), width.as_f64().filter(|w| *w > 0.0)?)))
                .collect(),
        }
    }

    fn write(&self) -> Value {
        let widths: Map<_, _> =
            self.widths.iter().map(|(id, width)| (id.clone(), json!(width))).collect();
        let mut value = json!({
            "ascending": self.ascending, "wide": self.wide, "hidden": self.hidden, "columnOrder": self.order, "widths": widths,
        });
        if let Some(sort) = &self.sort {
            value["sortColumn"] = json!(sort);
        }
        value
    }
}

const MOST_COLUMNS: usize = 2_000;

/// Every kind's layout, by the kind's full name (`deployments.apps`), as they
/// are kept between launches. The one changed longest ago is first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layouts(Vec<(String, Layout)>);

impl Layouts {
    /// Past so many the oldest goes: a cluster may have hundreds of kinds.
    pub const MOST: usize = 200;

    pub fn of(&self, kind: &str) -> Cow<'_, Layout> {
        let known = self.0.iter().find(|(of, _)| of == kind);
        known.map_or(Cow::Owned(Layout::default()), |(_, layout)| Cow::Borrowed(layout))
    }

    /// Whether that changed anything. A list left as it comes is not kept.
    pub fn set(&mut self, kind: &str, layout: Layout) -> bool {
        if *self.of(kind) == layout {
            return false;
        }
        self.0.retain(|(of, _)| of != kind);
        if layout != Layout::default() {
            self.0.push((kind.into(), layout));
        }
        self.0.drain(..self.0.len().saturating_sub(Self::MOST));
        true
    }

    /// As they were written; none of what can't be read.
    pub fn read(text: &str) -> Self {
        let value: Value = serde_json::from_str(text).unwrap_or_default();
        let mut layouts = Self::default();
        let kinds = |kind: &str| {
            Some(Layout::read(value["kinds"].get(kind).filter(|layout| layout.is_object())?))
        };
        for kind in value["order"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if let Some(layout) = kinds(kind) {
                layouts.set(kind, layout);
            }
        }
        layouts
    }
}

impl fmt::Display for Layouts {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let kinds: Map<_, _> =
            self.0.iter().map(|(kind, layout)| (kind.clone(), layout.write())).collect();
        let order: Vec<&str> = self.0.iter().map(|(kind, _)| &**kind).collect();
        write!(f, "{}", json!({"kinds": kinds, "order": order}))
    }
}
