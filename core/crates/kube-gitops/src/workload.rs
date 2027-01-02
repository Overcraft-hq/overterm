//! One workload, or an autoscaler, as a GET answers it: how it is by Argo CD's
//! own rule, which reads what no cell says.
//!
//! What is read is what the rule needs, each container's image, and which pods
//! are its. Never a container's environment, arguments or command, a volume, an
//! annotation or a label.

use overterm_kube_rows::json::whole;
use overterm_kube_rows::selectors::Selectors;
use overterm_kube_rows::table::Malformed;
use serde::Deserialize;
use serde::de::Deserializer;
use serde_json::value::RawValue;

use crate::health::{Finding, Health, Kind, PODS_MAY_FAIL, Told, word};
use crate::message;
use crate::object::{self, read};
use crate::plain::plain;
use crate::read::{Field, Message, Moment, There, entries, records};
use crate::tracking::is_name;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Workload {
    pub kind: Kind,
    pub namespace: Option<String>,
    pub name: String,
    pub version: Option<String>,
    pub generation: Option<i64>,
    /// How it is; `None` for a kind of which only the row says it.
    pub finding: Option<Finding>,
    /// Its containers', in their order.
    pub images: Vec<String>,
    /// The Deployment an Argo Rollout stands for, and scales to nothing.
    pub stands_for: Option<String>,
    /// Its pods; `None` where its selector can't be asked for.
    pub pods: Option<Selectors>,
    /// What it has and is to have, as it counts that itself: `3 wanted`, `1 updated`.
    pub counts: Vec<(&'static str, i64)>,
    /// What its controller says of it; no message is longer than a line.
    pub conditions: Vec<object::Condition>,
    /// A CronJob's last run, and its last that was well.
    pub last_run: Option<i64>,
    pub last_success: Option<i64>,
}

/// So many conditions are kept: no controller has as many.
const CONDITIONS: usize = 20;

records! {
    Object {
        api_version: String = "apiVersion",
        kind: String = "kind",
        metadata: Metadata = "metadata",
        spec: Spec = "spec",
        status: Status = "status",
    }

    Metadata {
        name: String = "name",
        namespace: String = "namespace",
        version: String = "resourceVersion",
        generation: i64 = "generation",
        deleted: There = "deletionTimestamp",
    }

    Spec {
        paused: bool = "paused",
        replicas: i64 = "replicas",
        /// A CronJob's.
        suspend: bool = "suspend",
        /// A StatefulSet's or a DaemonSet's.
        strategy: Strategy = "updateStrategy",
        template: Template = "template",
        /// A CronJob's.
        job: JobTemplate = "jobTemplate",
        /// An Argo Rollout's.
        stands_for: Reference = "workloadRef",
        pods: Pods = "selector",
    }

    Strategy {
        kind: String = "type",
        rolling: Rolling = "rollingUpdate",
    }

    Rolling {
        partition: i64 = "partition",
    }

    Template {
        spec: PodSpec = "spec",
    }

    PodSpec {
        images: Images = "containers",
    }

    Container {
        image: String = "image",
    }

    JobTemplate {
        spec: JobSpec = "spec",
    }

    JobSpec {
        template: Template = "template",
    }

    Reference {
        kind: String = "kind",
        name: String = "name",
    }

    Status {
        observed: Number = "observedGeneration",
        replicas: i64 = "replicas",
        updated: i64 = "updatedReplicas",
        ready: i64 = "readyReplicas",
        available: i64 = "availableReplicas",
        // A DaemonSet's.
        wanted_on: i64 = "desiredNumberScheduled",
        updated_on: i64 = "updatedNumberScheduled",
        available_on: i64 = "numberAvailable",
        // A StatefulSet's.
        current_revision: String = "currentRevision",
        update_revision: String = "updateRevision",
        conditions: Vec<Condition> = "conditions",
        // A CronJob's.
        last_run: Moment = "lastScheduleTime",
        last_success: Moment = "lastSuccessfulTime",
        running: Number = "active",
        // An Argo Rollout's.
        phase: String = "phase",
        message: Message = "message",
    }

    Condition {
        kind: String = "type",
        status: String = "status",
        reason: String = "reason",
        since: Moment = "lastTransitionTime",
        message: Message = "message",
    }
}

/// A number, also one written as a text as Argo Rollouts does; of a list, how
/// many it has.
#[derive(Debug)]
pub(crate) struct Number(pub(crate) i64);

impl Field for Number {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let raw = <&RawValue>::deserialize(value)?;
        if raw.get().starts_with('[') {
            let mut count = 0;
            // It was read once, so it is read again without a fault.
            let list = &mut serde_json::Deserializer::from_str(raw.get());
            let _ = entries(list, |_: Option<There>| count += 1);
            return Ok(Some(Self(count)));
        }
        Ok(raw.get().trim_matches('"').parse().ok().or_else(|| whole(raw)).map(Self))
    }
}

