//! What a call of `k8s_metrics` asks.

use std::collections::BTreeSet;
use std::fmt;

use overterm_bridge::{Call, ToolError};
use overterm_kube_charts::page::{Later, Page, topics};
use overterm_kube_prometheus::page::{Subject, Topic};
use overterm_kube_prometheus::reads::When;
use overterm_kube_prometheus::span::Range;
use overterm_kube_rows::discovery::Served;
use serde_json::Value;

use crate::place::{Place, is_name, name, needs, text};
use crate::reads::api;

const TOOL: &str = "k8s_metrics";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum About {
    Pod,
    Container,
    Workload,
    Namespace,
    Node,
    Claim,
    Scaler,
    Cluster,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Measure {
    Cpu,
    Memory,
    Throttling,
    Network,
    Restarts,
    Replicas,
    Volume,
    Storage,
}

impl Measure {
    const ALL: [(&str, Self); 8] = [
        ("cpu", Self::Cpu),
        ("memory", Self::Memory),
        ("throttling", Self::Throttling),
        ("network", Self::Network),
        ("restarts", Self::Restarts),
        ("replicas", Self::Replicas),
        ("volume", Self::Volume),
        ("fs", Self::Storage),
    ];

    fn topics(self) -> &'static [Topic] {
        use Topic::*;
        match self {
            Self::Cpu => &[Cpu, Revisions],
            Self::Memory => &[Memory, OutOfMemory],
            Self::Throttling => &[Throttling],
            Self::Network => &[Network, NodeNetwork],
            Self::Restarts => &[Restarts, OutOfMemory],
            Self::Replicas => &[Replicas, Scaler, ScalerMetrics, Pods, Phases],
            Self::Volume => &[],
            Self::Storage => &[Storage, Disks],
        }
    }

    /// Which one a chart is of, by its `id`.
    fn of(id: &str) -> Option<Self> {
        if id.starts_with("Node/") && id.contains("/disk/") {
            return Some(Self::Storage);
        }
        Some(match id.rsplit('/').next()? {
            "cpu" | "revisions" => Self::Cpu,
            "memory" => Self::Memory,
            "throttling" => Self::Throttling,
            "network" => Self::Network,
            "restarts" => Self::Restarts,
            "replicas" | "pods" | "phases" => Self::Replicas,
            "storage" => Self::Storage,
            "used" => Self::Volume,
            _ => return None,
        })
    }
}

/// The kinds of workloads: how each is named, its title, and where it is.
const WORKLOADS: [(&[&str], &str, &str, &str); 5] = [
    (&["deployment", "deployments", "deploy"], "Deployment", "apps", "deployments"),
    (&["statefulset", "statefulsets", "sts"], "StatefulSet", "apps", "statefulsets"),
    (&["daemonset", "daemonsets", "ds"], "DaemonSet", "apps", "daemonsets"),
    (&["replicaset", "replicasets", "rs"], "ReplicaSet", "apps", "replicasets"),
    (&["job", "jobs"], "Job", "batch", "jobs"),
];

/// One of [`WORKLOADS`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Of(usize);

impl Of {
    fn named(name: &str) -> Option<Self> {
        WORKLOADS.iter().position(|it| it.0.contains(&name)).map(Self)
    }

    pub fn title(self) -> &'static str {
        WORKLOADS[self.0].1
    }

    pub fn served(self) -> Served {
        let (_, title, group, plural) = WORKLOADS[self.0];
        api(group, "v1", plural, title, &title.to_lowercase())
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Question {
    pub about: About,
    pub namespace: Option<String>,
    /// Empty of the cluster.
    pub name: String,
    pub container: Option<String>,
    pub workload: Of,
    pub range: Range,
    pub measures: BTreeSet<Measure>,
    pub sizing: bool,
    /// A node's pods too, a line for each.
    pub top_pods: bool,
}

/// `container app of pod shop/api-1`.
impl fmt::Display for Question {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let place = self.namespace.as_ref().map(|it| format!("{it}/")).unwrap_or_default();
        let name = &self.name;
        match self.about {
            About::Pod => write!(f, "pod {place}{name}"),
            About::Container => {
                let container = self.container.as_deref().unwrap_or_default();
                write!(f, "container {container} of pod {place}{name}")
            }
            About::Workload => write!(f, "{} {place}{name}", self.workload.title()),
            About::Namespace => write!(f, "namespace {name}"),
            About::Node => write!(f, "node {name}"),
            About::Claim => write!(f, "claim {place}{name}"),
            About::Scaler => write!(f, "HPA {place}{name}"),
            About::Cluster => f.write_str("the cluster"),
        }
    }
}

