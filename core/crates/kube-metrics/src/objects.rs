//! The numbers that a cluster's objects say of themselves, beside what they use: how many
//! replicas there are, what a node's pods ask for, which workload a pod belongs to.
//!
//! Of each object only these are read, and nothing of the rest is kept: a pod's object has
//! its environment in it.

use std::collections::BTreeMap;

use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::row::{Keep, RowId};
use overterm_kube_rows::table::{Malformed, Reader};
use overterm_kube_rows::time;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;

use crate::loose;
use crate::quantity;
use crate::restarts::Pods;
use crate::samples::Resources;
use crate::usage::Usage;

/// Numbers by what they are of, in the order in which they are shown.
pub type Numbers = Vec<(String, f64)>;

#[derive(Deserialize)]
struct Object<S, T> {
    #[serde(default = "nothing", deserialize_with = "loose::field")]
    metadata: Option<Metadata>,
    #[serde(
        default = "nothing",
        deserialize_with = "loose::field",
        bound(deserialize = "S: DeserializeOwned")
    )]
    spec: Option<S>,
    #[serde(
        default = "nothing",
        deserialize_with = "loose::field",
        bound(deserialize = "T: DeserializeOwned")
    )]
    status: Option<T>,
}

fn nothing<T>() -> Option<T> {
    None
}

#[derive(Default, Deserialize)]
struct Metadata {
    #[serde(default, deserialize_with = "loose::field")]
    name: Option<String>,
    #[serde(default, deserialize_with = "loose::field")]
    namespace: Option<String>,
    #[serde(default, rename = "continue", deserialize_with = "loose::field")]
    next: Option<String>,
}

#[derive(Deserialize)]
struct List<T> {
    #[serde(default = "nothing", deserialize_with = "loose::field")]
    metadata: Option<Metadata>,
    #[serde(
        default = "Vec::new",
        deserialize_with = "loose::list",
        bound(deserialize = "T: DeserializeOwned")
    )]
    items: Vec<T>,
}

impl<T> List<T> {
    fn next(&mut self) -> Option<String> {
        self.metadata.take()?.next.filter(|next| !next.is_empty())
    }
}

// A workload's replicas.

