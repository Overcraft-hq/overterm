//! A cluster as a whole: what it uses against what it has, which namespaces use the most, and
//! how hot each node was.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use overterm_chart::{Chart, Level, Point, Series, Unit, Window, Zone, percent};
use overterm_kube_metrics::objects::Room;
use overterm_kube_metrics::ring::{Key, Ring};
use overterm_kube_metrics::usage::Usage;
use overterm_kube_prometheus::page::Topic;
use overterm_kube_prometheus::reads::Reading;
use overterm_kube_rows::wire::Now;

use crate::panel::{Chip, From, Panel, chart_of, level, line, part, series, window, within};
use crate::strip::Strip;

/// The two that a cluster is asked about: the answer's id, what it is, and in what.
const BOTH: [(&str, &str, Unit, Topic); 2] =
    [("cpu", "CPU", Unit::Cores, Topic::Cpu), ("memory", "Memory", Unit::Bytes, Topic::Memory)];

/// What it is held against, by the parts of the answer.
const LEVELS: [(&str, Level); 4] = [
    ("requests", Level::Wanted),
    ("limits", Level::Limit),
    ("allocatable", Level::Usable),
    ("capacity", Level::Whole),
];

/// CPU and memory of the whole cluster, as Prometheus has them. `kept_from`: from when on it
/// has something, if it says so, in seconds since 1970.
pub fn cluster(reading: &Reading, kept_from: Option<i64>, zone: Zone) -> [Panel; 2] {
    BOTH.map(|(id, title, unit, topic)| {
        let mut chart = chart_of(reading, title, unit, kept_from, zone);
        let used = line(reading, id, "usage", &chart);
        chart.series.push(series(id, title, &used, &chart));
        let levels = LEVELS.map(|(name, what)| level(what, name, line(reading, id, name, &chart)));
        chart.series.extend(levels.into_iter().flatten());
        let last = |name: &str| chart.series.iter().find(|it| it.id == name)?.last();
        let chip = |name: &str| {
            let percent = percent(last(name)?, last("allocatable")?)?;
            let is_alert = percent > 100;
            let more = if is_alert { " · overcommitted" } else { "" };
            Some(Chip { text: format!("{name} {percent}% of allocatable{more}"), is_alert })
        };
        let chips = ["requests", "limits"].into_iter().filter_map(chip).collect();
        let newest = last(id);
        let from = From::Prometheus(reading.plan.source);
        let mut panel = Panel::new(format!("cluster/{id}"), chart, from);
        panel.chips = chips;
        panel.now(newest);
        panel.why = reading.plan.refused.get(&topic).cloned();
        panel
    })
}

/// How far back the chart of a cluster that was just opened goes at least, in milliseconds.
const LEAST: i64 = 600_000;
/// How often metrics-server is asked, in milliseconds.
const USUAL: i64 = 15_000;

/// How far apart samples came, in milliseconds: the middle of what was between two of a run,
/// and never less than they are asked for. A metrics-server that looks once a minute has one a
/// minute, however often it is asked.
pub(crate) fn apart(runs: &[Vec<Point>]) -> i64 {
    let mut gaps: Vec<i64> =
        runs.iter().flat_map(|run| run.windows(2)).map(|two| two[1].0 - two[0].0).collect();
    gaps.sort_unstable();
    gaps.get(gaps.len() / 2).copied().unwrap_or(USUAL).max(USUAL)
}

fn all_of(rooms: &HashMap<String, Room>, of: fn(&Room) -> Option<Usage>) -> Option<Usage> {
    // Without one of them it would be less than there is.
    let sum = rooms.values().map(of).sum::<Option<Usage>>();
    sum.filter(|_| !rooms.is_empty())
}

