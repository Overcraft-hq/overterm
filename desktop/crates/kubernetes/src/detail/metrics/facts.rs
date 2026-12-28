//! What an object's charts go by besides the numbers: what it is, what happened to it, and
//! what is asked for it. Nothing in here asks for anything.

use std::collections::BTreeMap;

use overterm_chart::{Marker, Tone, Unit, Zone};
use overterm_kube::settings::{ContextSettings, SavedChart};
use overterm_kube_charts::Numbers as Read;
use overterm_kube_charts::marks::{Event as Happened, Mark, Marks, Opens};
use overterm_kube_charts::page::{self, Group, Later, Page as Sheet, Saved, ScaledBy, View};
use overterm_kube_detail::detail::Detail;
use overterm_kube_detail::history::{Entry, Kind as Change, Revision};
use overterm_kube_detail::object::{Object, Place, selector};
use overterm_kube_metrics::asked::Shown as Sampled;
use overterm_kube_metrics::objects::{
    Container, Machine, Scaler, Template, containers, machine, scaler, template,
};
use overterm_kube_metrics::polls::{Polls, Sample};
use overterm_kube_metrics::restarts::PODS;
use overterm_kube_metrics::ring::{PodKey, WorkloadKey};
use overterm_kube_prometheus::page::Subject;
use overterm_kube_prometheus::reads::{Shown as Asked, What, When};
use overterm_kube_rows::kind::escaped;
use serde_json::Value;

use super::Found;
use super::span::Source;

/// What of the object its charts go by.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Facts {
    Pod { key: PodKey, containers: Vec<Container>, is_on_nodes_network: bool },
    Workload { key: WorkloadKey, labels: String, path: String, template: Template },
    Scaler { key: PodKey, stands: Option<Scaler> },
    Node { name: String, machine: Machine },
    Namespace(String),
}

impl Facts {
    pub(super) fn of(place: &Place, object: &Object) -> Option<Self> {
        let json = object.json();
        let bytes = serde_json::to_vec(json).ok()?;
        let key = || Some(PodKey::new(place.namespace.as_deref()?, &place.name));
        if place.is_pod() {
            let containers = containers(&bytes).unwrap_or_default();
            let is_on_nodes_network = json["spec"]["hostNetwork"] == true;
            return Some(Self::Pod { key: key()?, containers, is_on_nodes_network });
        }
        if place.is("autoscaling", "horizontalpodautoscalers") {
            let stands = scaler(&bytes).ok();
            return Some(Self::Scaler { key: key()?, stands });
        }
        if place.is("", "nodes") {
            let machine = machine(&bytes).unwrap_or_default();
            return Some(Self::Node { name: place.name.to_string(), machine });
        }
        if place.is("", "namespaces") {
            return Some(Self::Namespace(place.name.to_string()));
        }
        let key = WorkloadKey::new(place.namespace.as_deref()?, &place.title, &place.name);
        let labels = selector(&json["spec"]["selector"]).filter(|it| !it.is_empty())?;
        let template = template(&bytes, &place.title).unwrap_or_default();
        Some(Self::Workload { key, labels, path: place.path(), template })
    }

    pub(super) fn subject(&self, scaler: Option<&PodKey>) -> Subject {
        match self {
            Self::Pod { key, containers, is_on_nodes_network } => Subject::Pod {
                namespace: key.namespace.to_string(),
                name: key.name.to_string(),
                has_cpu_limit: containers.iter().any(|it| it.may.cpu.is_some()),
                is_on_nodes_network: *is_on_nodes_network,
            },
            Self::Workload { key, .. } => Subject::Workload {
                namespace: key.namespace.to_string(),
                kind: key.kind.to_string(),
                name: key.name.to_string(),
                scaler: scaler.map(|it| it.name.to_string()),
            },
            Self::Scaler { key, .. } => {
                Subject::Scaler { namespace: key.namespace.to_string(), name: key.name.to_string() }
            }
            Self::Node { name, .. } => Subject::Node(name.clone()),
            Self::Namespace(name) => Subject::Namespace(name.clone()),
        }
    }

