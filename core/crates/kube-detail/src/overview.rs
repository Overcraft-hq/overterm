//! What the Overview says of one object: what it is now at the top, then its parts, and of
//! any kind its owners, conditions, labels and annotations. Read from the object alone.

mod access;
mod cluster;
pub(crate) mod network;
mod other;
pub(crate) mod pod;
mod storage;
#[cfg(test)]
mod tests;
mod workload;

pub(crate) use pod::container_now;

use overterm_kube_rows::manifest;
use serde_json::Value;

use crate::object::{Link, Object, ago, each, map, said, text, texts, time, whole};
use crate::rollout::Rollout;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tone {
    #[default]
    Plain,
    Good,
    Waiting,
    Bad,
    /// Worth less than what stands around it.
    Dim,
}

/// A label and what it says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub label: String,
    pub value: String,
    pub tone: Tone,
    pub link: Option<Link>,
    /// As code is: an image, an address, a selector.
    pub is_mono: bool,
    /// A second line.
    pub detail: Option<String>,
    pub is_detail_mono: bool,
    /// How much of a limit is used, drawn as a bar.
    pub fraction: Option<f64>,
    /// A port of the object, which can be forwarded to.
    pub port: Option<u16>,
}

impl Item {
    pub fn new(label: impl Into<String>, value: impl Into<String>) -> Self {
        Self { label: label.into(), value: value.into(), ..Self::default() }
    }

    pub(crate) fn tone(self, tone: Tone) -> Self {
        Self { tone, ..self }
    }

    /// `tone` where `is` holds.
    fn tone_if(self, is: bool, tone: Tone) -> Self {
        if is { self.tone(tone) } else { self }
    }

    pub(crate) fn mono(self) -> Self {
        Self { is_mono: true, ..self }
    }

    pub(crate) fn link(self, link: Option<Link>) -> Self {
        Self { link, ..self }
    }

    /// Only TCP is forwarded.
    pub(crate) fn port(self, port: &Value) -> Self {
        let number =
            if port["containerPort"].is_null() { &port["port"] } else { &port["containerPort"] };
        let is_tcp = text(&port["protocol"]).is_none_or(|it| it == "TCP");
        let number = whole(number).and_then(|it| u16::try_from(it).ok());
        Self { port: number.filter(|it| is_tcp && *it > 0), ..self }
    }

