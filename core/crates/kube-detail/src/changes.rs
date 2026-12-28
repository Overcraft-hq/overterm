//! What changed in a namespace, the newest first: how its workloads were rolled out,
//! restarted, rolled back and scaled, which containers ended, Helm's revisions, what Argo
//! CD's and Flux's objects said, and the warnings.
//!
//! Five lists, each with an end. What is kept of them is what is shown, not the objects.

use std::collections::BTreeMap;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;
use serde_json::Value;

use crate::JSON;
use crate::events::{self, Event};
use crate::helm::{self, Record, Storage};
use crate::history::{self, Revision, Source, revised, told};
use crate::object::{Link, count, each, name, plural, text, time, whole};

/// What came of the same time is said in this order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Helm,
    /// Argo CD's or Flux's.
    GitOps,
    Rollback,
    Restart,
    Rollout,
    Scale,
    OutOfMemory,
    /// A container ended and began again.
    Ended,
    Warning,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub kind: Kind,
    /// Milliseconds since 1970.
    pub time: i64,
    /// It was then or later.
    pub is_about: bool,
    /// `deploy/web`, `pod/web-7d9`, `release web`.
    pub subject: String,
    pub title: String,
    pub detail: Option<String>,
    pub count: i64,
    /// What it is about, where that is an object.
    pub link: Option<Link>,
}

/// How far back it looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Window {
    #[default]
    Hour,
    SixHours,
    Day,
}

impl Window {
    pub const ALL: [Self; 3] = [Self::Hour, Self::SixHours, Self::Day];

    pub fn said(self) -> &'static str {
        match self {
            Self::Hour => "1 h",
            Self::SixHours => "6 h",
            Self::Day => "24 h",
        }
    }

    fn millis(self) -> i64 {
        const HOUR: i64 = 3_600_000;
        match self {
            Self::Hour => HOUR,
            Self::SixHours => 6 * HOUR,
            Self::Day => 24 * HOUR,
        }
    }
}

/// One of the lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum List {
    ReplicaSets,
    ControllerRevisions,
    Pods,
    Events,
    Helm(Storage),
}

/// As many are shown.
pub const MOST: usize = 200;
const DEPLOYERS: [&str; 7] = [
    "Application",
    "ApplicationSet",
    "Kustomization",
    "HelmRelease",
    "GitRepository",
    "OCIRepository",
    "HelmChart",
];

impl List {
    pub const FIRST: [Self; 5] = [
        Self::ReplicaSets,
        Self::ControllerRevisions,
        Self::Pods,
        Self::Events,
        Self::Helm(Storage::Secrets),
    ];

    pub fn ask(self, namespace: &str) -> Ask {
        let most = self.most();
        let (group, all) = match self {
            Self::ReplicaSets => ("apis/apps", "replicasets"),
            Self::ControllerRevisions => ("apis/apps", "controllerrevisions"),
            Self::Pods => ("api", "pods"),
            Self::Events => ("api", "events"),
            Self::Helm(storage) => return storage.ask(Some(namespace), None),
        };
        let namespace = escaped(namespace);
        Ask { path: format!("/{group}/v1/namespaces/{namespace}/{all}?limit={most}"), accept: JSON }
    }

    fn most(self) -> usize {
        match self {
            Self::ReplicaSets | Self::ControllerRevisions => 200,
            Self::Pods => 500,
            Self::Events => events::MOST,
            Self::Helm(_) => helm::PAGE,
        }
    }

    fn words(self) -> &'static str {
        match self {
            Self::ReplicaSets => "ReplicaSets",
            Self::ControllerRevisions => "ControllerRevisions",
            Self::Pods => "pods",
            Self::Events => "events",
            Self::Helm(Storage::Secrets) => "Helm records in Secrets",
            Self::Helm(Storage::ConfigMaps) => "Helm records in ConfigMaps",
        }
    }
}

