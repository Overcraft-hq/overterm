//! What changed an object, and when, the newest first: a workload's revisions, with their
//! images and restarts and rollbacks, how it was scaled, and what the cluster warned of, of
//! the object and of what it owns. Of any other kind, who wrote which of its fields last.
//!
//! Fields are said by their names, never by their values, but for images.

pub mod compare;
mod revision;
#[cfg(test)]
mod tests;

use std::cmp::Ordering;
use std::collections::HashSet;

pub use compare::{Change, Line, compare};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;
pub use revision::{Image, Revision};
use serde_json::Value;

use crate::JSON;
use crate::events::Event;
use crate::object::{Object, Place, asked, each, plural, text, time};

/// Where a kind's changes are told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A Deployment's, an Argo Rollout's.
    ReplicaSets,
    /// A StatefulSet's, a DaemonSet's.
    ControllerRevisions,
    /// Nowhere but in the object: who wrote it.
    Writers,
}

/// Kubernetes keeps 10 of a workload.
const REVISIONS: usize = 50;
/// As many changes are shown.
const MOST: usize = 100;

impl Source {
    pub fn of(place: &Place) -> Option<Self> {
        let kind = (&*place.kind.group, &*place.kind.resource);
        if place.namespace.is_some() {
            match kind {
                ("apps", "deployments") | ("argoproj.io", "rollouts") => {
                    return Some(Self::ReplicaSets);
                }
                ("apps", "statefulsets" | "daemonsets") => return Some(Self::ControllerRevisions),
                _ => {}
            }
        }
        // A Secret is never read. The others' changes are elsewhere: a CronJob's are its
        // runs, a namespace's what happened in it, a pod's its events.
        let is_elsewhere = matches!(
            kind,
            ("", "secrets" | "events" | "namespaces" | "pods" | "nodes")
                | ("events.k8s.io", "events")
                | ("apps", "replicasets")
                | ("batch", "jobs" | "cronjobs")
                | ("autoscaling", "horizontalpodautoscalers")
        );
        (!is_elsewhere).then_some(Self::Writers)
    }

    fn word(self) -> &'static str {
        if self == Self::ReplicaSets { "ReplicaSets" } else { "ControllerRevisions" }
    }

    /// The kinds whose warnings are looked through for what the object owns.
    pub(crate) fn owned(self) -> &'static [&'static str] {
        match self {
            Self::ReplicaSets => &["ReplicaSet", "Pod"],
            Self::ControllerRevisions => &["Pod"],
            Self::Writers => &[],
        }
    }

    /// Asks for the revisions. `None` where there are none to ask for, or none that can be
    /// told from others'.
    pub fn ask(self, object: &Object) -> Option<Ask> {
        let resource = match self {
            Self::ReplicaSets => "replicasets",
            Self::ControllerRevisions => "controllerrevisions",
            Self::Writers => return None,
        };
        let label = asked(&object.json()["spec"]["selector"])?.label?;
        let (namespace, label) = (escaped(object.namespace()?), escaped(&label));
        let all = format!("/apis/apps/v1/namespaces/{namespace}/{resource}");
        Some(Ask { path: format!("{all}?labelSelector={label}&limit={REVISIONS}"), accept: JSON })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    /// An older template made the newest again.
    Rollback,
    /// The template as it was, but for `restartedAt`.
    Restart,
    Revision,
    Update,
    Scale,
    Warning,
    Created,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    /// Milliseconds since 1970.
    pub time: Option<i64>,
    /// It was then or later: the ReplicaSet of a rollback is older than the rollback.
    pub is_about: bool,
    pub title: String,
    pub detail: Option<String>,
    pub count: i64,
    /// The revision that it made: [`compare`] says what is new in it.
    pub revision: Option<i64>,
}

impl Entry {
    fn new(id: String, kind: Kind, time: Option<i64>, title: impl Into<String>) -> Self {
        let title = title.into();
        Self { id, kind, time, is_about: false, title, detail: None, count: 1, revision: None }
    }
}

/// What was read of it so far.
#[derive(Clone, Debug, Default)]
pub struct History {
    pub entries: Vec<Entry>,
    /// The oldest first.
    pub revisions: Vec<Revision>,
    pub notes: Vec<String>,
}

/// What a history is made of, as it comes.
#[derive(Debug, Default)]
pub(crate) struct Reads {
    revisions: Vec<Revision>,
    events: Vec<Event>,
    notes: Vec<String>,
}

