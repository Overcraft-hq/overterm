//! A pod's CPU and memory, changed while it runs (`pods/resize`, Kubernetes 1.33 and later).
//!
//! Only what is asked for and allowed of its regular containers, for that is all that is taken
//! there. A value is changed and never taken away, and the pod's class of service has to stay
//! what it is: the server refuses both, and it is said before anything is asked.

use overterm_kube_gitops::tracking::Identity;
use overterm_kube_metrics::quantity::read as quantity;
use overterm_masking as masking;
use serde_json::value::RawValue;
use serde_json::{Map, Value, json};

use super::apply::{deployed_by, deployers};
use super::{Asked, MANAGED, Request};

/// Behind a pod's path.
pub(crate) const RESIZE: &str = "/resize";

pub const NOT_RESIZED: &str = "This cluster doesn't serve in-place resize (pods/resize, \
                               Kubernetes 1.33 and later): change the template of what makes the \
                               pod, or delete the pod to have it made again.";

/// One of the four numbers of a container.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    CpuRequest,
    CpuLimit,
    MemoryRequest,
    MemoryLimit,
}

impl Field {
    pub const ALL: [Self; 4] =
        [Self::CpuRequest, Self::CpuLimit, Self::MemoryRequest, Self::MemoryLimit];

    fn resource(self) -> &'static str {
        match self {
            Self::CpuRequest | Self::CpuLimit => "cpu",
            Self::MemoryRequest | Self::MemoryLimit => "memory",
        }
    }

    fn group(self) -> &'static str {
        match self {
            Self::CpuRequest | Self::MemoryRequest => "requests",
            Self::CpuLimit | Self::MemoryLimit => "limits",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::CpuRequest => "CPU request",
            Self::CpuLimit => "CPU limit",
            Self::MemoryRequest => "memory request",
            Self::MemoryLimit => "memory limit",
        }
    }
}

/// Which request goes with which limit.
const PAIRS: [(Field, Field); 2] =
    [(Field::CpuRequest, Field::CpuLimit), (Field::MemoryRequest, Field::MemoryLimit)];

/// What is typed for a container, in the order of [`Field::ALL`].
pub type Typed = [String; 4];

/// A container's numbers, as its pod has them written.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Size {
    pub container: String,
    has: [Option<String>; 4],
    /// Whether it restarts for another CPU, and for another memory.
    restarts: [bool; 2],
}

impl Size {
    pub fn get(&self, of: Field) -> Option<&str> {
        self.has[of as usize].as_deref()
    }

    fn number(&self, of: Field) -> Option<f64> {
        self.get(of).and_then(quantity)
    }

    fn read(container: &Value) -> Option<Self> {
        let policy = container["resizePolicy"].as_array();
        let restarts = |name: &str| {
            policy
                .into_iter()
                .flatten()
                .any(|it| it["resourceName"] == name && it["restartPolicy"] == "RestartContainer")
        };
        Some(Self {
            container: container["name"].as_str()?.to_owned(),
            has: Field::ALL.map(|of| match &container["resources"][of.group()][of.resource()] {
                Value::String(it) => Some(it.clone()),
                Value::Number(it) => Some(it.to_string()),
                _ => None,
            }),
            restarts: [restarts("cpu"), restarts("memory")],
        })
    }
}

/// Those of a pod, read once: of which pod, and at which of its versions.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    pub(super) uid: String,
    pub(super) version: String,
    pub containers: Vec<Size>,
    /// Its init containers: they stay, and count towards its class.
    others: Vec<Size>,
}

/// What is suggested for a container, as a manifest has it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Suggested {
    pub container: String,
    pub cpu: Option<String>,
    pub memory: Option<String>,
}

/// One number that becomes another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resized {
    container: String,
    field: Field,
    from: Option<String>,
    to: String,
}

impl std::fmt::Display for Resized {
    /// `app: CPU request 100m → 250m`.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let from = self.from.as_deref().unwrap_or("none");
        write!(f, "{}: {} {from} → {}", self.container, self.field.title(), self.to)
    }
}

/// A pod's class of service: what is stopped first where a node runs out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Class {
    Guaranteed,
    Burstable,
    BestEffort,
}