#[derive(Default, Deserialize)]
struct WorkloadSpec {
    #[serde(default, deserialize_with = "loose::field")]
    replicas: Option<i64>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct WorkloadStatus {
    #[serde(deserialize_with = "loose::field")]
    available_replicas: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    unavailable_replicas: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    desired_number_scheduled: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    number_available: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    number_unavailable: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    active: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    succeeded: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    failed: Option<i64>,
}

/// How many replicas a workload of `kind` wants, has and lacks; of a Job, how its pods went.
pub fn replicas(answer: &[u8], kind: &str) -> Result<Numbers, Malformed> {
    let object: Object<WorkloadSpec, WorkloadStatus> = serde_json::from_slice(answer)?;
    let status = object.status.unwrap_or_default();
    let count = |count: Option<i64>| count.unwrap_or(0) as f64;
    let numbers = match kind {
        "Job" => [
            ("active", count(status.active)),
            ("succeeded", count(status.succeeded)),
            ("failed", count(status.failed)),
        ],
        "DaemonSet" => [
            ("desired", count(status.desired_number_scheduled)),
            ("available", count(status.number_available)),
            ("unavailable", count(status.number_unavailable)),
        ],
        _ => {
            let desired = object.spec.and_then(|spec| spec.replicas).unwrap_or(1) as f64;
            let available = count(status.available_replicas);
            let lacks = status.unavailable_replicas.map(|count| count as f64);
            let lacks = lacks.unwrap_or_else(|| (desired - available).max(0.0));
            [("desired", desired), ("available", available), ("unavailable", lacks)]
        }
    };
    Ok(numbers.map(|(what, count)| (what.to_owned(), count)).into())
}

// An autoscaler.

/// What an autoscaler goes by, and where it is.
#[derive(Clone, Debug, PartialEq)]
pub struct Scaler {
    pub current: i64,
    pub desired: i64,
    pub least: i64,
    pub most: i64,
    /// It would have more or fewer, and may not.
    pub is_limited: bool,
    pub metrics: Vec<Metric>,
}

/// One thing it goes by.
#[derive(Clone, Debug, PartialEq)]
pub struct Metric {
    pub name: String,
    /// As they are written: `45%`, `250m`, `1200`.
    pub current: Option<String>,
    pub target: Option<String>,
    pub unit: Unit,
}

/// What a number counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    Share,
    Cores,
    Bytes,
    Count,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ScalerSpec {
    #[serde(deserialize_with = "loose::field")]
    min_replicas: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    max_replicas: Option<i64>,
    #[serde(deserialize_with = "loose::list")]
    metrics: Vec<Goal>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct ScalerStatus {
    #[serde(deserialize_with = "loose::field")]
    current_replicas: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    desired_replicas: Option<i64>,
    #[serde(deserialize_with = "loose::list")]
    current_metrics: Vec<Goal>,
    #[serde(deserialize_with = "loose::list")]
    conditions: Vec<Condition>,
}

#[derive(Deserialize)]
struct Condition {
    #[serde(rename = "type")]
    kind: String,
    status: String,
}

/// A metric's goal, or where it is: under a key that says of what kind it is.
#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Goal {
    #[serde(deserialize_with = "loose::field")]
    resource: Option<GoalOf>,
    #[serde(deserialize_with = "loose::field")]
    container_resource: Option<GoalOf>,
    #[serde(deserialize_with = "loose::field")]
    pods: Option<GoalOf>,
    #[serde(deserialize_with = "loose::field")]
    object: Option<GoalOf>,
    #[serde(deserialize_with = "loose::field")]
    external: Option<GoalOf>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct GoalOf {
    #[serde(deserialize_with = "loose::field")]
    name: Option<String>,
    #[serde(deserialize_with = "loose::field")]
    metric: Option<Metadata>,
    #[serde(alias = "current", deserialize_with = "loose::field")]
    target: Option<Value>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Value {
    #[serde(deserialize_with = "loose::field")]
    average_utilization: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    average_value: Option<String>,
    #[serde(deserialize_with = "loose::field")]
    value: Option<String>,
}

impl Goal {
    /// What it is of, and what is written.
    fn said(self) -> Option<(String, Option<String>)> {
        let of = self.resource.or(self.container_resource);
        let of = of.or(self.pods).or(self.object).or(self.external)?;
        let name = of.name.or_else(|| of.metric?.name)?;
        let written = of.target.and_then(|value| match value.average_utilization {
            Some(percent) => Some(format!("{percent}%")),
            None => value.average_value.or(value.value),
        });
        Some((name, written))
    }
}

/// How an autoscaler stands (`autoscaling/v2`).
pub fn scaler(answer: &[u8]) -> Result<Scaler, Malformed> {
    let object: Object<ScalerSpec, ScalerStatus> = serde_json::from_slice(answer)?;
    let (spec, status) = (object.spec.unwrap_or_default(), object.status.unwrap_or_default());
    let current: Vec<_> = status.current_metrics.into_iter().filter_map(Goal::said).collect();
    let metric = |(name, target): (String, Option<String>)| {
        let current = current.iter().find(|(of, _)| *of == name).and_then(|(_, at)| at.clone());
        let is_share = target.as_ref().or(current.as_ref()).is_some_and(|it| it.ends_with('%'));
        let unit = match &*name {
            _ if is_share => Unit::Share,
            "cpu" => Unit::Cores,
            "memory" => Unit::Bytes,
            _ => Unit::Count,
        };
        Metric { name, current, target, unit }
    };
    let is_limited =
        |condition: &Condition| condition.kind == "ScalingLimited" && condition.status == "True";
    Ok(Scaler {
        current: status.current_replicas.unwrap_or(0),
        desired: status.desired_replicas.unwrap_or(0),
        least: spec.min_replicas.unwrap_or(1),
        most: spec.max_replicas.unwrap_or(0),
        is_limited: status.conditions.iter().any(is_limited),
        metrics: spec.metrics.into_iter().filter_map(Goal::said).map(metric).collect(),
    })
}

impl Scaler {
    /// What there is of it to be drawn over time.
    pub fn numbers(&self) -> Numbers {
        let limited = if self.is_limited { 1.0 } else { 0.0 };
        let mut numbers: Numbers = [
            ("current", self.current as f64),
            ("desired", self.desired as f64),
            ("least", self.least as f64),
            ("most", self.most as f64),
            ("limited", limited),
        ]
        .map(|(what, count)| (what.to_owned(), count))
        .into();
        for metric in &self.metrics {
            for (what, written) in [("is", &metric.current), ("goal", &metric.target)] {
                let number = written.as_deref().and_then(read);
                numbers.extend(number.map(|number| (format!("{} {what}", metric.name), number)));
            }
        }
        numbers
    }
}

/// `45%` as a share, and any quantity.
fn read(written: &str) -> Option<f64> {
    match written.strip_suffix('%') {
        Some(percent) => quantity::read(percent).map(|percent| percent / 100.0),
        None => quantity::read(written),
    }
}

// A workload's pods, before there are any.

/// What each pod of a workload is to be, and how many there are now.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Template {
    pub containers: Vec<Container>,
    pub replicas: i64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct TemplateSpec {
    #[serde(deserialize_with = "loose::field")]
    template: Option<TemplateOf>,
}

#[derive(Deserialize)]
struct TemplateOf {
    #[serde(default, deserialize_with = "loose::field")]
    spec: Option<PodSpec>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct RunningStatus {
    #[serde(deserialize_with = "loose::field")]
    replicas: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    current_number_scheduled: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    active: Option<i64>,
}

/// The pods that a workload of `kind` makes.
pub fn template(answer: &[u8], kind: &str) -> Result<Template, Malformed> {
    let object: Object<TemplateSpec, RunningStatus> = serde_json::from_slice(answer)?;
    let status = object.status.unwrap_or_default();
    let replicas = match kind {
        "Job" => status.active,
        "DaemonSet" => status.current_number_scheduled,
        _ => status.replicas,
    };
    let spec = object.spec.and_then(|spec| spec.template?.spec);
    let pod = &mut PodObject { metadata: None, spec, status: None };
    Ok(Template { containers: pod.containers(), replicas: replicas.unwrap_or(0) })
}

// A pod's containers.

/// A container that runs for as long as its pod does, as the pod's object says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Container {
    pub name: String,
    pub asks: Share,
    pub may: Share,
    pub restarts: i64,
    /// How it ended the last time.
    pub ended: Option<Ended>,
}

/// CPU in cores and memory in bytes, each where it is said.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Share {
    pub cpu: Option<f64>,
    pub memory: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ended {
    pub reason: String,
    pub code: Option<i64>,
    pub at: Option<i64>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PodSpec {
    #[serde(deserialize_with = "loose::list")]
    containers: Vec<SpecOf>,
    #[serde(deserialize_with = "loose::list")]
    init_containers: Vec<SpecOf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct SpecOf {
    name: String,
    #[serde(default, deserialize_with = "loose::field")]
    restart_policy: Option<String>,
    #[serde(default, deserialize_with = "loose::field")]
    resources: Option<Asks>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Asks {
    #[serde(deserialize_with = "loose::field")]
    requests: Option<Resources>,
    #[serde(deserialize_with = "loose::field")]
    limits: Option<Resources>,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct PodStatus {
    #[serde(deserialize_with = "loose::field")]
    phase: Option<String>,
    #[serde(deserialize_with = "loose::list")]
    container_statuses: Vec<StatusOf>,
    #[serde(deserialize_with = "loose::list")]
    init_container_statuses: Vec<StatusOf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct StatusOf {
    name: String,
    #[serde(default, deserialize_with = "loose::field")]
    restart_count: Option<i64>,
    #[serde(default, deserialize_with = "loose::field")]
    last_state: Option<LastState>,
}

#[derive(Deserialize)]
struct LastState {
    terminated: Terminated,
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Terminated {
    #[serde(deserialize_with = "loose::field")]
    reason: Option<String>,
    #[serde(deserialize_with = "loose::field")]
    exit_code: Option<i64>,
    #[serde(deserialize_with = "loose::field")]
    finished_at: Option<String>,
}

impl Resources {
    fn share(self) -> Share {
        let of = |quantity: Option<crate::samples::Quantity>| quantity.and_then(|it| it.0);
        Share { cpu: of(self.cpu), memory: of(self.memory) }
    }
}

type PodObject = Object<PodSpec, PodStatus>;

impl PodObject {
    /// Those that run beside each other: the containers, and of the ones that begin before
    /// them the sidecars, which go on. metrics-server counts them, so what the pod uses is
    /// held against what all of them ask for.
    fn containers(&mut self) -> Vec<Container> {
        let spec = self.spec.take().unwrap_or_default();
        let status = self.status.get_or_insert_default();
        let mut statuses = std::mem::take(&mut status.container_statuses);
        statuses.append(&mut status.init_container_statuses);
        let goes_on = |of: &SpecOf| of.restart_policy.as_deref() == Some("Always");
        let sidecars = spec.init_containers.into_iter().filter(goes_on);
        let container = |of: SpecOf| {
            let status = statuses.iter_mut().find(|status| status.name == of.name);
            let (restarts, ended) = status.map_or((None, None), |status| {
                (status.restart_count, status.last_state.take().map(|last| last.terminated))
            });
            let asks = of.resources.unwrap_or_default();
            Container {
                name: of.name,
                asks: asks.requests.map(Resources::share).unwrap_or_default(),
                may: asks.limits.map(Resources::share).unwrap_or_default(),
                restarts: restarts.unwrap_or(0),
                ended: ended.map(|ended| Ended {
                    reason: ended.reason.unwrap_or_else(|| "Terminated".into()),
                    code: ended.exit_code,
                    at: ended.finished_at.as_deref().and_then(time::parse),
                }),
            }
        };
        spec.containers.into_iter().chain(sidecars).map(container).collect()
    }
}

/// A pod's containers, in its order.
pub fn containers(answer: &[u8]) -> Result<Vec<Container>, Malformed> {
    Ok(serde_json::from_slice::<PodObject>(answer)?.containers())
}

/// At most `most` pods, of a list or of one pod.
pub(crate) fn by_pod(answer: &[u8], most: usize) -> Result<Pods, Malformed> {
    let mut list: List<PodObject> = serde_json::from_slice(answer)?;
    let is_cut = list.next().is_some() || list.items.len() > most;
    if list.items.is_empty() {
        // A list has no name.
        list.items.push(serde_json::from_slice(answer)?);
    }
    let pod = |mut pod: PodObject| {
        let name = pod.metadata.take()?.name?;
        Some((name, pod.containers()))
    };
    let containers = list.items.into_iter().take(most).filter_map(pod).collect();
    Ok(Pods { containers, is_cut })
}

/// What is said of each of `containers` together; `None` where one of them says nothing, for
/// a part of the sum would look like all of it.
pub fn together(containers: &[Container], of: impl Fn(&Container) -> Option<f64>) -> Option<f64> {
    (!containers.is_empty()).then(|| containers.iter().map(of).sum()).flatten()
}

// What a node's pods ask for.

/// A pod on a node.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    pub id: RowId,
    pub asks: Usage,
    /// It has its place, whether it runs yet or not. One that is over has none.
    pub holds: bool,
}

/// How many pods of a node are asked for. A node has room for 110, on the largest for 250.
pub const PLACED: usize = 250;

/// Reads the pods of one node, and whether there are more than that.
pub fn placed(answer: &[u8]) -> Result<(Vec<Placed>, bool), Malformed> {
    let mut list: List<PodObject> = serde_json::from_slice(answer)?;
    let is_cut = list.next().is_some();
    let pod = |mut pod: PodObject| {
        let metadata = pod.metadata.take()?;
        let containers = pod.containers();
        let sum = |of: fn(&Share) -> Option<f64>| {
            containers.iter().filter_map(|container| of(&container.asks)).sum()
        };
        let phase = pod.status.take().and_then(|status| status.phase);
        Some(Placed {
            id: RowId::new(metadata.namespace.as_deref(), &metadata.name?),
            asks: Usage { cpu: sum(|asks| asks.cpu), memory: sum(|asks| asks.memory) },
            holds: matches!(phase.as_deref(), Some("Pending" | "Running")),
        })
    };
    Ok((list.items.into_iter().filter_map(pod).collect(), is_cut))
}

/// Those of `placed` that ask for the most.
pub fn largest(placed: &[Placed], count: usize) -> Vec<&Placed> {
    let mut held: Vec<_> = placed.iter().filter(|pod| pod.holds).collect();
    held.sort_by(|a, b| {
        let by = |pod: &Placed| (pod.asks.cpu, pod.asks.memory);
        by(b)
            .partial_cmp(&by(a))
            .unwrap_or(std::cmp::Ordering::Equal)
            .then(a.id.as_ref().cmp(&b.id.as_ref()))
    });
    held.truncate(count);
    held
}

// A node's own.

/// What each node has, and how much of that pods may take.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Room {
    pub allocatable: Option<Usage>,
    pub capacity: Option<Usage>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct NodeStatus {
    #[serde(deserialize_with = "loose::field")]
    allocatable: Option<Resources>,
    #[serde(deserialize_with = "loose::field")]
    capacity: Option<Resources>,
}

/// A page of a list, and where the next begins.
#[derive(Clone, Debug, PartialEq)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<String>,
}

/// Reads a page of the nodes, each with its name.
pub fn rooms(answer: &[u8]) -> Result<Page<(String, Room)>, Malformed> {
    let mut list: List<Object<(), NodeStatus>> = serde_json::from_slice(answer)?;
    let next = list.next();
    let room = |node: Object<(), NodeStatus>| {
        let status = node.status.unwrap_or_default();
        let of = |resources: Option<Resources>| resources.and_then(|it| it.usage());
        let room = Room { allocatable: of(status.allocatable), capacity: of(status.capacity) };
        Some((node.metadata?.name?, room))
    };
    Ok(Page { items: list.items.into_iter().filter_map(room).collect(), next })
}

/// A node as its object says it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Machine {
    pub room: Room,
    /// How many pods it takes.
    pub pods: Option<i64>,
    pub spells: Vec<Spell>,
}

/// Something that isn't as it should be with a node, now.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spell {
    /// `MemoryPressure`, `Cordoned`.
    pub title: &'static str,
    /// In milliseconds since 1970, where it is said.
    pub since: Option<i64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MachineSpec {
    #[serde(deserialize_with = "loose::field")]
    unschedulable: Option<bool>,
    #[serde(deserialize_with = "loose::list")]
    taints: Vec<Taint>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Taint {
    key: String,
    #[serde(default, deserialize_with = "loose::field")]
    time_added: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct MachineStatus {
    #[serde(deserialize_with = "loose::field")]
    allocatable: Option<Resources>,
    #[serde(deserialize_with = "loose::field")]
    capacity: Option<Resources>,
    #[serde(deserialize_with = "loose::list")]
    conditions: Vec<ConditionOf>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ConditionOf {
    #[serde(rename = "type")]
    kind: String,
    status: String,
    #[serde(default, deserialize_with = "loose::field")]
    last_transition_time: Option<String>,
}

/// Reads one node.
pub fn machine(answer: &[u8]) -> Result<Machine, Malformed> {
    let object: Object<MachineSpec, MachineStatus> = serde_json::from_slice(answer)?;
    let (spec, status) = (object.spec.unwrap_or_default(), object.status.unwrap_or_default());
    let since = |time: Option<&String>| time.and_then(|time| time::parse(time));
    let mut spells = Vec::new();
    for title in ["MemoryPressure", "DiskPressure", "PIDPressure"] {
        let is_it = |it: &&ConditionOf| it.kind == title && it.status == "True";
        if let Some(condition) = status.conditions.iter().find(is_it) {
            spells.push(Spell { title, since: since(condition.last_transition_time.as_ref()) });
        }
    }
    if spec.unschedulable == Some(true) {
        let is_it = |taint: &&Taint| taint.key == "node.kubernetes.io/unschedulable";
        let taint = spec.taints.iter().find(is_it);
        let since = since(taint.and_then(|taint| taint.time_added.as_ref()));
        spells.push(Spell { title: "Cordoned", since });
    }
    let pods = status.allocatable.as_ref().and_then(|room| room.pods.as_ref()?.0);
    let of = |resources: Option<Resources>| resources.and_then(|it| it.usage());
    let room = Room { allocatable: of(status.allocatable), capacity: of(status.capacity) };
    Ok(Machine { room, pods: pods.map(|pods| pods as i64), spells })
}

// A namespace's pods.

/// A pod of a namespace, by its row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Owned {
    pub name: String,
    /// `Deployment/web`; of a pod that nobody made, `Pod/web`.
    pub owner: String,
    pub phase: Phase,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Phase {
    Running,
    Pending,
    Succeeded,
    Failed,
    Unknown,
}

impl Phase {
    pub const ALL: [Self; 5] =
        [Self::Running, Self::Pending, Self::Succeeded, Self::Failed, Self::Unknown];

    /// As a row's Status has it, which says why and not which phase that is.
    fn of(status: &str) -> Self {
        match status {
            "Completed" | "Succeeded" => Self::Succeeded,
            "Error"
            | "Failed"
            | "Evicted"
            | "OOMKilled"
            | "DeadlineExceeded"
            | "ContainerStatusUnknown" => Self::Failed,
            "Unknown" => Self::Unknown,
            "Pending"
            | "ContainerCreating"
            | "PodInitializing"
            | "ErrImagePull"
            | "ImagePullBackOff"
            | "CreateContainerConfigError"
            | "CreateContainerError"
            | "InvalidImageName"
            | "SchedulingGated" => Self::Pending,
            status if status.starts_with("Init:") => Self::Pending,
            _ => Self::Running,
        }
    }
}

/// `Running`.
impl std::fmt::Display for Phase {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

/// How many of `pods` are in each phase, the empty ones too.
pub fn phases(pods: &[Owned]) -> Numbers {
    let mut counts: BTreeMap<_, usize> = Phase::ALL.map(|phase| (phase, 0)).into();
    for pod in pods {
        *counts.entry(pod.phase).or_default() += 1;
    }
    counts.into_iter().map(|(phase, count)| (phase.to_string(), count as f64)).collect()
}

#[derive(Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Made {
    #[serde(deserialize_with = "loose::list")]
    owner_references: Vec<Owner>,
    #[serde(deserialize_with = "loose::field")]
    labels: Option<TemplateHash>,
}

#[derive(Deserialize)]
struct Owner {
    kind: String,
    name: String,
    #[serde(default, deserialize_with = "loose::field")]
    controller: Option<bool>,
}

#[derive(Deserialize)]
struct TemplateHash {
    #[serde(rename = "pod-template-hash")]
    hash: String,
}

/// What a row of a pod keeps of its metadata: whose it is.
pub(crate) const KEEP: Keep = |metadata| vec![Some(owner(metadata))];

/// Empty for a pod that nobody made.
fn owner(metadata: &RawValue) -> String {
    let made: Made = serde_json::from_str(metadata.get()).unwrap_or_default();
    let is_controller = |owner: &&Owner| owner.controller == Some(true);
    let owners = &made.owner_references;
    let Some(owner) = owners.iter().find(is_controller).or(owners.first()) else {
        return String::new();
    };
    // A Deployment's ReplicaSets are named after it and their template.
    let of_deployment = made.labels.filter(|_| owner.kind == "ReplicaSet").and_then(|labels| {
        owner.name.strip_suffix(&*labels.hash)?.strip_suffix('-').map(str::to_owned)
    });
    match of_deployment {
        Some(deployment) => format!("Deployment/{deployment}"),
        None => format!("{}/{}", owner.kind, owner.name),
    }
}

/// Reads a page of a namespace's pods.
pub fn owned(answer: &[u8], namespace: &str) -> Result<Page<Owned>, Malformed> {
    let reader = Reader::new(&Kind::pods(), Some(namespace)).keeping(Some(KEEP));
    let table = reader.read(answer, None)?;
    let status = table.columns.find("Status");
    let pod = |row: &overterm_kube_rows::row::Row| {
        let name = row.name().to_owned();
        let owner = row.kept().next().flatten().filter(|owner| !owner.is_empty());
        let owner = owner.map_or_else(|| format!("Pod/{name}"), str::to_owned);
        let status = status.map_or("", |at| row.cell(at).text);
        Owned { owner, phase: Phase::of(status), name }
    };
    let next = table.next.filter(|next| !next.is_empty());
    Ok(Page { items: table.rows.iter().map(pod).collect(), next })
}

/// Whose pod it is by its name alone, for as long as no row says it: `api-7d9f8c6b5-x2x4z` is
/// `Deployment/api`. Of `api-x2x4z` the name doesn't say whether a DaemonSet or a Job made it.
pub fn guessed(pod: &str) -> String {
    // The letters and digits that Kubernetes makes names of: no vowel, so no word.
    let is_made =
        |part: &str| part.bytes().all(|byte| b"bcdfghjklmnpqrstvwxz2456789".contains(&byte));
    let Some((before, last)) = pod.rsplit_once('-') else { return format!("Pod/{pod}") };
    if last.len() == 5 && is_made(last) {
        return match before.rsplit_once('-') {
            Some((name, hash)) if (1..=10).contains(&hash.len()) && is_made(hash) => {
                format!("Deployment/{name}")
            }
            _ => before.into(),
        };
    }
    match !last.is_empty() && last.bytes().all(|byte| byte.is_ascii_digit()) {
        true => format!("StatefulSet/{before}"),
        false => format!("Pod/{pod}"),
    }
}

// What a namespace may have.

/// The tightest of a namespace's quotas for what its pods ask for.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Quota {
    pub cpu: Option<Held>,
    pub memory: Option<Held>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Held {
    pub may: f64,
    pub has: Option<f64>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct QuotaStatus {
    #[serde(deserialize_with = "loose::field")]
    hard: Option<BTreeMap<String, String>>,
    #[serde(deserialize_with = "loose::field")]
    used: Option<BTreeMap<String, String>>,
}

pub fn quota(answer: &[u8]) -> Result<Quota, Malformed> {
    let list: List<Object<QuotaStatus, QuotaStatus>> = serde_json::from_slice(answer)?;
    let mut quota = Quota::default();
    for object in list.items {
        let status = object.status.unwrap_or_default();
        // One that was made just now has no status yet.
        let hard = status.hard.or_else(|| object.spec?.hard).unwrap_or_default();
        let used = status.used.unwrap_or_default();
        let of = |resource: &str| {
            let of = |all: &BTreeMap<String, String>| {
                let written = all.get(&format!("requests.{resource}")).or(all.get(resource))?;
                quantity::read(written)
            };
            Some(Held { may: of(&hard)?, has: of(&used) })
        };
        for (known, held) in [(&mut quota.cpu, of("cpu")), (&mut quota.memory, of("memory"))] {
            let is_tighter = |held: &Held| known.is_none_or(|known| held.may < known.may);
            if let Some(held) = held.filter(is_tighter) {
                *known = Some(held);
            }
        }
    }
    Ok(quota)
}

#[cfg(test)]
mod tests;
