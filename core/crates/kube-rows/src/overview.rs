//! A cluster, or some namespaces of it, at a glance: what fails first, then how many of each
//! kind there are, its applications and what was warned of in the last hour.
//!
//! It is made from lists of rows alone, never from the objects: [`parts`] says which. The
//! pods are asked for by each phase, so that a count is the server's word for it and no
//! guess from a Status cell.

use std::cmp::Ordering;
use std::collections::BTreeMap;

use crate::ask::Carried;
use crate::discovery::{Discovery, Stands};
use crate::health::{self, Tone};
use crate::kind::Kind;
use crate::row::RowId;
use crate::rows::{Listed, Rows};
use crate::scope::ONE_BY_ONE;
use crate::selectors::Selectors;

/// In the order in which the API has them.
pub const PHASES: [&str; 5] = ["Running", "Pending", "Succeeded", "Failed", "Unknown"];
/// How long ago a warning was at most, in milliseconds.
const RECENT: i64 = 3_600_000;
const WARNINGS: usize = 50;

const NAME: &str = "app.kubernetes.io/name";
const INSTANCE: &str = "app.kubernetes.io/instance";
const PART_OF: &str = "app.kubernetes.io/part-of";

/// One of the lists that it is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Part {
    /// Those of a phase.
    Pods(&'static str),
    /// Of a kind, by its title.
    Workloads(&'static str),
    Nodes,
    Warnings,
}

impl Part {
    pub fn title(self) -> String {
        match self {
            Self::Pods(phase) => format!("{phase} pods"),
            Self::Workloads(title) => title.into(),
            Self::Nodes => "Nodes".into(),
            Self::Warnings => "Warning events".into(),
        }
    }

    /// What of its kind is asked for.
    pub fn selectors(self) -> Selectors {
        let field = match self {
            Self::Pods(phase) => Some(format!("status.phase={phase}")),
            Self::Warnings => Some("type=Warning".into()),
            Self::Workloads(_) | Self::Nodes => None,
        };
        Selectors { field, ..Selectors::default() }
    }

    /// The labels say which application a workload is of.
    pub fn carried(self) -> Carried {
        if matches!(self, Self::Workloads(_)) { Carried::Metadata } else { Carried::Nothing }
    }
}

/// What is followed of a cluster that serves `discovery`: the pods, which each has, and of
/// the others those that it serves.
pub fn parts(discovery: Option<&Discovery>) -> Vec<(Part, Kind)> {
    let mut parts: Vec<_> = PHASES.map(|phase| (Part::Pods(phase), Kind::pods())).into();
    let Some(discovery) = discovery else { return parts };
    for (part, kind) in [
        (Part::Workloads("Deployments"), Kind::new("apps", "v1", "deployments", true)),
        (Part::Workloads("StatefulSets"), Kind::new("apps", "v1", "statefulsets", true)),
        (Part::Workloads("DaemonSets"), Kind::new("apps", "v1", "daemonsets", true)),
        (Part::Workloads("Jobs"), Kind::new("batch", "v1", "jobs", true)),
        (Part::Nodes, Kind::new("", "v1", "nodes", false)),
        (Part::Warnings, Kind::new("", "v1", "events", true)),
    ] {
        // In the version that it is served in.
        if let Stands::Served(served) = discovery.stands(&kind) {
            parts.push((part, served.kind.clone()));
        }
    }
    parts
}

/// How many namespaces each of the parts may follow one by one, so that ten of them aren't
/// ten times as many watches as a list has.
pub fn most(parts: &[(Part, Kind)]) -> usize {
    let count = parts.iter().filter(|(_, kind)| kind.namespaced).count();
    (ONE_BY_ONE / count.max(1)).max(1)
}

/// How many there are of a kind, and how they do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Count {
    pub title: &'static str,
    pub kind: Kind,
    pub total: usize,
    /// `12 running · 1 pending · 2 failing`.
    pub line: String,
    /// The same as parts of a bar.
    pub bar: Vec<(Tone, usize)>,
}