    /// What is sampled for it.
    pub(super) fn sampled(&self) -> Sampled {
        match self {
            Self::Pod { key, .. } => Sampled::Pod(key.clone()),
            Self::Workload { key, labels, path, .. } => {
                Sampled::Workload { of: key.clone(), labels: labels.clone(), path: path.clone() }
            }
            Self::Scaler { key, .. } => Sampled::Scaler(key.clone()),
            Self::Node { name, .. } => Sampled::Node(name.as_str().into()),
            Self::Namespace(name) => Sampled::Namespace(name.as_str().into()),
        }
    }

    /// Where its pods are read, whose containers say how they ended.
    pub(super) fn pods(&self) -> Option<String> {
        let Self::Workload { key, labels, .. } = self else { return None };
        let (namespace, labels) = (escaped(&key.namespace), escaped(labels));
        Some(format!("/api/v1/namespaces/{namespace}/pods?labelSelector={labels}&limit={PODS}"))
    }
}

pub(super) fn saved_of(set: &ContextSettings) -> Vec<Saved> {
    let unit = |of: &SavedChart| match of.unit.as_deref() {
        Some("perSecond") => Unit::PerSecond,
        Some("seconds") => Unit::Seconds,
        Some("percent") => Unit::Ratio,
        Some("bytes") => Unit::Bytes,
        Some("bytesPerSecond") => Unit::BytesPerSecond,
        Some("cores") => Unit::Cores,
        _ => Unit::Count,
    };
    set.charts.iter().map(|it| Saved { title: it.title.clone(), unit: unit(it) }).collect()
}

/// The autoscaler that scales it, of a namespace's.
pub(super) fn scaler_of(answer: &[u8], of: &WorkloadKey) -> Option<PodKey> {
    let list: Value = serde_json::from_slice(answer).ok()?;
    let items = list["items"].as_array()?;
    let is_its = |item: &&Value| {
        let target = &item["spec"]["scaleTargetRef"];
        target["kind"] == *of.kind && target["name"] == *of.name
    };
    let name = items.iter().find(is_its)?["metadata"]["name"].as_str()?;
    Some(PodKey::new(&of.namespace, name))
}

/// What its revisions are called, by the name of each and by the hash that its pods have.
pub(super) fn revisions(workload: &str, all: &[Revision]) -> BTreeMap<String, String> {
    let mut named = BTreeMap::new();
    for revision in all {
        let image = revision.images.first().map(|it| format!(" ({})", it.image));
        let called = format!("rev {}{}", revision.number, image.unwrap_or_default());
        let hash = revision.name.strip_prefix(workload).and_then(|it| it.strip_prefix('-'));
        named.extend(hash.map(|hash| (hash.to_owned(), called.clone())));
        named.insert(revision.name.clone(), called);
    }
    named
}

/// What was changed, as a mark on the charts.
pub(super) fn mark_of(entry: &Entry, zone: Zone) -> Option<Mark> {
    let at = entry.time?;
    let (tone, opens) = match entry.kind {
        Change::Warning => (Tone::Warning, Opens::Event),
        Change::Scale => (Tone::Quiet, Opens::History),
        Change::Rollback
        | Change::Restart
        | Change::Revision
        | Change::Update
        | Change::Created => (Tone::Change, Opens::History),
    };
    let count = if entry.count > 1 { format!(" ×{}", entry.count) } else { String::new() };
    let after = if entry.is_about { " or after" } else { "" };
    let title = format!("{}{count} at {}{after}", entry.title, zone.clock(at));
    let marker = Marker { id: entry.id.clone(), at, tone, title, detail: entry.detail.clone() };
    Some(Mark { marker, opens })
}