impl Reads {
    pub fn revisions(&mut self, source: Source, object: &Object, answer: Result<&[u8], &str>) {
        let word = source.word();
        let list = answer.and_then(|answer| {
            let list = serde_json::from_slice(answer).ok().filter(Value::is_object);
            list.ok_or("the answer is no list")
        });
        let list = match list {
            Ok(list) => list,
            Err(why) => return self.notes.push(format!("Its {word} couldn't be read: {why}")),
        };
        self.revisions = Revision::all(source, &list, object.uid());
        if text(&list["metadata"]["continue"]).is_some() {
            self.notes.push(format!(
                "More than {REVISIONS} {word} match its selector: only {REVISIONS} were read."
            ));
        }
    }

    pub fn events(&mut self, answer: Result<&[u8], &str>) {
        let read = answer.and_then(|it| crate::events::read(it).ok_or("the answer is no list"));
        match read {
            Ok((events, _)) => self.events.extend(events),
            Err(why) => self.notes.push(format!("Its events couldn't be read: {why}")),
        }
    }

    /// The warnings about every object of `kind` in the namespace: those of what it owns
    /// stay. Asked for when the revisions are there, whose names tell whose a pod is.
    pub fn warnings(&mut self, kind: &str, object: &Object, answer: Result<&[u8], &str>) {
        let read = answer.and_then(|it| crate::events::read(it).ok_or("the answer is no list"));
        let (events, is_more) = match read {
            Ok(read) => read,
            Err(why) => {
                return self
                    .notes
                    .push(format!("Warnings about its {kind}s couldn't be read: {why}"));
            }
        };
        let sets: HashSet<_> = self.revisions.iter().map(|it| &*it.name).collect();
        let own = events.into_iter().filter(|it| owns(object.kind(), object.name(), &sets, it));
        self.events.extend(own);
        if is_more {
            let (most, namespace) = (crate::events::MOST, object.namespace().unwrap_or(""));
            self.notes.push(format!(
                "More than {most} warnings about {kind}s in {namespace}: only {most} were read."
            ));
        }
    }

    pub fn history(&self, source: Source, object: &Object) -> History {
        let mut entries = Vec::new();
        let mut notes = self.notes.clone();
        if source == Source::Writers {
            written(object, &mut entries);
            if object.writers.is_empty() {
                let known = "only its creation and its events are known.";
                notes.push(format!("It carries no managedFields: {known}"));
            }
        }
        revised(&self.revisions, &mut entries);
        told(object.kind(), &self.events, self.revisions.last().map(|it| &*it.name), &mut entries);
        entries.sort_by(newest);
        if let Some(older) = entries.len().checked_sub(MOST).filter(|it| *it > 0) {
            entries.truncate(MOST);
            let older = plural(older, "older change");
            notes.push(format!("{older} left out: the newest {MOST} are shown."));
        }
        History { entries, revisions: self.revisions.clone(), notes }
    }
}

/// What `answer`, the revisions that [`Source::ask`] asks for, says by itself.
pub fn changes(source: Source, object: &Object, answer: &[u8]) -> History {
    let mut reads = Reads::default();
    reads.revisions(source, object, Ok(answer));
    reads.history(source, object)
}

/// One without a time comes last; of the same time, what was done before what came of it.
fn newest(a: &Entry, b: &Entry) -> Ordering {
    b.time.cmp(&a.time).then(a.kind.cmp(&b.kind))
}

fn written(object: &Object, entries: &mut Vec<Entry>) {
    if let Some(at) = time(&object.json()["metadata"]["creationTimestamp"]) {
        let mut entry = Entry::new("created".into(), Kind::Created, Some(at), "Created");
        entry.detail = Some(format!("{}/{}", object.kind().to_lowercase(), object.name()));
        entries.push(entry);
    }
    for (at, writer) in object.writers.iter().enumerate() {
        let verb = if writer.is_applied { "Applied" } else { "Updated" };
        let title =
            match writer.part.as_deref().map(|part| part.split_at(part.ceil_char_boundary(1))) {
                Some((first, rest)) => {
                    let (first, verb) = (first.to_uppercase(), verb.to_lowercase());
                    format!("{first}{rest} {verb} by {}", writer.manager)
                }
                None => format!("{verb} by {}", writer.manager),
            };
        let mut entry = Entry::new(format!("writer/{at}"), Kind::Update, writer.time, title);
        entry.detail =
            (!writer.fields.is_empty()).then(|| format!("Its fields: {}", some(&writer.fields, 4)));
        entries.push(entry);
    }
}

pub(crate) fn revised(revisions: &[Revision], entries: &mut Vec<Entry>) {
    let mut latest = None;
    for (at, revision) in revisions.iter().enumerate() {
        let before = at.checked_sub(1).map(|at| &revisions[at]);
        let (kind, title, detail) = revision.since(before);
        let time = revision.created.max(revision.created.and(latest));
        latest = latest.max(time);
        entries.push(Entry {
            is_about: time != revision.created,
            detail,
            revision: Some(revision.number),
            ..Entry::new(format!("revision/{}", revision.number), kind, time, title)
        });
    }
}