impl Count {
    fn new(title: &'static str, kind: Kind, parts: &[(Tone, usize, &str)]) -> Self {
        let total = parts.iter().map(|part| part.1).sum();
        let shown: Vec<_> = parts.iter().filter(|part| part.1 > 0).collect();
        let line = match shown[..] {
            [] => "none".into(),
            [(Tone::Good, 1, word)] => (*word).to_owned(),
            [(Tone::Good, count, word)] => format!("all {count} {word}"),
            _ => {
                let said: Vec<_> =
                    shown.iter().map(|(_, count, word)| format!("{count} {word}")).collect();
                said.join(" · ")
            }
        };
        let bar = shown.iter().map(|(tone, count, _)| (*tone, *count)).collect();
        Self { title, kind, total, line, bar }
    }

    /// Whether some of them fail.
    pub fn is_failing(&self) -> bool {
        self.bar.iter().any(|(tone, _)| *tone == Tone::Failed)
    }
}

/// The more a thing carries, the sooner it is said that it fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Subject {
    Node,
    Pod,
    Workload,
}

/// Something that somebody should look at.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Trouble {
    pub subject: Subject,
    pub kind: Kind,
    pub id: RowId,
    /// `pod/worker-1`.
    pub title: String,
    /// `CrashLoopBackOff · 14×`, `2/3 ready`.
    pub why: String,
    /// How often a pod was begun again.
    weight: i64,
}

impl Trouble {
    pub fn tone(&self) -> Tone {
        // A workload that isn't ready may be on its way.
        if self.subject == Subject::Workload { Tone::Waiting } else { Tone::Failed }
    }

    fn order(&self, other: &Self) -> Ordering {
        let first = self.subject.cmp(&other.subject).then(other.weight.cmp(&self.weight));
        let resource = |it: &Self, other: &Self| it.kind.resource.cmp(&other.kind.resource);
        first
            .then_with(|| resource(self, other))
            .then_with(|| self.kind.group.cmp(&other.kind.group))
            .then_with(|| self.id.as_ref().cmp(&other.id.as_ref()))
    }
}

/// One of an application's workloads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub kind: Kind,
    pub name: String,
    pub is_ready: bool,
}

/// Workloads that were installed together, as the labels that Kubernetes recommends say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Application {
    pub name: String,
    pub instance: Option<String>,
    /// The larger thing that it is a part of.
    pub part_of: Option<String>,
    pub namespace: Option<String>,
    pub members: Vec<Member>,
}

impl Application {
    pub fn not_ready(&self) -> usize {
        self.members.iter().filter(|it| !it.is_ready).count()
    }

    /// The first `most` of `all`, those that aren't ready before any other, and in the
    /// order in which they are.
    pub fn first(all: &[Self], most: usize) -> Vec<&Self> {
        let is_failing = |it: &&Self| it.not_ready() > 0;
        let failing = all.iter().filter(is_failing).count().min(most);
        let mut left = [most - failing, failing];
        let is_shown = |it: &&Self| {
            let left = &mut left[usize::from(is_failing(it))];
            let is_shown = *left > 0;
            *left = left.saturating_sub(1);
            is_shown
        };
        all.iter().filter(is_shown).collect()
    }
}

/// An event that warns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Warning {
    /// `pod/worker-1`.
    pub object: String,
    pub namespace: Option<String>,
    pub reason: String,
    pub message: String,
    pub count: Option<i64>,
    /// When it was seen last, in milliseconds since 1970.
    pub at: Option<i64>,
}

/// What there is to say. Parts that couldn't be read aren't in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overview {
    /// Of the phases that were read.
    pub phases: Vec<(&'static str, usize)>,
    pub counts: Vec<Count>,
    /// The worst first.
    pub troubles: Vec<Trouble>,
    pub nodes: Option<usize>,
    /// Those of a larger thing beside each other, by its name.
    pub applications: Vec<Application>,
    /// How many workloads have none of the labels.
    pub unlabelled: usize,
    /// Of the last hour, the newest first.
    pub warnings: Vec<Warning>,
}