    pub(crate) fn detail(self, detail: Option<impl Into<String>>) -> Self {
        Self { detail: detail.map(Into::into), ..self }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Section {
    pub title: String,
    pub items: Vec<Item>,
    /// Long, and looked at now and then: its count is shown, its items when asked for.
    pub folds: bool,
}

impl Section {
    pub(crate) fn new(title: impl Into<String>, items: Vec<Item>) -> Self {
        Self { title: title.into(), items, folds: false }
    }

    fn folded(title: impl Into<String>, items: Vec<Item>) -> Self {
        Self { title: title.into(), items, folds: true }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Overview {
    pub facts: Vec<Item>,
    pub sections: Vec<Section>,
    pub rollout: Option<Rollout>,
    /// The selector of the pods that belong to it, as the object has it: none for a kind
    /// that picks none.
    pub pods: Option<Value>,
}

impl Overview {
    /// `now`: milliseconds since 1970.
    pub fn of(object: &Object, now: i64) -> Self {
        let mut it = Self::default();
        let json = object.json();
        let version = json["apiVersion"].as_str().unwrap_or("");
        let group = version.split_once('/').map_or("", |it| it.0);
        match (group, object.kind()) {
            ("", "Pod") => it.pod(json),
            ("apps", kind @ ("Deployment" | "StatefulSet" | "DaemonSet" | "ReplicaSet")) => {
                it.workload(json, kind);
            }
            ("batch", "Job") => it.job(json, now),
            ("batch", "CronJob") => it.cron_job(json),
            ("", "Service") => it.service(json),
            ("networking.k8s.io", "Ingress") => it.ingress(json),
            ("networking.k8s.io", "NetworkPolicy") => it.network_policy(json),
            ("", "Node") => it.node(json),
            ("", "Namespace") => it.namespace(json),
            ("", "ResourceQuota") => it.quota(json),
            ("", "LimitRange") => it.limit_range(json),
            ("policy", "PodDisruptionBudget") => it.disruption_budget(json),
            ("autoscaling", "HorizontalPodAutoscaler") => it.autoscaler(json),
            ("", "ConfigMap") => it.config_map(json),
            ("", "PersistentVolumeClaim") => it.claim(json),
            ("", "PersistentVolume") => it.volume(json),
            ("storage.k8s.io", "StorageClass") => it.storage_class(json),
            ("rbac.authorization.k8s.io", "Role" | "ClusterRole") => it.role(json),
            ("rbac.authorization.k8s.io", "RoleBinding" | "ClusterRoleBinding") => {
                it.binding(json);
            }
            (
                "admissionregistration.k8s.io",
                "ValidatingWebhookConfiguration" | "MutatingWebhookConfiguration",
            ) => it.webhooks(json),
            _ => it.any(json),
        }
        it.generic(object, now);
        it
    }

    pub fn section(&self, title: &str) -> Option<&Section> {
        self.sections.iter().find(|it| it.title == title)
    }

    fn fact(&mut self, item: Item) {
        self.facts.push(item);
    }

    /// A fact of a field that is a text; nothing where it isn't there.
    fn fact_of(&mut self, label: &str, value: &Value) {
        if let Some(value) = text(value) {
            self.fact(Item::new(label, value));
        }
    }

    /// A section, unless it has nothing.
    fn section_of(&mut self, title: impl Into<String>, items: Vec<Item>) {
        if !items.is_empty() {
            self.sections.push(Section::new(title, items));
        }
    }

    fn generic(&mut self, object: &Object, now: i64) {
        let metadata = &object.json()["metadata"];
        let namespace = object.namespace();
        let mut about = Vec::new();
        about.extend(namespace.map(|it| Item::new("Namespace", it)));
        if let Some(created) = time(&metadata["creationTimestamp"]) {
            let created = ago(created, now);
            about.push(Item::new("Created", created).detail(text(&metadata["creationTimestamp"])));
        }
        if let Some(since) = text(&metadata["deletionTimestamp"]) {
            about.push(Item::new("Deleting", format!("since {since}")).tone(Tone::Waiting));
        }
        let finalizers = texts(&metadata["finalizers"]);
        if !finalizers.is_empty() {
            about.push(Item::new("Finalizers", finalizers.join(", ")).mono());
        }
        about.extend(object.uid().map(|it| Item::new("UID", it).tone(Tone::Dim).mono()));
        let mut first = vec![Section::new("Object", about)];

        let owner = |owner: &Value| {
            let (kind, name) = (text(&owner["kind"])?, text(&owner["name"])?);
            let link = Link::new(owner["apiVersion"].as_str()?, kind, namespace, name);
            let is_controller = owner["controller"] == true;
            let detail = is_controller.then_some("controller");
            Some(Item::new(kind, name).link(Some(link)).detail(detail))
        };
        let owners: Vec<_> = each(&metadata["ownerReferences"]).filter_map(owner).collect();
        if !owners.is_empty() {
            first.push(Section::new("Owned by", owners));
        }
        self.sections.splice(0..0, first);

        let conditions = conditions(&object.json()["status"]["conditions"], object.kind(), now);
        self.section_of("Conditions", conditions);
        self.section_of("Labels", pairs(&metadata["labels"], 2_000));
        self.section_of("Annotations", pairs(&metadata["annotations"], 400));
    }
}

fn pairs(of: &Value, most: usize) -> Vec<Item> {
    let mut items: Vec<_> =
        map(of).map(|(key, value)| Item::new(key, clipped(&said(value), most)).mono()).collect();
    items.sort_by(|a, b| a.label.cmp(&b.label));
    items
}

/// Its first `most` characters, and how many there are.
fn clipped(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((end, _)) => {
            let count = text.chars().count();
            format!("{}… ({count} characters; the YAML tab has it all)", &text[..end])
        }
        None => text.to_owned(),
    }
}

/// True is good of most, and bad of a node's pressures.
fn conditions(of: &Value, kind: &str, now: i64) -> Vec<Item> {
    let one = |condition: &Value| {
        let of_type = text(&condition["type"])?;
        let status = text(&condition["status"]).unwrap_or("Unknown");
        let reason = text(&condition["reason"]);
        let is_good = !(kind == "Node" && of_type != "Ready")
            && !matches!(of_type, "Failed" | "ReplicaFailure" | "Stalled");
        let tone = match status {
            "True" if is_good => Tone::Good,
            "True" => Tone::Bad,
            "False" if !is_good => Tone::Good,
            "False" if reason == Some("ProgressDeadlineExceeded") => Tone::Bad,
            _ => Tone::Waiting,
        };
        let mut value = status.to_owned();
        for part in reason
            .map(Into::into)
            .into_iter()
            .chain(time(&condition["lastTransitionTime"]).map(|since| ago(since, now)))
        {
            value = format!("{value} · {part}");
        }
        let message =
            condition["message"].as_str().map(|it| manifest::without(it).trim().to_owned());
        Some(Item::new(of_type, value).tone(tone).detail(message.filter(|it| !it.is_empty())))
    };
    each(of).filter_map(one).collect()
}

/// `label value`, joined: `cpu 100m, memory 128Mi`.
fn amounts(of: &Value) -> String {
    let mut amounts: Vec<_> =
        map(of).map(|(key, value)| format!("{key} {}", said(value))).collect();
    amounts.sort_unstable();
    amounts.join(", ")
}