fn is_same(one: f64, other: f64) -> bool {
    (one - other).abs() <= one.abs().max(other.abs()) * 1e-9
}

impl Class {
    /// By Kubernetes' own rules: a request that isn't there is its limit, and nought is none.
    fn of<'a>(all: impl Iterator<Item = &'a Size>) -> Self {
        let (mut asks, mut may) = ([0.0; 2], [0.0; 2]);
        let mut is_guaranteed = true;
        for size in all {
            for (at, (request, limit)) in PAIRS.into_iter().enumerate() {
                let limit = size.number(limit);
                let request = size.number(request).or(limit);
                asks[at] += request.unwrap_or(0.0).max(0.0);
                may[at] += limit.unwrap_or(0.0).max(0.0);
                is_guaranteed &= limit.is_some_and(|it| it > 0.0);
            }
        }
        if asks.iter().chain(&may).all(|it| *it == 0.0) {
            return Self::BestEffort;
        }
        let is_even = asks.iter().zip(&may).all(|(ask, may)| is_same(*ask, *may));
        if is_guaranteed && is_even { Self::Guaranteed } else { Self::Burstable }
    }

    /// Why it can't become `then` while it runs.
    fn stays(self, then: Self) -> Option<&'static str> {
        match (self, then) {
            _ if self == then => None,
            (Self::Guaranteed, _) => Some(
                "The pod is Guaranteed, each request its limit: change the two together, for its \
                 QoS class can't change in place.",
            ),
            (Self::BestEffort, _) => Some(
                "The pod is BestEffort, without a request or a limit: none can be given in \
                 place, for its QoS class can't change.",
            ),
            (Self::Burstable, _) => Some(
                "Every request would be its limit, and the pod Guaranteed: its QoS class \
                 (Burstable) can't change in place.",
            ),
        }
    }
}

/// Why a number is in the unit of something else.
fn wrong_unit(of: Field, text: &str) -> Option<String> {
    let last = text.chars().last()?;
    match of.resource() {
        "cpu" if last == 'i' => {
            Some("CPU is in cores or millicores (500m, 2), not in bytes.".into())
        }
        "cpu" if "kMGTPE".contains(last) => Some(format!(
            "CPU is in cores or millicores (500m, 2), and {text} would be {} of cores.",
            if last == 'k' { "thousands" } else { "millions or more" }
        )),
        "memory" if matches!(last, 'm' | 'u' | 'n') => Some(format!(
            "{text} would be a part of a byte: memory is in bytes (512Mi, 2Gi, 512M)."
        )),
        _ => None,
    }
}

impl Sizes {
    /// Of a pod's spec.
    pub(super) fn read(uid: &str, version: &str, spec: &RawValue) -> Option<Self> {
        let spec: Value = serde_json::from_str(spec.get()).ok()?;
        let of = |name: &str| -> Vec<Size> {
            spec[name].as_array().into_iter().flatten().filter_map(Size::read).collect()
        };
        let (containers, others) = (of("containers"), of("initContainers"));
        let is_any = !containers.is_empty();
        is_any.then(|| Self { uid: uid.into(), version: version.into(), containers, others })
    }

    /// Whether they are the same numbers of the same pod, at whatever version.
    pub(crate) fn is_as(&self, other: &Self) -> bool {
        (&self.uid, &self.containers, &self.others)
            == (&other.uid, &other.containers, &other.others)
    }

    /// As they are, for the fields.
    pub fn typed(&self) -> Vec<Typed> {
        let of = |it: &Size| it.has.clone().map(Option::unwrap_or_default);
        self.containers.iter().map(of).collect()
    }

    /// The same with what is suggested over it. A CPU limit isn't suggested, and follows its
    /// request only where the two were one.
    pub fn with(&self, suggested: &[Suggested]) -> Vec<Typed> {
        let mut typed = self.typed();
        for (size, typed) in self.containers.iter().zip(&mut typed) {
            let Some(of) = suggested.iter().find(|it| it.container == size.container) else {
                continue;
            };
            let mut set = |field: Field, to: &String| typed[field as usize].clone_from(to);
            if let Some(cpu) = &of.cpu {
                let was = size.number(Field::CpuRequest).zip(size.number(Field::CpuLimit));
                set(Field::CpuRequest, cpu);
                if was.is_some_and(|(request, limit)| is_same(request, limit)) {
                    set(Field::CpuLimit, cpu);
                }
            }
            if let Some(memory) = &of.memory {
                set(Field::MemoryRequest, memory);
                set(Field::MemoryLimit, memory);
            }
        }
        typed
    }

