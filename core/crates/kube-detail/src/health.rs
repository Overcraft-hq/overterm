//! What is wrong with an object by its own words, and by those of the objects it needs:
//! checks over what was read already, each a code and a sentence.
//!
//! - **A container is checked where it is written**: fifty pods of a Deployment are one
//!   finding, the Deployment's. A pod of something that these rules don't know has its own.
//! - **What needs another list is only said from one that was read whole.** A Service whose
//!   pods weren't all read selects who knows what.
//! - No Secret and no ConfigMap is ever asked for.

use overterm_kube_gitops::ladder::{Peers, State, Verdict};
use overterm_kube_gitops::object::Object as Deployed;
use overterm_kube_metrics::quantity;
use overterm_kube_rows::manifest;
use overterm_masking::excerpt;
use serde_json::Value;

use crate::object::{Link, ago, each, is_empty, map, plural, said, text, time, whole};
use crate::runs;
use crate::tree::Root;
use crate::tree::reads::{Reads, What};
use crate::tree::uses::{backends, has_port};

pub mod ignored;
pub mod report;
mod slim;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
}

/// In the order of their codes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Check {
    NoReadinessProbe,
    NoLivenessProbe,
    NoRequests,
    NoLimits,
    LatestImage,
    SelectsNoPod,
    MissingService,
    MissingPort,
    NoDisruption,
    AtMaximum,
    QuotaUsedUp,
    Restarted,
    Pending,
    RunsFailed,
    NotReady,
    SyncFailed,
    Drifted,
}

impl Check {
    pub const ALL: [Self; 17] = [
        Self::NoReadinessProbe,
        Self::NoLivenessProbe,
        Self::NoRequests,
        Self::NoLimits,
        Self::LatestImage,
        Self::SelectsNoPod,
        Self::MissingService,
        Self::MissingPort,
        Self::NoDisruption,
        Self::AtMaximum,
        Self::QuotaUsedUp,
        Self::Restarted,
        Self::Pending,
        Self::RunsFailed,
        Self::NotReady,
        Self::SyncFailed,
        Self::Drifted,
    ];

    fn known(self) -> (&'static str, Severity, &'static str) {
        use Severity::{Error, Warning};
        match self {
            Self::NoReadinessProbe => ("K101", Warning, "No readiness probe"),
            Self::NoLivenessProbe => ("K102", Warning, "No liveness probe"),
            Self::NoRequests => ("K103", Warning, "No resource requests"),
            Self::NoLimits => ("K104", Warning, "No resource limits"),
            Self::LatestImage => ("K105", Warning, "Image on :latest"),
            Self::SelectsNoPod => ("K201", Error, "Service selects no pod"),
            Self::MissingService => ("K301", Error, "Ingress to a missing Service"),
            Self::MissingPort => ("K302", Error, "Ingress to a missing port"),
            Self::NoDisruption => ("K401", Warning, "Budget allows no disruption"),
            Self::AtMaximum => ("K402", Warning, "Autoscaler at its maximum"),
            Self::QuotaUsedUp => ("K403", Error, "Quota exhausted"),
            Self::Restarted => ("K501", Error, "Restarted in the last hour"),
            Self::Pending => ("K502", Error, "Pending for over a minute"),
            Self::RunsFailed => ("K503", Error, "Its last runs failed"),
            Self::NotReady => ("K601", Error, "Not ready"),
            Self::SyncFailed => ("K602", Error, "Argo CD: failed"),
            Self::Drifted => ("K603", Warning, "Argo CD: drifted or stuck"),
        }
    }