#[derive(Debug)]
pub(crate) struct Images(pub(crate) Vec<String>);

/// How many images are kept, and the longest: a registry takes none as long.
const IMAGES: usize = 20;
const IMAGE: usize = 512;

impl Field for Images {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut images = Vec::new();
        let read = entries(value, |container: Option<Container>| {
            let image = container.and_then(|it| it.image).filter(|image| image.len() <= IMAGE);
            images.extend(image.filter(|_| images.len() < IMAGES));
        })?;
        Ok(read.map(|()| Self(images)))
    }
}

/// The images in a list's cell, as many and as long as an object's are kept.
pub(crate) fn images_in(cell: &str) -> Vec<String> {
    let images = cell.split(',').take(IMAGES).map(plain);
    let images = images.map(|image| image.trim().to_owned());
    images.filter(|image| (1..=IMAGE).contains(&image.len()) && image != "<none>").collect()
}

#[derive(Debug)]
pub(crate) struct Pods(pub(crate) Selectors);

impl Field for Pods {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        Ok(Selectors::of_object(<&RawValue>::deserialize(value)?).map(Self))
    }
}

impl Workload {
    /// Reads the answer to a GET; `None` for an object without a kind or a name.
    pub fn read(answer: &[u8]) -> Result<Option<Self>, Malformed> {
        Ok(read::<Object>(answer)?.and_then(Self::of))
    }

    fn of(object: Object) -> Option<Self> {
        let api_version = object.api_version.unwrap_or_default();
        let group = api_version.split_once('/').map_or("", |(group, _)| group);
        let kind = Kind::of(group, &object.kind?);
        let metadata = object.metadata?;
        let name = metadata.name?;
        let mut spec = object.spec.unwrap_or_default();
        let is_deleting = metadata.deleted.is_some();
        let finding = match is_deleting {
            true => Some(Finding::new(Health::Progressing, "pending deletion")),
            false => Judged {
                name: &name,
                generation: metadata.generation.unwrap_or(0),
                spec: &spec,
                status: object.status.as_ref(),
            }
            .finding(&kind),
        };
        let mut status = object.status.unwrap_or_default();
        let counts = status.counts(&kind, spec.replicas);
        let conditions = std::mem::take(&mut status.conditions).unwrap_or_default().into_iter();
        let at = |moment: Option<Moment>| moment.map(|Moment(at)| at);
        let template = spec.template.take().or_else(|| spec.job.take()?.spec?.template);
        let images = template.and_then(|template| template.spec?.images);
        let stands_for = spec.stands_for.filter(|_| kind == Kind::Rollout);
        let is_deployment = |of: &Reference| of.kind.as_deref() == Some("Deployment");
        Some(Self {
            kind,
            namespace: metadata.namespace,
            version: metadata.version,
            generation: metadata.generation,
            finding,
            images: images.map(|images| images.0).unwrap_or_default(),
            stands_for: stands_for
                .filter(is_deployment)
                .and_then(|of| of.name)
                .filter(|name| is_name(name)),
            pods: spec.pods.map(|pods| pods.0),
            counts,
            conditions: conditions.filter_map(Condition::kept).take(CONDITIONS).collect(),
            last_run: at(status.last_run),
            last_success: at(status.last_success),
            name,
        })
    }
}

/// What Argo CD's rules read of an object.
struct Judged<'a> {
    name: &'a str,
    generation: i64,
    spec: &'a Spec,
    status: Option<&'a Status>,
}

fn part(health: Health, count: i64, of: i64, what: &str) -> Finding {
    Finding::new(health, format!("{count}/{of} {what}"))
}