/// `deploy/web`, as `kubectl` calls it.
fn short(kind: &str, name: &str) -> String {
    let word = match kind {
        "Pod" => "pod",
        "Deployment" => "deploy",
        "StatefulSet" => "sts",
        "DaemonSet" => "ds",
        "ReplicaSet" => "rs",
        "Job" => "job",
        "CronJob" => "cronjob",
        "Service" => "svc",
        "PersistentVolumeClaim" => "pvc",
        "HorizontalPodAutoscaler" => "hpa",
        _ if name.is_empty() => return kind.into(),
        _ => return format!("{kind} {name}"),
    };
    format!("{word}/{name}")
}

/// What was read, as it comes.
#[derive(Debug, Default)]
pub(crate) struct Reads {
    /// By the workload's kind and name.
    revisions: BTreeMap<(String, String), Vec<Revision>>,
    events: Vec<Event>,
    ended: Vec<Change>,
    helm: Vec<Record>,
    notes: Vec<String>,
}

impl Reads {
    /// What else is to be asked for now.
    pub fn came(
        &mut self,
        list: List,
        answer: Result<&[u8], &str>,
        namespace: &str,
    ) -> Option<List> {
        let read =
            answer.and_then(|it| self.read(list, it, namespace).ok_or("the answer is no list"));
        let (most, words) = (list.most(), list.words());
        match read {
            Ok(true) => self
                .notes
                .push(format!("More than {most} {words} in {namespace}: only {most} were read.")),
            Ok(false) => {}
            Err(why) => self.notes.push(format!("Its {words} couldn't be read: {why}")),
        }
        // Few clusters have them there.
        let is_none = list == List::Helm(Storage::Secrets) && self.helm.is_empty();
        is_none.then_some(List::Helm(Storage::ConfigMaps))
    }

    /// Whether there are more.
    fn read(&mut self, list: List, answer: &[u8], namespace: &str) -> Option<bool> {
        match list {
            List::Helm(storage) => {
                let (records, next) = helm::records(answer, storage)?;
                self.helm.extend(records);
                return Some(next.is_some());
            }
            List::Events => {
                let (events, is_more) = events::read(answer)?;
                self.events = events;
                return Some(is_more);
            }
            _ => {}
        }
        let all: Value =
            serde_json::from_slice(answer).ok().filter(|it: &Value| it["items"].is_array())?;
        for item in each(&all["items"]).take(list.most()) {
            let (source, owners): (_, &[&str]) = match list {
                List::ReplicaSets => (Source::ReplicaSets, &["Deployment"]),
                List::ControllerRevisions => {
                    (Source::ControllerRevisions, &["StatefulSet", "DaemonSet"])
                }
                _ => {
                    ended(item, namespace, &mut self.ended);
                    continue;
                }
            };
            let is_one = |it: &&Value| owners.iter().any(|kind| it["kind"] == **kind);
            let of = || each(&item["metadata"]["ownerReferences"]).filter(is_one);
            let owner = of().find(|it| it["controller"] == true).or_else(|| of().next());
            let owner = owner.and_then(|it| Some((text(&it["kind"])?, text(&it["name"])?)));
            if let (Some((kind, name)), Some(revision)) = (owner, Revision::read(source, item)) {
                self.revisions.entry((kind.into(), name.into())).or_default().push(revision);
            }
        }
        Some(text(&all["metadata"]["continue"]).is_some())
    }