impl Overview {
    pub fn of<'a>(read: impl IntoIterator<Item = (Part, &'a Rows)>, now: i64) -> Self {
        let mut read: Vec<_> = read.into_iter().collect();
        read.sort_by_key(|(part, _)| place(*part));
        let mut it = Self::default();
        it.pods(&read);
        let mut applications = BTreeMap::new();
        for (part, rows) in read {
            match part {
                Part::Pods(_) => {}
                Part::Workloads(title) => it.workloads(title, rows, &mut applications),
                Part::Nodes => it.nodes(rows),
                Part::Warnings => it.warnings(rows, now),
            }
        }
        it.applications = applications.into_values().collect();
        it.troubles.sort_by(Trouble::order);
        it
    }

    fn pods(&mut self, read: &[(Part, &Rows)]) {
        // A pod that fails is counted as that and not by its phase: one that can't get its
        // image is Pending, one that crashes again and again is Running.
        let (mut counts, mut failing, mut kind) = (BTreeMap::new(), 0, None);
        for (part, rows) in read {
            let Part::Pods(phase) = part else { continue };
            self.phases.push((phase, rows.len()));
            kind = Some(rows.kind().clone());
            let is_over = matches!(*phase, "Failed" | "Unknown");
            let fails = |row: &Listed| is_over || *phase != "Succeeded" && row.is_wrong();
            let troubles = rows.iter().filter(fails).map(|row| pod_trouble(rows, row));
            let before = self.troubles.len();
            self.troubles.extend(troubles);
            let wrong = self.troubles.len() - before;
            failing += wrong;
            counts.insert(*phase, rows.len() - wrong);
        }
        let Some(kind) = kind else { return };
        let of = |phase| counts.get(phase).copied().unwrap_or_default();
        self.counts.push(Count::new(
            "Pods",
            kind,
            &[
                (Tone::Good, of("Running"), "running"),
                (Tone::Done, of("Succeeded"), "completed"),
                (Tone::Waiting, of("Pending"), "pending"),
                (Tone::Failed, failing, "failing"),
            ],
        ));
    }

    fn workloads(
        &mut self,
        title: &'static str,
        rows: &Rows,
        applications: &mut BTreeMap<[String; 4], Application>,
    ) {
        for row in rows.iter() {
            if row.is_wrong() {
                self.troubles.push(Trouble {
                    subject: Subject::Workload,
                    title: format!("{}/{}", singular(title), row.id().name),
                    why: how_far(row).unwrap_or_else(|| "not ready".into()),
                    ..trouble(rows, row)
                });
            }
            let label = |key: &str| row.row().label(key).map(ToOwned::to_owned);
            let (name, instance) = (label(NAME), label(INSTANCE));
            let Some(called) = instance.clone().or(name.clone()) else {
                self.unlabelled += 1;
                continue;
            };
            let (part_of, namespace) = (label(PART_OF), row.id().namespace.map(ToOwned::to_owned));
            let name = name.unwrap_or_else(|| called.clone());
            // Those that are a part of nothing come last.
            let whole = part_of.as_ref().map_or("~".into(), |it| format!(" {}", it.to_lowercase()));
            let key = [whole, name.clone(), namespace.clone().unwrap_or_default(), called];
            let members = Vec::new();
            let application = applications.entry(key).or_insert(Application {
                name,
                instance,
                part_of,
                namespace,
                members,
            });
            application.members.push(Member {
                kind: rows.kind().clone(),
                name: row.id().name.into(),
                is_ready: !row.is_wrong(),
            });
        }
        self.counts.push(ready(title, rows));
    }

    fn nodes(&mut self, rows: &Rows) {
        self.nodes = Some(rows.len());
        let wrong = rows.iter().filter(|row| row.is_wrong());
        self.troubles.extend(wrong.map(|row| Trouble {
            subject: Subject::Node,
            title: format!("node/{}", row.id().name),
            why: "NotReady".into(),
            ..trouble(rows, row)
        }));
        if !rows.is_empty() {
            self.counts.push(ready("Nodes", rows));
        }
    }

    fn warnings(&mut self, rows: &Rows, now: i64) {
        let columns = rows.columns();
        let at = |name| columns.find(name);
        let (kind, object, reason) = (at("Type"), at("Object"), at("Reason"));
        let (message, count) = (at("Message"), at("Count"));
        fn text(row: Listed<'_>, at: Option<usize>) -> &str {
            at.map_or("", |at| row.row().cell(at).text)
        }
        let is_shown = |row: &Listed| {
            // One that was changed since is no longer what was asked for.
            (kind.is_none() || text(*row, kind) == "Warning")
                && row.born().is_none_or(|at| now - at <= RECENT)
        };
        let mut recent: Vec<_> = rows.iter().filter(is_shown).collect();
        let newest = |row: &Listed| row.born().map_or(i64::MAX, |at| -at);
        recent.sort_by(|a, b| newest(a).cmp(&newest(b)).then_with(|| a.id().cmp(&b.id())));
        for row in recent.into_iter().take(WARNINGS) {
            let object = Some(text(row, object)).filter(|it| !it.is_empty());
            self.warnings.push(Warning {
                object: object.unwrap_or(row.id().name).into(),
                namespace: row.id().namespace.map(ToOwned::to_owned),
                reason: text(row, reason).into(),
                message: text(row, message).trim().into(),
                count: count.and_then(|at| row.row().cell(at).whole()),
                at: row.born(),
            });
        }
    }

    /// `3 need attention`.
    pub fn attention(&self) -> Option<String> {
        match self.troubles.len() {
            0 => None,
            1 => Some("1 needs attention".into()),
            count => Some(format!("{count} need attention")),
        }
    }
}