fn wrong(why: impl Into<String>) -> ToolError {
    ToolError::arguments(why)
}

impl Question {
    pub fn of(call: &Call, place: &Place) -> Result<Self, ToolError> {
        let kind = text(call, "workload_kind").unwrap_or("deployment").to_lowercase();
        let mut workload = Of::named(&kind).ok_or_else(|| {
            wrong("“workload_kind” is deployment, statefulset, daemonset, replicaset or job.")
        })?;
        let mut about = match &*text(call, "kind").unwrap_or("pod").to_lowercase() {
            "pod" | "pods" | "po" => About::Pod,
            "container" | "containers" => About::Container,
            "workload" | "workloads" => About::Workload,
            "namespace" | "namespaces" | "ns" => About::Namespace,
            "node" | "nodes" | "no" => About::Node,
            "pvc" | "pvcs" | "persistentvolumeclaim" | "persistentvolumeclaims" | "claim" => {
                About::Claim
            }
            "hpa" | "hpas" | "horizontalpodautoscaler" | "horizontalpodautoscalers" => {
                About::Scaler
            }
            "cluster" => About::Cluster,
            named => {
                workload = Of::named(named).ok_or_else(|| {
                    wrong(
                        "“kind” is pod, container, workload, namespace, node, pvc, hpa or cluster \
                         (or a workload's: deployment, statefulset…).",
                    )
                })?;
                About::Workload
            }
        };
        let word = match about {
            About::Pod | About::Container => "pod",
            About::Workload => "workload",
            About::Node => "node",
            About::Claim => "pvc",
            About::Scaler => "hpa",
            About::Namespace | About::Cluster => "",
        };
        let (named, namespace) = match about {
            About::Cluster => (String::new(), None),
            About::Namespace => {
                let named = text(call, "name").or(place.namespace()).filter(|it| is_name(it));
                let named = named.ok_or_else(|| {
                    wrong("k8s_metrics of a namespace needs “name” (or one “namespace”).")
                })?;
                (named.to_owned(), Some(named.to_owned()))
            }
            _ => {
                let hint = format!("the {word}'s name, from k8s_get");
                let named = name(needs(call, TOOL, "name", &hint)?, "an object's")?.to_owned();
                let is_nodes = about == About::Node;
                let namespace = if is_nodes { None } else { Some(place.needs_namespace(TOOL)?) };
                (named, namespace.map(Into::into))
            }
        };
        let container = text(call, "container");
        if let Some(container) = container {
            name(container, "a container's")?;
            if !matches!(about, About::Pod | About::Container) {
                return Err(wrong("“container” is a pod's: kind pod or container."));
            }
            about = About::Container;
        } else if about == About::Container {
            let why = "k8s_metrics of a container needs “container” and its pod's “name”.";
            return Err(wrong(why));
        }
        let range = match text(call, "range").map(str::to_lowercase).as_deref() {
            None | Some("1h") => Range::Hour,
            Some("15m" | "live") => Range::Live,
            Some("6h") => Range::SixHours,
            Some("24h" | "1d") => Range::Day,
            Some("7d" | "1w") => Range::Week,
            Some(_) => return Err(wrong("“range” is 15m, 1h, 6h, 24h or 7d.")),
        };
        let sizing = call.flag("sizing");
        if sizing && !matches!(about, About::Pod | About::Container | About::Workload) {
            return Err(wrong("“sizing” is a container's or a workload's."));
        }
        let top_pods = call.flag("top_pods");
        if top_pods && about != About::Node {
            return Err(wrong("“top_pods” is a node's."));
        }
        let mut measures = measures(call)?;
        if measures.is_empty() {
            measures = usual(about);
        }
        let container = container.map(Into::into);
        let (name, range) = (named, range);
        Ok(Self { about, namespace, name, container, workload, range, measures, sizing, top_pods })
    }