    /// All of it, the newest first.
    pub fn changes(mut self, namespace: &str) -> Changes {
        let mut all = self.ended;
        for it in self.events.iter().filter(|it| !it.is_warning) {
            if matches!(&*it.kind, "Deployment" | "StatefulSet") && !it.name.is_empty() {
                self.revisions.entry((it.kind.clone(), it.name.clone())).or_default();
            }
        }
        let mut by_object: BTreeMap<(String, String), Vec<Event>> = BTreeMap::new();
        for it in self.events.iter().filter(|it| !it.is_warning) {
            by_object.entry((it.kind.clone(), it.name.clone())).or_default().push(it.clone());
        }
        for (key, mut revisions) in self.revisions {
            let own = by_object.remove(&key).unwrap_or_default();
            let (kind, name) = key;
            revisions.sort_by_key(|it| it.number);
            let mut entries = Vec::new();
            revised(&revisions, &mut entries);
            told(&kind, &own, revisions.last().map(|it| &*it.name), &mut entries);
            all.extend(entries.into_iter().filter_map(|it| {
                Some(Change {
                    kind: match it.kind {
                        history::Kind::Rollback => Kind::Rollback,
                        history::Kind::Restart => Kind::Restart,
                        history::Kind::Revision => Kind::Rollout,
                        history::Kind::Scale => Kind::Scale,
                        _ => return None,
                    },
                    time: it.time?,
                    is_about: it.is_about,
                    subject: short(&kind, &name),
                    title: it.title,
                    detail: it.detail,
                    count: it.count,
                    link: Some(Link::new("apps/v1", &kind, Some(namespace), &name)),
                })
            }));
        }
        all.extend(self.helm.into_iter().filter_map(|it| {
            Some(Change {
                kind: Kind::Helm,
                time: it.updated?,
                is_about: false,
                subject: format!("release {}", it.release),
                title: format!("Helm revision {} · {}", it.revision, it.status),
                detail: None,
                count: 1,
                link: None,
            })
        }));
        all.extend(self.events.into_iter().filter_map(|it| {
            let is_deployer = DEPLOYERS.contains(&&*it.kind);
            if !it.is_warning && !is_deployer {
                return None;
            }
            let is_one = !it.kind.is_empty() && !it.name.is_empty();
            Some(Change {
                kind: if it.is_warning { Kind::Warning } else { Kind::GitOps },
                time: it.at()?,
                is_about: false,
                subject: short(&it.kind, &it.name),
                link: is_one.then(|| Link::new(&it.version, &it.kind, Some(namespace), &it.name)),
                title: it.reason,
                detail: Some(it.message),
                count: it.count,
            })
        }));
        all.sort_by_key(|it| (std::cmp::Reverse(it.time), it.kind));
        Changes { all, notes: self.notes }
    }
}

/// The containers that ended and began again: how each of them did last.
fn ended(pod: &Value, namespace: &str, all: &mut Vec<Change>) {
    let (pod, status) = (name(pod), &pod["status"]);
    let containers = ["initContainerStatuses", "containerStatuses"].map(|it| each(&status[it]));
    for container in containers.into_iter().flatten() {
        let ended = &container["lastState"]["terminated"];
        let restarts = count(&container["restartCount"]);
        let Some(time) = time(&ended["finishedAt"]).filter(|_| restarts > 0) else { continue };
        let name = text(&container["name"]).unwrap_or("?");
        let reason = text(&ended["reason"]).unwrap_or("Ended");
        let is_killed = reason == "OOMKilled";
        let code = whole(&ended["exitCode"]).map(|it| format!(", exit code {it}"));
        all.push(Change {
            kind: if is_killed { Kind::OutOfMemory } else { Kind::Ended },
            time,
            is_about: false,
            subject: short("Pod", pod),
            title: match is_killed {
                true => format!("OOMKilled: {name}"),
                false => format!("Restarted: {name} ({reason})"),
            },
            detail: Some(plural(restarts as usize, "restart") + &code.unwrap_or_default()),
            count: 1,
            link: Some(Link::new("v1", "Pod", Some(namespace), pod)),
        });
    }
}

/// What a namespace's History says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Changes {
    all: Vec<Change>,
    /// What couldn't be read, or was left out.
    pub notes: Vec<String>,
}