impl Judged<'_> {
    fn finding(&self, kind: &Kind) -> Option<Finding> {
        let nothing = Status::default();
        let status = self.status.unwrap_or(&nothing);
        Some(match kind {
            Kind::Deployment => self.deployment(status),
            Kind::Rollout => self.rollout(status),
            Kind::StatefulSet => self.stateful_set(status),
            Kind::DaemonSet => self.daemon_set(status),
            Kind::CronJob => self.cron_job(),
            Kind::Job => job(status),
            Kind::Autoscaler => autoscaler(status),
            Kind::Service | Kind::Ingress | Kind::Claim | Kind::Other { .. } => return None,
        })
    }

    /// Whether its controller has yet to look at the last change.
    fn is_ahead_of(&self, status: &Status) -> bool {
        self.generation > status.observed.as_ref().map_or(0, |observed| observed.0)
    }

    /// How many replicas there are to be: one, where nobody says.
    fn wanted(&self) -> i64 {
        self.spec.replicas.unwrap_or(1)
    }

    fn deployment(&self, status: &Status) -> Finding {
        use Health::*;
        if self.spec.paused == Some(true) {
            return Finding::new(Suspended, "rollout paused");
        }
        if self.is_ahead_of(status) {
            return Finding::new(Progressing, "waiting for the rollout to be observed");
        }
        let progress = status.condition("Progressing");
        if let Some(stalled) = progress.filter(|it| it.has_reason("ProgressDeadlineExceeded")) {
            return stalled.says(Degraded, "rollout stalled (ProgressDeadlineExceeded)");
        }
        let wanted = self.wanted();
        let count = |count: Option<i64>| count.unwrap_or(0);
        let (all, updated) = (count(status.replicas), count(status.updated));
        let available = count(status.available);
        let finding = if updated < wanted {
            part(Progressing, updated, wanted, "updated")
        } else if all > updated {
            let old = all.saturating_sub(updated);
            let what = if old == 1 { "replica" } else { "replicas" };
            Finding::new(Progressing, format!("{old} old {what} pending termination"))
        } else if available < updated {
            part(Progressing, available, updated, "available").detail(Some(PODS_MAY_FAIL.into()))
        } else if wanted == 0 {
            return Finding::scaled_to_zero();
        } else {
            return part(Healthy, available, wanted, "available");
        };
        finding.since(progress.and_then(Condition::at), Told::Condition)
    }

    /// Argo Rollouts' own word for it.
    fn rollout(&self, status: &Status) -> Finding {
        use Health::*;
        let observed = status.observed.as_ref().map(|observed| observed.0);
        if self.generation != 0 && observed.is_some_and(|observed| observed != self.generation) {
            return Finding::new(Progressing, "waiting for the rollout to be observed");
        }
        let finding = match status.phase.as_deref() {
            Some("Healthy") => Finding::new(Healthy, "rollout healthy"),
            Some("Paused") => Finding::new(Suspended, "rollout paused"),
            Some("Degraded") => Finding::new(Degraded, "rollout degraded"),
            Some("Progressing") => Finding::new(Progressing, "rollout progressing"),
            None => Finding::new(Progressing, "rollout not yet reported"),
            Some(other) => Finding::new(Unknown, format!("rollout phase {}", word(other))),
        };
        finding.detail(status.message.as_ref().map(|message| message::line(&message.0)))
    }

    fn stateful_set(&self, status: &Status) -> Finding {
        use Health::*;
        let is_seen = status.observed.as_ref().is_some_and(|observed| observed.0 != 0);
        if !is_seen || self.is_ahead_of(status) {
            return Finding::new(Progressing, "waiting for the update to be observed");
        }
        let (wanted, ready) = (self.wanted(), status.ready.unwrap_or(0));
        if ready < wanted {
            return part(Progressing, ready, wanted, "ready");
        }
        let strategy = self.spec.strategy.as_ref();
        let kind = strategy.and_then(|strategy| strategy.kind.as_deref());
        let partition = strategy
            .filter(|_| kind == Some("RollingUpdate"))
            .and_then(|strategy| strategy.rolling.as_ref()?.partition);
        if let Some(partition) = partition {
            let to_update = wanted.saturating_sub(partition);
            let updated = status.updated.unwrap_or(0);
            // The server says a partition of none for whoever asks for none.
            let is_parted = partition != 0;
            if updated < to_update {
                let what = if is_parted { "updated (partitioned)" } else { "updated" };
                return part(Progressing, updated, to_update, what);
            }
            if is_parted {
                return Finding::new(Healthy, "partitioned roll out complete");
            }
        } else if kind == Some("OnDelete") {
            return part(Healthy, ready, wanted, "ready (OnDelete)");
        } else if status.update_revision != status.current_revision {
            return Finding::new(Progressing, "rolling update not complete");
        }
        if wanted == 0 {
            return Finding::scaled_to_zero();
        }
        part(Healthy, ready, wanted, "ready")
    }

    fn daemon_set(&self, status: &Status) -> Finding {
        use Health::*;
        if self.is_ahead_of(status) {
            return Finding::new(Progressing, "waiting for the update to be observed");
        }
        let strategy = self.spec.strategy.as_ref();
        if strategy.and_then(|strategy| strategy.kind.as_deref()) == Some("OnDelete") {
            return Finding::new(Healthy, "OnDelete");
        }
        let wanted = status.wanted_on.unwrap_or(0);
        let updated = status.updated_on.unwrap_or(0);
        let available = status.available_on.unwrap_or(0);
        if updated < wanted {
            return part(Progressing, updated, wanted, "updated");
        }
        let health = if available < wanted { Progressing } else { Healthy };
        part(health, available, wanted, "available")
    }

    /// The rule Argo CD is shipped with, which is kind: a CronJob that never
    /// succeeded is well.
    fn cron_job(&self) -> Finding {
        use Health::*;
        if self.spec.suspend == Some(true) {
            return Finding::new(Healthy, "suspended");
        }
        let Some(status) = self.status else {
            return Finding::new(Progressing, "not run yet");
        };
        if status.running.as_ref().is_some_and(|running| running.0 > 0) {
            return Finding::new(Healthy, "a run is going");
        }
        let at = |moment: &Option<Moment>| moment.as_ref().map(|moment| moment.0);
        match (at(&status.last_run), at(&status.last_success)) {
            (None, _) => Finding::new(Healthy, "not run yet"),
            (Some(_), None) => Finding::new(Healthy, "never succeeded yet").detail(Some(
                "Argo CD shows a CronJob that never succeeded Healthy: it may not be".into(),
            )),
            (Some(run), Some(success)) if success < run => {
                let why = format!("last run of CronJob {} failed", self.name);
                Finding::new(Degraded, why).since(Some(run), Told::LastRun)
            }
            _ => Finding::new(Healthy, "last run succeeded"),
        }
    }
}