/// `a, b, c and 4 more`.
fn some(names: &[String], most: usize) -> String {
    let shown = names[..names.len().min(most)].join(", ");
    match names.len().saturating_sub(most) {
        0 => shown,
        more => format!("{shown} and {more} more"),
    }
}

/// What the events tell: warnings, and how it was scaled, as each controller says it.
pub(crate) fn told(owner: &str, events: &[Event], newest: Option<&str>, entries: &mut Vec<Entry>) {
    let is_scaling = |it: &&Event| !it.is_warning && it.reason == "ScalingReplicaSet";
    let scaling: Vec<_> = events.iter().filter(is_scaling).collect();
    for event in events {
        let (kind, title) = if event.is_warning {
            (Kind::Warning, event.reason.clone())
        } else if is_scaling(&event) && matches!(owner, "Deployment" | "Rollout") {
            let is_step = is_step(event, &scaling, newest);
            (Kind::Scale, if is_step { "Rollout step" } else { "Scaled" }.to_owned())
        } else if let Some(title) = pod_of_set(event).filter(|_| owner == "StatefulSet") {
            (Kind::Scale, title)
        } else {
            continue;
        };
        let is_own = event.name.is_empty() || event.kind == owner;
        let about = if is_own || !event.is_warning {
            String::new()
        } else {
            format!("{}/{}: ", event.kind.to_lowercase(), event.name)
        };
        entries.push(Entry {
            detail: Some(format!("{about}{}", event.message)),
            count: event.count,
            ..Entry::new(format!("event/{}", event.id), kind, event.at(), title)
        });
    }
}

/// `Scaled up replica set web-7d9f8c from 1 to 2`, or a Rollout's `ReplicaSet web-7d9f8c`.
fn scaled(message: &str) -> Option<&str> {
    let after = ["replica set ", "ReplicaSet "].iter().find_map(|it| message.split_once(it))?.1;
    after.split_whitespace().next()
}

/// A rollout moves pods from one ReplicaSet to another: an older one is scaled, or the
/// newest while another is, within these.
const TOGETHER: i64 = 600_000;

fn is_step(event: &Event, scaling: &[&Event], newest: Option<&str>) -> bool {
    let Some(set) = scaled(&event.message) else { return false };
    if newest.is_some_and(|newest| newest != set) {
        return true;
    }
    let Some(at) = event.at() else { return false };
    scaling.iter().any(|other| {
        let is_near = |it: Option<i64>| it.is_some_and(|it| (it - at).abs() <= TOGETHER);
        scaled(&other.message).is_some_and(|it| it != set)
            && (is_near(other.first) || is_near(other.last))
    })
}

/// `create Pod db-2 in StatefulSet db successful`. A pod that is replaced says the same.
fn pod_of_set(event: &Event) -> Option<String> {
    let mut words = event.message.split_whitespace();
    let done = match (&*event.reason, words.next()?, words.next()?) {
        ("SuccessfulCreate", "create", "Pod") => "created",
        ("SuccessfulDelete", "delete", "Pod") => "deleted",
        _ => return None,
    };
    Some(format!("Pod {done}: {}", words.next()?))
}

/// Whether an event is about what a workload owns, told by the name: its ReplicaSets,
/// which are known, and pods with a suffix as the controller makes one.
fn owns(kind: &str, name: &str, sets: &HashSet<&str>, event: &Event) -> bool {
    let is_of_sets = matches!(kind, "Deployment" | "Rollout");
    if event.kind == "ReplicaSet" {
        return is_of_sets && sets.contains(&*event.name);
    }
    let Some((stem, suffix)) = event.name.rsplit_once('-').filter(|_| event.kind == "Pod") else {
        return false;
    };
    let is_made = suffix.len() == 5
        && suffix.bytes().all(|it| it.is_ascii_digit() || it.is_ascii_lowercase());
    let is_number = !suffix.is_empty() && suffix.bytes().all(|it| it.is_ascii_digit());
    match kind {
        "StatefulSet" => stem == name && is_number,
        "DaemonSet" => stem == name && is_made,
        _ => is_of_sets && sets.contains(stem) && is_made,
    }
}

/// The items that `owner` owns.
fn owned<'a>(list: &'a Value, owner: Option<&'a str>) -> impl Iterator<Item = &'a Value> {
    let is_owned = move |item: &&Value| {
        let mut owners = each(&item["metadata"]["ownerReferences"]);
        owner.is_none_or(|owner| owners.any(|it| it["uid"] == owner))
    };
    each(&list["items"]).take(REVISIONS).filter(is_owned)
}