/// The same as it was sampled while somebody looked. `rooms`: what each node has. What the
/// pods ask for isn't there: for that every pod's object would have to be read.
pub fn cluster_sampled(ring: &Ring, rooms: &HashMap<String, Room>, now: Now) -> [Panel; 2] {
    let runs = ring.runs(&Key::Cluster, now);
    let allocatable = all_of(rooms, |room| room.allocatable);
    let capacity = all_of(rooms, |room| room.capacity);
    BOTH.map(|(id, title, unit, _)| {
        let of = |usage: Usage| if unit == Unit::Cores { usage.cpu } else { usage.memory };
        let points = |run: &Vec<overterm_kube_metrics::ring::Point>| {
            run.iter().map(|point| (point.at, of(point.usage))).collect::<Vec<_>>()
        };
        let runs: Vec<Vec<Point>> = runs.iter().map(points).collect();
        let all = || runs.iter().flatten().map(|(at, _)| *at);
        let start = all().next().unwrap_or(now.clock).min(now.clock - LEAST);
        let end = all().next_back().unwrap_or(now.clock).max(start + 1);
        let step = apart(&runs);
        let mut chart = Chart::new(title, unit, Window { start, end }, step);
        chart.series.push(Series::new(id, title, runs));
        let beside =
            [("allocatable", Level::Usable, allocatable), ("capacity", Level::Whole, capacity)];
        for (name, what, usage) in beside {
            chart.series.extend(usage.map(|usage| Series::level(what, name, name, of(usage))));
        }
        let newest = chart.series[0].last();
        let part = newest.zip(allocatable).and_then(|(used, all)| percent(used, of(all)));
        let mut panel = Panel::new(format!("cluster/{id}"), chart, From::Samples(step / 1_000));
        panel.chips.extend(part.map(|percent| Chip {
            text: format!("{percent}% of allocatable"),
            is_alert: percent >= 90,
        }));
        panel.chips.push(Chip::new("requests need Prometheus (kube-state-metrics)"));
        panel.now(newest);
        panel
    })
}

/// The CPU of the namespaces that use the most, and of all others together. `None` while
/// nothing was read.
pub fn namespaces(reading: &Reading, kept_from: Option<i64>, zone: Zone) -> Option<Panel> {
    let mut chart = chart_of(reading, "CPU by namespace", Unit::Cores, kept_from, zone);
    let from = From::Prometheus(reading.plan.source);
    let refused = reading.plan.refused.get(&Topic::Cpu);
    if reading.series("cpu").is_empty() && refused.is_none() {
        return None;
    }
    chart.is_stacked = true;
    let total = line(reading, "cpu", "total", &chart);
    let mut others: BTreeMap<i64, f64> = total.iter().copied().collect();
    let each: HashMap<&str, _> =
        part(reading, "cpu", "each").map(|line| (line.label("namespace"), line)).collect();
    let mut most = None;
    for name in reading.ranking.names(Topic::Cpu).unwrap_or_default() {
        let Some(line) = each.get(&**name) else { continue };
        let points = within(line, &chart);
        for (at, value) in &points {
            others.entry(*at).and_modify(|rest| *rest -= value);
        }
        let last = points.last().map(|(_, value)| Unit::Cores.say(*value));
        most = most.or(last.map(|last| Chip::new(format!("most: {name} {last}"))));
        // One may be called `other` too.
        chart.series.push(series(&format!("namespace/{name}"), name, &points, &chart));
    }
    // What the two were read a moment apart isn't somebody's.
    let others: Vec<Point> = others.into_iter().map(|(at, rest)| (at, rest.max(0.0))).collect();
    let is_all = chart.series.is_empty();
    if is_all || others.iter().any(|(_, rest)| *rest > 0.0) {
        let name = if is_all { "all namespaces" } else { "other" };
        chart.series.push(series("other", name, &others, &chart));
    }
    let mut panel = Panel::new("cluster/namespaces", chart, from);
    panel.now(total.last().map(|(_, value)| *value));
    panel.chips.extend(most);
    panel.why = refused.cloned();
    Some(panel)
}