    /// What changes by what is typed, or why that can't be.
    pub fn plan(&self, typed: &[Typed]) -> Result<Vec<Resized>, String> {
        let (mut changes, mut then) = (Vec::new(), Vec::new());
        for (now, typed) in self.containers.iter().zip(typed) {
            let mut after = now.clone();
            for field in Field::ALL {
                let (text, was) = (typed[field as usize].trim(), now.get(field));
                let what = format!("{}'s {}", now.container, field.title());
                if text.is_empty() {
                    match was {
                        Some(was) => {
                            return Err(format!("{what} ({was}) can't be taken away in place."));
                        }
                        None => continue,
                    }
                }
                if let Some(why) = wrong_unit(field, text) {
                    return Err(format!("{what}: {why}"));
                }
                let Some(value) = quantity(text).filter(|it| *it > 0.0) else {
                    return Err(format!("{what}: {text} is no quantity (250m, 1, 512Mi, 2Gi)."));
                };
                if now.number(field).is_some_and(|it| is_same(it, value)) {
                    continue;
                }
                after.has[field as usize] = Some(text.to_owned());
                changes.push(Resized {
                    container: now.container.clone(),
                    field,
                    from: was.map(ToOwned::to_owned),
                    to: text.to_owned(),
                });
            }
            for (request, limit) in PAIRS {
                let of = after.number(request).zip(after.number(limit));
                if of.is_some_and(|(asks, may)| asks > may && !is_same(asks, may)) {
                    let (asks, may) = (after.get(request), after.get(limit));
                    return Err(format!(
                        "{}'s {} ({}) is over its limit ({}).",
                        now.container,
                        request.title(),
                        asks.unwrap_or_default(),
                        may.unwrap_or_default()
                    ));
                }
            }
            then.push(after);
        }
        let class = |of: &[Size]| Class::of(of.iter().chain(&self.others));
        if let Some(why) = class(&self.containers).stays(class(&then)) {
            return Err(why.into());
        }
        if changes.is_empty() { Err("Nothing is changed by it.".into()) } else { Ok(changes) }
    }

    /// Whether each of them is there.
    fn has(&self, all: &[Resized]) -> bool {
        all.iter().all(|it| {
            let size = self.containers.iter().find(|of| of.container == it.container);
            let now = size.and_then(|of| of.number(it.field));
            now.zip(quantity(&it.to)).is_some_and(|(now, to)| is_same(now, to))
        })
    }

    /// What a person is told of the containers before they answer.
    pub(crate) fn tells(&self, all: &[Resized]) -> Vec<String> {
        let mut said = Vec::new();
        for size in &self.containers {
            let name = &size.container;
            let of = |resource: &str| {
                let is_it =
                    |it: &&Resized| it.container == *name && it.field.resource() == resource;
                all.iter().any(|it| is_it(&it))
            };
            for (resource, title, restarts) in
                [("cpu", "CPU", size.restarts[0]), ("memory", "memory", size.restarts[1])]
            {
                if restarts && of(resource) {
                    said.push(format!(
                        "{name} restarts: its resizePolicy says so for another {title}."
                    ));
                }
            }
            let lowers = |it: &Resized| {
                let was = it.from.as_deref().and_then(quantity);
                it.container == *name
                    && it.field == Field::MemoryLimit
                    && quantity(&it.to).zip(was).is_some_and(|(to, was)| to < was)
            };
            if !size.restarts[1] && all.iter().any(lowers) {
                said.push(format!(
                    "{name}'s memory limit goes down without a restart: Kubernetes 1.33 refuses \
                     that, and a later one waits until it uses less than that."
                ));
            }
        }
        if !said.iter().any(|it| it.contains(" restarts: ")) {
            said.insert(0, "No container restarts for it, by their resizePolicy.".into());
        }
        said
    }
}