impl Changes {
    /// Those within `window` of `now`, and how many of them are left out.
    pub fn within(&self, window: Window, now: i64) -> (&[Change], usize) {
        let since = now.saturating_sub(window.millis());
        let count = self.all.partition_point(|it| it.time >= since);
        (&self.all[..count.min(MOST)], count.saturating_sub(MOST))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    const HOUR: i64 = 3_600_000;

    #[test]
    fn a_namespaces_changes_are_told_together() {
        let template = |image: &str| {
            json!({ "spec": { "containers": [{ "name": "web", "image": image,
            "env": [{ "name": "DB_PASSWORD", "value": "hunter22" }] }] } })
        };
        let set = |number: &str, hour: u8, image: &str| {
            json!({ "metadata": { "name": format!("web-{number}"),
                    "ownerReferences": [{ "kind": "Deployment", "name": "web", "controller": true }],
                    "creationTimestamp": format!("2026-01-01T{hour:02}:00:00Z"),
                    "annotations": { "deployment.kubernetes.io/revision": number } },
                "spec": { "template": template(image) } })
        };
        let event = |uid: &str, kind: &str, name: &str, is_warning, reason: &str, minute: u8| {
            let kinds = if is_warning { "Warning" } else { "Normal" };
            json!({ "metadata": { "uid": uid }, "type": kinds, "reason": reason, "message": "m",
                "lastTimestamp": format!("2026-01-01T09:{minute:02}:00Z"),
                "involvedObject": { "apiVersion": "v1", "kind": kind, "name": name } })
        };
        let pod = json!({ "metadata": { "name": "web-2-x" }, "status": { "containerStatuses": [
            { "name": "web", "restartCount": 3, "lastState": { "terminated": {
                "reason": "OOMKilled", "exitCode": 137, "finishedAt": "2026-01-01T09:30:00Z" } } },
            { "name": "never", "restartCount": 0 }] } });
        let helm = json!({ "name": "sh.helm.release.v1.web.v2", "namespace": "shop",
            "labels": { "status": "deployed" }, "creationTimestamp": "2026-01-01T09:00:00Z" });
        let lists = [
            (List::ReplicaSets, json!([set("2", 9, "web:2"), set("1", 1, "web:1")])),
            (List::Pods, json!([pod])),
            (
                List::Events,
                json!([
                    event("1", "Pod", "web-2-x", true, "BackOff", 40),
                    event("2", "Deployment", "other", false, "ScalingReplicaSet", 50),
                    event("3", "Kustomization", "apps", false, "ReconciliationSucceeded", 10),
                    event("4", "Pod", "web-2-x", false, "Pulled", 41),
                ]),
            ),
            (List::Helm(Storage::Secrets), json!([{ "metadata": helm }])),
        ];
        let mut reads = Reads::default();
        for (list, items) in lists {
            let list_of = json!({ "metadata": {}, "items": items }).to_string();
            assert_eq!(reads.came(list, Ok(list_of.as_bytes()), "shop"), None);
        }
        reads.came(List::ControllerRevisions, Err("forbidden"), "shop");
        let changes = reads.changes("shop");
        assert!(!format!("{changes:?}").contains("hunter22"));
        assert_eq!(changes.notes, ["Its ControllerRevisions couldn't be read: forbidden"]);
        let now = overterm_kube_rows::time::parse("2026-01-01T09:55:00Z").unwrap();
        let (last, _) = changes.within(Window::Hour, now);
        let said: Vec<_> = last.iter().map(|it| (it.kind, &*it.subject)).collect();
        assert_eq!(
            said,
            [
                (Kind::Scale, "deploy/other"),
                (Kind::Warning, "pod/web-2-x"),
                (Kind::OutOfMemory, "pod/web-2-x"),
                (Kind::GitOps, "Kustomization apps"),
                (Kind::Helm, "release web"),
                (Kind::Rollout, "deploy/web"),
            ]
        );
        assert_eq!(last[2].detail.as_deref(), Some("3 restarts, exit code 137"));
        assert_eq!(last[5].detail.as_deref(), Some("web: web:1 → web:2"));
        assert_eq!(changes.within(Window::Day, now).0.len(), 7);
        assert_eq!(changes.within(Window::Day, now + 16 * HOUR).0.len(), 6);
    }

    #[test]
    fn helm_is_looked_for_in_config_maps_where_no_secret_is_its_own() {
        let mut reads = Reads::default();
        let first = List::Helm(Storage::Secrets);
        let then = List::Helm(Storage::ConfigMaps);
        assert_eq!(reads.came(first, Ok(br#"{"items":[]}"#), "shop"), Some(then));
        assert_eq!(reads.came(then, Ok(b"[]"), "shop"), None);
        assert_eq!(reads.changes("shop").notes.len(), 1);
    }
}