fn job(status: &Status) -> Finding {
    use Health::*;
    if let Some(failed) = status.holds("Failed") {
        return failed.says(Degraded, "job failed");
    }
    if status.holds("Suspended").is_some() {
        return Finding::new(Suspended, "job suspended");
    }
    if status.holds("Complete").is_some() {
        return Finding::new(Healthy, "job complete");
    }
    Finding::new(Progressing, "job running")
}

fn autoscaler(status: &Status) -> Finding {
    use Health::*;
    const CANNOT_SCALE: [&str; 2] = ["FailedGetScale", "FailedUpdateScale"];
    const NO_METRICS: [&str; 7] = [
        "FailedGetResourceMetric",
        "FailedGetObjectMetric",
        "FailedGetPodsMetric",
        "FailedGetExternalMetric",
        "FailedGetContainerResourceMetric",
        "FailedComputeMetricsReplicas",
        "InvalidSelector",
    ];
    let failed = |kind: &str, reasons: &[&str], what: &str| {
        let condition = status.condition(kind)?;
        let reason = condition.reason.as_deref().filter(|reason| reasons.contains(reason))?;
        Some(condition.says(Degraded, &format!("{what} ({reason})")))
    };
    if let Some(failed) = failed("AbleToScale", &CANNOT_SCALE, "can't scale")
        .or_else(|| failed("ScalingActive", &NO_METRICS, "metrics unavailable"))
    {
        return failed;
    }
    if status.holds("AbleToScale").or_else(|| status.holds("ScalingLimited")).is_some() {
        return Finding::new(Healthy, "scaling");
    }
    Finding::new(Progressing, "waiting to scale")
}

impl Status {
    /// What there is of what a kind counts.
    fn counts(&self, kind: &Kind, wanted: Option<i64>) -> Vec<(&'static str, i64)> {
        let wanted = Some(wanted.unwrap_or(1));
        let none = |count: Option<i64>| Some(count.unwrap_or(0));
        let counts = match kind {
            Kind::Deployment | Kind::StatefulSet | Kind::Rollout => vec![
                ("wanted", wanted),
                ("current", none(self.replicas)),
                ("updated", none(self.updated)),
                ("ready", none(self.ready)),
                ("available", self.available),
            ],
            Kind::DaemonSet => vec![
                ("wanted", none(self.wanted_on)),
                ("updated", none(self.updated_on)),
                ("available", none(self.available_on)),
            ],
            Kind::CronJob => vec![("running", none(self.running.as_ref().map(|it| it.0)))],
            _ => Vec::new(),
        };
        counts.into_iter().filter_map(|(what, count)| Some((what, count?))).collect()
    }