/// What happened to the object, of what its detail has read.
pub(super) fn happened(detail: &Detail, zone: Zone) -> Marks {
    let mut marks = Marks::default();
    if let Some(history) = detail.history() {
        marks.all = history.entries.iter().filter_map(|it| mark_of(it, zone)).collect();
        marks.has_events = true;
    }
    let events = detail.events();
    if events.read.is_some() {
        let of = |it: &overterm_kube_detail::events::Event| {
            let (is_warning, count, at) = (it.is_warning, it.count, it.at()?);
            let (reason, message) = (&*it.reason, &*it.message);
            Mark::of(&Happened { is_warning, reason, message, count, at }, zone)
        };
        marks.all.extend(events.all.iter().filter_map(of));
        marks.has_events = true;
    }
    marks
}

/// What is known besides the numbers.
pub(super) struct Known<'a> {
    pub facts: &'a Facts,
    pub found: Option<&'a Found>,
    pub revisions: BTreeMap<String, String>,
    pub view: Option<View>,
}

impl Known<'_> {
    /// A workload's pods that were measured last.
    pub(super) fn pods(&self, of: &WorkloadKey, polls: &Polls) -> Vec<PodKey> {
        let mut pods = Vec::new();
        for reading in polls.readings(&self.facts.sampled()) {
            if let Some(Sample::Pods(all)) = &reading.sample {
                pods.extend(all.keys().map(|it| {
                    let id = it.as_ref();
                    PodKey::new(id.namespace.unwrap_or(&of.namespace), id.name)
                }));
            }
        }
        pods.sort_unstable();
        pods
    }

    pub(super) fn sheet(&self, polls: &Polls, numbers: &Read) -> Sheet {
        let scaler_now = |key: &PodKey| {
            let readings = polls.readings(&Sampled::Scaler(key.clone()));
            match readings.first()?.sample.as_ref()? {
                Sample::Scaler(scaler) => Some(scaler.clone()),
                _ => None,
            }
        };
        match self.facts {
            Facts::Pod { key, containers, .. } => page::pod(key, containers, numbers),
            Facts::Scaler { key, stands } => {
                let now = scaler_now(key);
                page::scaler(key, now.as_ref().or(stands.as_ref()), numbers)
            }
            Facts::Node { name, machine } => page::node(name, machine, numbers),
            Facts::Namespace(name) => {
                page::namespace(name, self.found.and_then(|it| it.quota.as_ref()), numbers)
            }
            Facts::Workload { key, template, .. } => {
                let pods = self.pods(key, polls);
                let scaler = self.found.and_then(|it| it.scaler.as_ref());
                let stands = scaler.and_then(scaler_now);
                let scaler = scaler.map(|it| ScaledBy { name: &it.name, stands: stands.as_ref() });
                let of = page::Workload {
                    of: key,
                    template,
                    pods: &pods,
                    revisions: &self.revisions,
                    scaler,
                    view: self.view,
                };
                page::workload(&of, numbers)
            }
        }
    }

    pub(super) fn later(
        &self,
        later: Later,
        polls: &Polls,
        numbers: &Read,
        queries: &[Saved],
    ) -> Option<Group> {
        match (later, self.facts) {
            (Later::LargestPods, Facts::Node { name, .. }) => {
                Some(page::largest_pods(name, &polls.largest(name), numbers))
            }
            (Later::Machine, Facts::Node { name, .. }) => Some(page::machine(name, numbers)),
            (Later::Saved, Facts::Workload { key, .. }) => Some(page::saved(key, queries, numbers)),
            _ => None,
        }
    }
}

/// What a page asks of Prometheus: nothing where all of it is sampled.
pub(super) fn asked(subject: &Subject, source: Source, when: When) -> Vec<Asked> {
    let topics = page::topics(subject, source.back().is_some());
    if topics.is_empty() {
        return Vec::new();
    }
    vec![Asked { what: What::Page { subject: subject.clone(), topics, saved: Vec::new() }, when }]
}

pub(super) fn asked_later(subject: &Subject, later: Later, when: When, saved: &[String]) -> Asked {
    let saved = if later == Later::Saved { saved.to_vec() } else { Vec::new() };
    Asked { what: What::Page { subject: subject.clone(), topics: later.topics(), saved }, when }
}