    /// That of a code.
    pub fn of(code: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|it| it.code() == code)
    }

    /// `K101`.
    pub fn code(self) -> &'static str {
        self.known().0
    }

    pub fn severity(self) -> Severity {
        self.known().1
    }

    pub fn title(self) -> &'static str {
        self.known().2
    }

    /// What mends it where the object is written, for those that a manifest's edit mends.
    pub fn mended_by(self) -> Option<&'static str> {
        Some(match self {
            Self::NoReadinessProbe => {
                "Add a readinessProbe that fits what the container serves: a path, or a port \
                 that it listens on."
            }
            Self::NoLivenessProbe => {
                "Add a livenessProbe that is patient enough for a slow start not to be killed."
            }
            Self::NoRequests => {
                "Set resources.requests, processor and memory, from what it uses: don't guess \
                 wildly."
            }
            Self::NoLimits => "Set resources.limits, memory at least, above its requests.",
            Self::LatestImage => "Pin the image to a version's tag or a digest instead of :latest.",
            Self::MissingService => {
                "Point the backend at a Service that is there, or add the missing one, whichever \
                 the repository means."
            }
            Self::MissingPort => "Make the backend's port one that the Service has.",
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Finding {
    pub check: Check,
    pub about: Link,
    /// `container web has no readiness probe: it gets traffic before it is ready`.
    pub sentence: String,
    /// Flux itself says that it failed, and doesn't wait for another object.
    pub is_flux_failing: bool,
}

impl Finding {
    fn new(check: Check, about: &Link, sentence: impl Into<String>) -> Self {
        let (about, sentence) = (about.clone(), sentence.into());
        Self { check, about, sentence, is_flux_failing: false }
    }

    /// `deployment/web`.
    pub fn object(&self) -> String {
        format!("{}/{}", self.about.kind.to_lowercase(), self.about.name)
    }

    /// The worst first, then by code, then by object.
    fn sort(all: &mut Vec<Self>) {
        all.sort_by_cached_key(|it| {
            let namespace = it.about.namespace.clone();
            (it.check.severity(), it.check, namespace, it.object(), it.sentence.clone())
        });
        all.dedup();
    }
}

/// What an object is made by.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
struct Owner {
    group: String,
    kind: String,
    namespace: Option<String>,
    name: String,
}

impl Owner {
    fn controller(object: &Value) -> Option<Self> {
        let metadata = &object["metadata"];
        let owner = each(&metadata["ownerReferences"]).find(|it| it["controller"] == true)?;
        let version = owner["apiVersion"].as_str().unwrap_or("");
        Some(Self {
            group: version.split_once('/').map_or("", |it| it.0).into(),
            kind: text(&owner["kind"])?.into(),
            namespace: metadata["namespace"].as_str().map(Into::into),
            name: text(&owner["name"])?.into(),
        })
    }

    fn itself(link: &Link) -> Self {
        let Link { kind, namespace, name, .. } = link.clone();
        Self { group: link.group().into(), kind, namespace, name }
    }

    /// Whether its own checks are those of the containers of what it makes.
    fn covers(&self) -> bool {
        matches!(
            (&*self.group, &*self.kind),
            ("apps", "Deployment" | "ReplicaSet" | "StatefulSet" | "DaemonSet")
                | ("batch", "CronJob" | "Job")
        )
    }
}

/// What one object says of itself.
#[derive(Debug, Default)]
struct Looked {
    own: Vec<Finding>,
    /// Of its containers, which may be another's to answer for.
    containers: Vec<Finding>,
    owner: Option<Owner>,
}

/// The findings of one object, as its detail has them.
pub fn of(object: &Value, now: i64) -> Vec<Finding> {
    let Looked { mut own, containers, owner } = look(object, now);
    if !owner.is_some_and(|it| it.covers()) {
        own.extend(containers);
    }
    Finding::sort(&mut own);
    own
}

pub(crate) fn link(object: &Value) -> Link {
    let (metadata, of) = (&object["metadata"], |it: &Value| said(it));
    let namespace = metadata["namespace"].as_str();
    Link::new(&of(&object["apiVersion"]), &of(&object["kind"]), namespace, &of(&metadata["name"]))
}

fn look(object: &Value, now: i64) -> Looked {
    let about = &link(object);
    let (spec, status) = (&object["spec"], &object["status"]);
    let template = &spec["template"]["spec"];
    let mut it = Looked { owner: Owner::controller(object), ..Looked::default() };
    match (about.group(), &*about.kind) {
        ("", "Pod") => {
            // Of what ends by itself no probe is wanted.
            let runs_on = text(&spec["restartPolicy"]).is_none_or(|it| it == "Always");
            it.containers = containers(spec, about, runs_on);
            it.own.extend(restarts(status, about, now));
            it.own.extend(pending(object, about, now));
        }
        ("apps", "Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet") => {
            it.containers = containers(template, about, true);
        }
        ("batch", "Job") => it.containers = containers(template, about, false),
        ("batch", "CronJob") => {
            let template = &spec["jobTemplate"]["spec"]["template"]["spec"];
            it.containers = containers(template, about, false);
        }
        ("policy", "PodDisruptionBudget") => {
            let expected = whole(&status["expectedPods"]).filter(|it| *it > 0);
            if let (Some(0), Some(expected)) = (whole(&status["disruptionsAllowed"]), expected) {
                let healthy = whole(&status["currentHealthy"]);
                let healthy = healthy.map(|it| format!(", {it} of {expected} pods healthy"));
                let healthy = healthy.unwrap_or_default();
                it.own.push(Finding::new(
                    Check::NoDisruption,
                    about,
                    format!("allows no disruption{healthy}: a node can't be drained"),
                ));
            }
        }
        ("", "ResourceQuota") => it.own.extend(quota(object, about)),
        ("autoscaling", "HorizontalPodAutoscaler") => {
            let most = whole(&spec["maxReplicas"]).filter(|it| *it > 0);
            let now = whole(&status["currentReplicas"]);
            if let Some((most, now)) = most.zip(now).filter(|(most, now)| now >= most) {
                it.own.push(Finding::new(
                    Check::AtMaximum,
                    about,
                    format!("at its maximum: {now} of {most} replicas, it can't scale further"),
                ));
            }
        }
        ("argoproj.io", "Application") => it.own.extend(application(object, about, now)),
        _ => {}
    }
    it.own.extend(not_ready(object, about));
    it
}

/// What each container lacks, once a container.
fn containers(spec: &Value, about: &Link, runs_on: bool) -> Vec<Finding> {
    let mut found = Vec::new();
    for container in each(&spec["containers"]) {
        let name = text(&container["name"]).unwrap_or("?");
        let mut add = |check, says: &str| {
            found.push(Finding::new(check, about, format!("container {name} {says}")));
        };
        if runs_on && container["readinessProbe"].is_null() {
            add(
                Check::NoReadinessProbe,
                "has no readiness probe: it gets traffic before it is ready",
            );
        }
        if runs_on && container["livenessProbe"].is_null() {
            add(Check::NoLivenessProbe, "has no liveness probe: a hung process isn't restarted");
        }
        let resources = &container["resources"];
        if is_empty(&resources["requests"]) {
            add(Check::NoRequests, "requests no CPU or memory: the scheduler can't place it well");
        }
        if is_empty(&resources["limits"]) {
            add(Check::NoLimits, "has no limits: it can take its node's memory");
        }
        if let Some(image) = text(&container["image"]).filter(|it| is_latest(it)) {
            let says = format!("runs {image}: not a version, so a restart may run another");
            add(Check::LatestImage, &says);
        }
    }
    found
}

/// `nginx`, `nginx:latest`, `registry:5000/app`; not `app@sha256:…`.
fn is_latest(image: &str) -> bool {
    let last = image.rsplit('/').next().unwrap_or(image);
    !image.contains('@') && last.split_once(':').is_none_or(|(_, tag)| tag == "latest")
}

/// An hour.
const RECENT: i64 = 3_600_000;
/// Any pod is Pending for a moment.
const SOON: i64 = 60_000;

fn restarts(status: &Value, about: &Link, now: i64) -> Vec<Finding> {
    let all = [&status["initContainerStatuses"], &status["containerStatuses"]];
    let one = |it: &Value| {
        let count = whole(&it["restartCount"]).filter(|it| *it > 0)?;
        let ended = &it["lastState"]["terminated"];
        let when = time(&ended["finishedAt"]);
        let when = when.or_else(|| time(&it["state"]["running"]["startedAt"]));
        let when = when.filter(|at| now - at <= RECENT)?;
        let name = text(&it["name"]).unwrap_or("?");
        let why = text(&ended["reason"]).map(|it| format!(", last {it}")).unwrap_or_default();
        let (times, ago) = (plural(count.unsigned_abs() as usize, "time"), ago(when, now));
        let says = format!("container {name} restarted {times}{why}, the last {ago}");
        Some(Finding::new(Check::Restarted, about, says))
    };
    all.into_iter().flat_map(each).filter_map(one).collect()
}

fn pending(pod: &Value, about: &Link, now: i64) -> Option<Finding> {
    let status = &pod["status"];
    let since = time(&pod["metadata"]["creationTimestamp"])?;
    if status["phase"] != "Pending" || now - since <= SOON {
        return None;
    }
    let unplaced = each(&status["conditions"])
        .find(|it| it["type"] == "PodScheduled" && it["status"] == "False");
    let why = unplaced.and_then(|it| text(&it["message"]).or_else(|| text(&it["reason"])));
    let why = why.map(|it| format!(": {}", kept(it))).unwrap_or_default();
    let since = overterm_kube_rows::time::said((now - since) / 1_000);
    Some(Finding::new(Check::Pending, about, format!("Pending for {since}{why}")))
}

fn quota(object: &Value, about: &Link) -> Option<Finding> {
    let status = &object["status"];
    let hard = if status["hard"].is_object() { &status["hard"] } else { &object["spec"]["hard"] };
    let mut over: Vec<_> = map(hard)
        .filter_map(|(of, hard)| {
            let (hard, used) = (said(hard), said(&status["used"][of]));
            let most = quantity::read(&hard).filter(|it| *it > 0.0)?;
            (quantity::read(&used)? >= most).then(|| format!("{of} {used} of {hard}"))
        })
        .collect();
    over.sort_unstable();
    let over = over.join(", ");
    let says = format!("exhausted: {over} — what needs more is refused");
    (!over.is_empty()).then(|| Finding::new(Check::QuotaUsedUp, about, says))
}

/// By the same ladder as the GitOps section has it.
fn application(object: &Value, about: &Link, now: i64) -> Option<Finding> {
    let read = Deployed::read(&serde_json::to_vec(object).ok()?, now).ok()??;
    let Verdict { state, why, .. } = Verdict::of(&read, now, &Peers::of([]));
    let check = match state {
        State::Failed => Check::SyncFailed,
        State::Drift | State::Stuck => Check::Drifted,
        _ => return None,
    };
    Some(Finding::new(check, about, format!("{state}: {why}")))
}

/// The groups whose `Ready` is their kinds' own business: a pod's is its containers'.
fn is_built_in(group: &str) -> bool {
    const OWN: [&str; 14] = [
        "networking",
        "rbac.authorization",
        "storage",
        "discovery",
        "events",
        "apiextensions",
        "admissionregistration",
        "coordination",
        "node",
        "scheduling",
        "certificates",
        "flowcontrol.apiserver",
        "apiregistration",
        "metrics",
    ];
    matches!(group, "" | "apps" | "batch" | "policy" | "autoscaling" | "resource.k8s.io")
        || group.strip_suffix(".k8s.io").is_some_and(|it| OWN.contains(&it))
}

/// Of Flux, of cert-manager, of whatever says that it is or isn't `Ready`.
fn not_ready(object: &Value, about: &Link) -> Option<Finding> {
    let ready = each(&object["status"]["conditions"])
        .find(|it| it["type"] == "Ready" && it["status"] == "False");
    let why = ready.map(|it| {
        let message = text(&it["message"]).map(kept);
        let parts = [text(&it["reason"]).map(Into::into), message];
        parts.into_iter().flatten().collect::<Vec<String>>().join(" — ")
    });
    let after = |why: &str| if why.is_empty() { String::new() } else { format!(": {why}") };
    if let Some((generation, seen)) = behind(object, about.group()) {
        // What it says is about how it was before.
        let why = why.map(|it| format!("; its last Ready was False{}", after(&it)));
        let says = format!(
            "Flux hasn't looked at its latest change yet (generation {generation}, last looked at \
             {seen}){}",
            why.unwrap_or_default()
        );
        return Some(Finding::new(Check::NotReady, about, says));
    }
    let why = why.filter(|_| !is_built_in(about.group()))?;
    let says = format!("its Ready condition is False{}", after(&why));
    let reason = ready.and_then(|it| text(&it["reason"]));
    let is_blocked = matches!(reason, Some("DependencyNotReady" | "ArtifactFailed"));
    let is_flux_failing = about.group().ends_with(".toolkit.fluxcd.io") && !is_blocked;
    Some(Finding { is_flux_failing, ..Finding::new(Check::NotReady, about, says) })
}

/// The generation of a Flux object, and the older one that Flux last looked at. One that is
/// suspended is looked at by nobody, and -1 is one that never was.
fn behind(object: &Value, group: &str) -> Option<(i64, i64)> {
    if !group.ends_with(".toolkit.fluxcd.io") || object["spec"]["suspend"] == true {
        return None;
    }
    let seen = whole(&object["status"]["observedGeneration"]).filter(|it| *it >= 0)?;
    let generation = whole(&object["metadata"]["generation"])?;
    (seen < generation).then_some((generation, seen))
}

/// A message without the manifest that it may quote, nor a password, and with an end.
fn kept(message: &str) -> String {
    excerpt(&manifest::without(message), 500)
}

// What needs another object.

/// The labels that a Service picks its pods by, if it picks any.
fn picked(service: &Value) -> Option<&Value> {
    let spec = &service["spec"];
    let selector = &spec["selector"];
    (spec["type"] != "ExternalName" && !is_empty(selector)).then_some(selector)
}

fn selects_none(about: &Link, selector: &Value) -> Finding {
    let mut words: Vec<_> = map(selector).map(|(key, it)| format!("{key}={}", said(it))).collect();
    words.sort_unstable();
    let says = format!("selects no pod ({}): nothing answers it", words.join(","));
    Finding::new(Check::SelectsNoPod, about, says)
}

/// Each Service that isn't there, and each port that one hasn't, once.
fn unanswered<'a>(
    ingress: &Value,
    about: &Link,
    service: impl Fn(&str) -> Option<&'a Value>,
) -> Vec<Finding> {
    let mut found: Vec<Finding> = Vec::new();
    let mut said = Vec::new();
    for to in backends("Ingress", ingress) {
        let name = to.service.clone();
        let (check, port, what) = match (service(&name), to.port) {
            (None, _) => (Check::MissingService, None, "which isn't there".into()),
            (Some(service), Some(port)) if !has_port(service, &port) => {
                let what = format!("which has no port {port}");
                (Check::MissingPort, Some(port), what)
            }
            _ => continue,
        };
        let key = (name.clone(), port);
        if !said.contains(&key) {
            said.push(key);
            let says = format!("sends {} to Service {name}, {what}", to.words);
            found.push(Finding::new(check, about, says));
        }
    }
    found
}

/// How a CronJob's newest runs went.
pub(crate) fn failed_runs(about: &Link, runs: &[runs::Run]) -> Option<Finding> {
    let latest = runs.iter().find(|it| it.is_finished())?;
    let streak = runs::failed_in_a_row(runs);
    let runs::Outcome::Failed(why) = &latest.outcome else { return None };
    let why = if why.is_empty() { String::new() } else { format!(": {why}") };
    let name = &latest.name;
    let says = match streak {
        1 => format!("its last run, job/{name}, failed{why}"),
        _ => format!("its last {streak} runs failed; the latest, job/{name}{why}"),
    };
    Some(Finding::new(Check::RunsFailed, about, says))
}

/// What the lists of an object's tree say of it.
pub(crate) fn related(root: Root, object: &Value, reads: &Reads) -> Vec<Finding> {
    let about = &link(object);
    let read = |what| reads.list(what).filter(|it| !it.is_cut).map(|it| &it.items);
    match root {
        Root::Service => {
            // They were asked for by its selector.
            let is_none = read(What::Pods).is_some_and(Vec::is_empty);
            let selector = picked(object).filter(|_| is_none);
            selector.map(|it| selects_none(about, it)).into_iter().collect()
        }
        Root::Ingress => read(What::Services).map_or_else(Vec::new, |services| {
            unanswered(object, about, |name| {
                services.iter().find(|it| crate::object::name(it) == name)
            })
        }),
        Root::CronJob => {
            let runs = read(What::Jobs).map(|jobs| runs::of(object, jobs));
            runs.and_then(|it| failed_runs(about, &it)).into_iter().collect()
        }
        _ => Vec::new(),
    }
}

/// The findings of `own` and of its tree, the worst first.
pub(crate) fn joined(mut own: Vec<Finding>, related: &[Finding]) -> Vec<Finding> {
    own.extend_from_slice(related);
    Finding::sort(&mut own);
    own
}

#[cfg(test)]
pub(crate) mod tests;