    fn condition(&self, kind: &str) -> Option<&Condition> {
        self.conditions.iter().flatten().find(|condition| condition.kind.as_deref() == Some(kind))
    }

    /// The condition, if it is so.
    fn holds(&self, kind: &str) -> Option<&Condition> {
        self.condition(kind).filter(|condition| condition.status.as_deref() == Some("True"))
    }
}

impl Condition {
    fn kept(self) -> Option<object::Condition> {
        Some(object::Condition {
            kind: self.kind?,
            status: self.status.unwrap_or_else(|| "Unknown".into()),
            reason: self.reason,
            message: self.message.map(|message| message::line(&message.0)),
            since: self.since.map(|Moment(at)| at),
        })
    }

    fn has_reason(&self, reason: &str) -> bool {
        self.reason.as_deref() == Some(reason)
    }

    fn at(&self) -> Option<i64> {
        self.since.as_ref().map(|since| since.0)
    }

    /// A finding for this condition's sake, with its time and its message.
    fn says(&self, health: Health, why: &str) -> Finding {
        let detail = self.message.as_ref().map(|message| message::line(&message.0));
        Finding::new(health, why).since(self.at(), Told::Condition).detail(detail)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn only_what_somebody_went_through_is_read() {
        let read: Vec<(&str, String)> =
            KEYS.iter().map(|(record, keys)| (*record, keys.join(" "))).collect();
        let reviewed = [
            ("Object", "apiVersion kind metadata spec status"),
            ("Metadata", "name namespace resourceVersion generation deletionTimestamp"),
            (
                "Spec",
                "paused replicas suspend updateStrategy template jobTemplate workloadRef selector",
            ),
            ("Strategy", "type rollingUpdate"),
            ("Rolling", "partition"),
            ("Template", "spec"),
            ("PodSpec", "containers"),
            ("Container", "image"),
            ("JobTemplate", "spec"),
            ("JobSpec", "template"),
            ("Reference", "kind name"),
            (
                "Status",
                "observedGeneration replicas updatedReplicas readyReplicas availableReplicas \
                 desiredNumberScheduled updatedNumberScheduled numberAvailable currentRevision \
                 updateRevision conditions lastScheduleTime lastSuccessfulTime active phase message",
            ),
            ("Condition", "type status reason lastTransitionTime message"),
        ];
        assert_eq!(read, reviewed.map(|(record, keys)| (record, keys.to_owned())));
    }

    #[test]
    fn what_it_counts_and_what_its_controller_says_is_kept() {
        let of = |group: &str, kind: &str, spec: serde_json::Value, status: serde_json::Value| {
            let whole = json!({
                "apiVersion": group, "kind": kind, "metadata": { "name": "acme" },
                "spec": spec, "status": status,
            });
            Workload::read(whole.to_string().as_bytes()).unwrap().unwrap()
        };
        let said = "x".repeat(1_000);
        let condition = json!({ "type": "Ready", "message": said, "extra": "s3cr3t-sentinel" });
        let set = of(
            "apps/v1",
            "StatefulSet",
            json!({}),
            json!({ "readyReplicas": 1, "conditions": vec![condition; 100] }),
        );
        let counts = [("wanted", 1), ("current", 0), ("updated", 0), ("ready", 1)];
        assert_eq!(set.counts, counts);
        assert_eq!(set.conditions.len(), CONDITIONS);
        let first = &set.conditions[0];
        assert_eq!((&*first.kind, &*first.status), ("Ready", "Unknown"));
        assert_eq!(first.message.as_ref().unwrap().chars().count(), message::LINE);

        let on = json!({ "desiredNumberScheduled": 5, "numberAvailable": 4 });
        let set = of("apps/v1", "DaemonSet", json!({}), on);
        assert_eq!(set.counts, [("wanted", 5), ("updated", 0), ("available", 4)]);
        let runs = json!({
            "active": [{}, {}], "lastScheduleTime": "2027-01-15T08:00:00Z",
            "lastSuccessfulTime": "2027-01-15T07:00:00Z",
        });
        let job = of("batch/v1", "CronJob", json!({}), runs);
        assert_eq!(job.counts, [("running", 2)]);
        assert_eq!(job.last_run, Some(1_800_000_000_000));
        assert_eq!(job.last_success, Some(1_799_996_400_000));
        assert_eq!(of("v1", "Service", json!({}), json!({})).counts, []);
    }
}