/// A node, with its cells. One that isn't known to have anything has none.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub name: String,
    pub cpu: Option<Strip>,
    pub memory: Option<Strip>,
}

/// The hottest nodes, by name, and how many more there are.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Nodes {
    pub nodes: Vec<Node>,
    pub more: usize,
    pub why: Option<String>,
}

/// More rows than these nobody looks through.
const NODES: usize = 50;

impl Node {
    /// The larger part of the two now, or else the highest there was.
    fn heat(&self) -> f64 {
        let of = |strip: &Strip| strip.now().or(strip.peak().map(|(part, _)| part));
        let parts = [&self.cpu, &self.memory].into_iter().flatten().filter_map(of);
        parts.fold(-1.0, f64::max)
    }
}

impl Nodes {
    fn of(nodes: impl Iterator<Item = Node>) -> Self {
        let has_any = |node: &Node| node.cpu.is_some() || node.memory.is_some();
        let mut nodes: Vec<_> = nodes.filter(has_any).collect();
        nodes.sort_by(|a, b| b.heat().total_cmp(&a.heat()).then_with(|| a.name.cmp(&b.name)));
        let more = nodes.len().saturating_sub(NODES);
        nodes.truncate(NODES);
        nodes.sort_by(|a, b| a.name.cmp(&b.name));
        Self { nodes, more, why: None }
    }
}

/// The nodes over the time that was read. `rooms`: what each has, where Prometheus doesn't
/// say it.
pub fn nodes(reading: &Reading, rooms: &HashMap<String, Room>) -> Nodes {
    let why = reading.plan.refused.get(&Topic::Cpu).cloned();
    let Some(span) = reading.span.filter(|_| why.is_none()) else {
        return Nodes { why, ..Nodes::default() };
    };
    let Window { start, end } = window(&span);
    // cAdvisor's own series may name it by where it is scraped.
    let name = |line: &overterm_kube_prometheus::answer::Series| {
        let names = [line.label("node"), line.label("instance")];
        names.into_iter().find(|name| !name.is_empty()).map(str::to_owned)
    };
    let mut names = BTreeSet::new();
    let [cpu, memory] = ["cpu", "memory"].map(|id| {
        let has: HashMap<_, _> = part(reading, id, "allocatable")
            .filter_map(|line| Some((name(line)?, line.last()?)))
            .collect();
        let used: HashMap<_, _> = part(reading, id, "usage")
            .filter_map(|line| Some((name(line)?, &line.points)))
            .collect();
        names.extend(used.keys().cloned());
        (used, has)
    });
    let row = |name: String| {
        let room = rooms.get(&name).and_then(|room| room.allocatable);
        let of = |(used, has): &(HashMap<String, &Vec<Point>>, HashMap<String, f64>), room| {
            Strip::over(used.get(&name)?, has.get(&name).copied().or(room), start, end)
        };
        let (cpu, memory) =
            (of(&cpu, room.map(|room| room.cpu)), of(&memory, room.map(|room| room.memory)));
        Node { name, cpu, memory }
    };
    Nodes::of(names.into_iter().map(row))
}

/// One node's last quarter of an hour, as it was sampled while somebody looked.
pub fn node_sampled(ring: &Ring, name: &str, room: &Room) -> Node {
    let runs = ring.row(&Key::Node(name.into()));
    let of = |of: fn(Usage) -> f64| {
        let points = runs.iter().map(|run| run.iter().map(|it| (it.at, of(it.usage))).collect());
        Strip::sampled(&points.collect::<Vec<_>>(), room.allocatable.map(of))
    };
    Node { name: name.into(), cpu: of(|it| it.cpu), memory: of(|it| it.memory) }
}

/// The nodes of the last quarter of an hour, as they were sampled while somebody looked.
pub fn nodes_sampled(ring: &Ring, rooms: &HashMap<String, Room>) -> Nodes {
    Nodes::of(rooms.iter().map(|(name, room)| node_sampled(ring, name, room)))
}