/// Which object a pod's `metadata` says makes it: kind, name, and where that is read, if it is
/// one of Kubernetes' own.
pub(crate) fn maker(metadata: &Value) -> Option<(String, String, Option<&'static str>)> {
    let owners = metadata["ownerReferences"].as_array().into_iter().flatten();
    let owner = owners.into_iter().find(|it| it["controller"] == true)?;
    let (kind, name) = (owner["kind"].as_str()?, owner["name"].as_str()?);
    let resource = match (owner["apiVersion"].as_str()?, kind) {
        ("apps/v1", "ReplicaSet") => Some("replicasets"),
        ("apps/v1", "Deployment") => Some("deployments"),
        ("apps/v1", "StatefulSet") => Some("statefulsets"),
        ("apps/v1", "DaemonSet") => Some("daemonsets"),
        _ => None,
    };
    Some((kind.to_owned(), name.to_owned(), resource))
}

/// What becomes of the change: by whom the pod itself is deployed, by whom it was made, and
/// what sets its numbers of itself. `made`: its maker's kind and name, and the metadata of
/// that, where it could be read.
pub(crate) fn undone(
    pod: &Value,
    on: &Identity,
    made: Option<(&str, &str, Option<&Value>)>,
) -> Vec<String> {
    let mut said = Vec::new();
    match made {
        // What it was made by is deployed, and not the pod.
        Some((kind, name, metadata)) => {
            let by = metadata.and_then(|it| {
                let on = Identity { group: "apps", kind, namespace: on.namespace, name };
                deployed_by(it, &on)
            });
            let by = by.map(|by| format!(" {by} deploys it: change it there."));
            said.push(format!(
                "{kind} {} makes its pods by a template: it leaves this one as it is, and the \
                 next that it makes has the old values. To keep the change, make it in that \
                 template.{}",
                masking::excerpt(name, 253),
                by.unwrap_or_default()
            ));
        }
        None => said.extend(deployers(pod, on)),
    }
    if pod["annotations"]["vpaUpdates"].is_string() {
        said.push(
            "A VerticalPodAutoscaler gave the pod its values, and may set them again.".into(),
        );
    }
    said.push(
        "The kubelet does it when the node has room; until then the pod's PodResizePending \
         condition says why not."
            .into(),
    );
    said
}

impl Asked {
    /// The numbers that become others.
    pub fn resized(&self) -> &[Resized] {
        &self.resized
    }

    /// Only what changes, each container by its name, which is what they are merged by.
    fn containers(&self) -> Value {
        let mut all: Vec<(&str, Map<String, Value>)> = Vec::new();
        for it in &self.resized {
            let at = all.iter().position(|of| of.0 == it.container).unwrap_or_else(|| {
                all.push((&it.container, Map::new()));
                all.len() - 1
            });
            let group = all[at].1.entry(it.field.group()).or_insert_with(|| json!({}));
            group[it.field.resource()] = it.to.as_str().into();
        }
        let all = all.into_iter().map(|(name, of)| json!({ "name": name, "resources": of }));
        json!({ "containers": all.collect::<Vec<_>>() })
    }

    /// The patch as `kubectl` takes it.
    pub fn as_patch(&self) -> String {
        json!({ "spec": self.containers() }).to_string()
    }

    /// Of that pod, at the version that its numbers were read at last.
    pub(super) fn resize(&self, path: String) -> Request {
        let version = self.object.sizes.as_ref().map(|it| &*it.version);
        Request {
            method: overterm_net::Method::PATCH,
            path: path + RESIZE,
            query: MANAGED,
            content_type: "application/strategic-merge-patch+json",
            body: json!({
                "metadata": { "uid": self.object.uid, "resourceVersion": version },
                "spec": self.containers(),
            })
            .to_string()
            .into_bytes(),
        }
    }

    /// How it is `now`, where nobody said whether it was done.
    pub(super) fn sized_now(&self, now: &Sizes) -> &'static str {
        match &self.object.sizes {
            _ if now.has(&self.resized) => "Its spec has the new values now.",
            Some(was) if was.is_as(now) => "So far it is as it was.",
            _ => "It was changed since the question, by another.",
        }
    }
}

#[cfg(test)]
mod tests;