    /// What a brief on a pod tells: its last hour.
    pub fn of_pod(namespace: &str, name: &str, container: Option<&str>) -> Self {
        Self {
            about: if container.is_some() { About::Container } else { About::Pod },
            namespace: Some(namespace.into()),
            name: name.into(),
            container: container.map(Into::into),
            workload: Of(0),
            range: Range::Hour,
            measures: [Measure::Cpu, Measure::Memory].into(),
            sizing: false,
            top_pods: false,
        }
    }

    pub fn range_said(&self) -> &'static str {
        match self.range {
            Range::Live => "15m",
            Range::Hour => "1h",
            Range::SixHours => "6h",
            Range::Day => "24h",
            Range::Week => "7d",
        }
    }

    /// Of the cluster and of a volume there is nothing shorter.
    pub fn at_least_1h(&self) -> Range {
        if self.range == Range::Live { Range::Hour } else { self.range }
    }

    pub fn is_short_of(&self, when: &When) -> bool {
        *when != When::Last(self.range)
    }

    /// Those of `subject`'s topics that are asked for.
    pub fn topics(&self, subject: &Subject) -> BTreeSet<Topic> {
        let mut has = topics(subject, false);
        let mut wanted: BTreeSet<_> =
            self.measures.iter().flat_map(|it| it.topics()).copied().collect();
        if self.about == About::Node {
            has.extend(Later::Machine.topics());
            has.extend(Later::LargestPods.topics());
            for (measure, topic) in
                [(Measure::Cpu, Topic::CpuOfPods), (Measure::Memory, Topic::MemoryOfPods)]
            {
                if self.top_pods && self.measures.contains(&measure) {
                    wanted.insert(topic);
                }
            }
        }
        wanted.intersection(&has).copied().collect()
    }

    /// Leaves the charts that were asked for: of a pod with one container, or of one of its
    /// containers, not those that say the same of the whole pod.
    pub fn keep(&self, page: &mut Page) {
        let is_pods = matches!(self.about, About::Pod | About::Container);
        let count = page.groups.iter().filter(|it| it.container.is_some()).count();
        let is_one = self.container.is_some() || count < 2;
        for group in &mut page.groups {
            let is_whole = is_pods && group.container.is_none();
            let is_other = self.container.is_some()
                && group.container.is_some()
                && group.container != self.container;
            group.panels.retain(|panel| {
                let measure = Measure::of(&panel.id);
                let is_usage = matches!(measure, Some(Measure::Cpu | Measure::Memory));
                let is_asked = measure.is_some_and(|it| self.measures.contains(&it));
                !is_other
                    && (is_asked || self.about == About::Scaler)
                    && !(is_whole && is_usage && is_one)
            });
            if is_other {
                group.notes.clear();
            }
        }
    }
}

fn usual(about: About) -> BTreeSet<Measure> {
    match about {
        About::Pod | About::Container | About::Workload => {
            [Measure::Cpu, Measure::Memory, Measure::Restarts].into()
        }
        About::Scaler => [Measure::Replicas].into(),
        About::Claim => [Measure::Volume].into(),
        About::Namespace | About::Node | About::Cluster => [Measure::Cpu, Measure::Memory].into(),
    }
}

/// A list, or as text with commas.
fn measures(call: &Call) -> Result<BTreeSet<Measure>, ToolError> {
    let named: Vec<&str> = match call.arguments().get("measures") {
        Some(Value::Array(all)) => all.iter().filter_map(Value::as_str).collect(),
        Some(Value::String(all)) => all.split(',').collect(),
        _ => Vec::new(),
    };
    let named = named.into_iter().map(|it| it.trim().to_lowercase()).filter(|it| !it.is_empty());
    let one = |it: String| {
        let found = Measure::ALL.iter().find(|(name, _)| *name == it);
        found.map(|it| it.1).ok_or_else(|| {
            let all = Measure::ALL.map(|it| it.0).join(", ");
            wrong(format!("“{it}” isn't a measure: {all}."))
        })
    };
    named.map(one).collect()
}