/// Where a part is said among the others.
fn place(part: Part) -> usize {
    match part {
        Part::Pods(phase) => PHASES.iter().position(|it| *it == phase).unwrap_or_default(),
        Part::Workloads("Deployments") => 10,
        Part::Workloads("StatefulSets") => 11,
        Part::Workloads("DaemonSets") => 12,
        Part::Workloads(_) => 13,
        Part::Nodes => 14,
        Part::Warnings => 15,
    }
}

fn ready(title: &'static str, rows: &Rows) -> Count {
    let wrong = rows.wrong();
    let parts = [(Tone::Good, rows.len() - wrong, "ready"), (Tone::Failed, wrong, "not ready")];
    Count::new(title, rows.kind().clone(), &parts)
}

fn trouble(rows: &Rows, row: Listed) -> Trouble {
    Trouble {
        subject: Subject::Pod,
        kind: rows.kind().clone(),
        id: row.id().to_owned(),
        title: String::new(),
        why: String::new(),
        weight: 0,
    }
}

fn pod_trouble(rows: &Rows, row: Listed) -> Trouble {
    let pod = row.pod();
    let restarts = pod.and_then(|pod| pod.restarts).unwrap_or_default();
    let why = match pod.and_then(|pod| pod.failure()) {
        Some(failure) => failure.to_string(),
        None => row.status().into_owned(),
    };
    let why = if restarts > 0 { format!("{why} · {restarts}×") } else { why };
    let title = format!("pod/{}", row.id().name);
    Trouble { title, why, weight: restarts, ..trouble(rows, row) }
}

/// `2/3 ready`; a Job's status.
fn how_far(row: Listed) -> Option<String> {
    let (columns, cell) = (row.list().columns(), |at: usize| row.row().cell(at));
    let ready = columns.ready.map(cell);
    if let Some(ready) = ready.filter(|it| health::of(it.text).is_some()) {
        return Some(format!("{} ready", ready.text));
    }
    if let Some((ready, desired)) = ready.zip(columns.desired.map(cell)) {
        return Some(format!("{}/{} ready", ready.whole()?, desired.whole()?));
    }
    let status = columns.status.map(cell)?.text;
    (!status.is_empty()).then(|| status.to_owned())
}

/// `Deployments`: `deployment`.
fn singular(title: &str) -> String {
    title.strip_suffix('s').unwrap_or(title).to_lowercase()
}
