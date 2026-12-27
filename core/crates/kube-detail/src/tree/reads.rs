//! Which lists a tree is made of, and what came of them.

use std::collections::BTreeMap;

use overterm_kube_rows::ask::{Ask, Listing};
use overterm_kube_rows::discovery::{Discovery, Stands, Verb};
use overterm_kube_rows::kind::{Kind, escaped};
use serde_json::Value;
use serde_json::value::RawValue;

use super::{Root, uses};
use crate::JSON;
use crate::object::{asked, each, name, strip, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum What {
    ReplicaSets,
    Pods,
    Jobs,
    Services,
    Ingresses,
    Routes,
    ConfigMaps,
    Secrets,
    Claims,
    Accounts,
}

impl What {
    /// Its group, its resource, and one of it.
    fn place(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::ReplicaSets => ("apps", "replicasets", "ReplicaSet"),
            Self::Pods => ("", "pods", "pod"),
            Self::Jobs => ("batch", "jobs", "Job"),
            Self::Services => ("", "services", "Service"),
            Self::Ingresses => ("networking.k8s.io", "ingresses", "Ingress"),
            Self::Routes => ("gateway.networking.k8s.io", "httproutes", "HTTPRoute"),
            Self::ConfigMaps => ("", "configmaps", "ConfigMap"),
            Self::Secrets => ("", "secrets", "Secret"),
            Self::Claims => ("", "persistentvolumeclaims", "PersistentVolumeClaim"),
            Self::Accounts => ("", "serviceaccounts", "ServiceAccount"),
        }
    }

    fn words(self) -> String {
        let one = self.place().2;
        if one.ends_with('s') { format!("{one}es") } else { format!("{one}s") }
    }

    /// Whether only names are asked for, by a Table and nothing else.
    fn is_names(self) -> bool {
        matches!(self, Self::ConfigMaps | Self::Secrets | Self::Claims | Self::Accounts)
    }

    fn most(self) -> usize {
        if self == Self::Pods { 200 } else { 500 }
    }

    /// Where the cluster serves it; before that is known, where every cluster does.
    fn kind(self, discovery: Option<&Discovery>) -> Option<Kind> {
        let (group, resource, _) = self.place();
        let usual = Kind::new(group, "v1", resource, true);
        match discovery.map(|it| it.stands(&usual)) {
            Some(Stands::Served(it)) => it.verbs.has(Verb::List).then(|| it.kind.clone()),
            Some(Stands::Gone) => None,
            Some(Stands::Unknown) | None => (self != Self::Routes).then_some(usual),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Read {
    pub what: What,
    kind: Kind,
    namespace: String,
    label: Option<String>,
}

impl Read {
    pub fn ask(&self) -> Ask {
        let listing = Listing::new(self.kind.clone(), Some(&self.namespace));
        let most = self.what.most();
        if self.what.is_names() {
            return listing.first(most);
        }
        let label = self.label.as_ref().map(|it| format!("&labelSelector={}", escaped(it)));
        let all = self.kind.path(Some(&self.namespace));
        Ask { path: format!("{all}?limit={most}{}", label.unwrap_or_default()), accept: JSON }
    }
}

/// The names of a Table, each with what its row says of it.
#[derive(Debug, Default)]
pub(super) struct Names {
    pub states: BTreeMap<String, String>,
    pub is_cut: bool,
}

#[derive(Debug, Default)]
pub(crate) struct Objects {
    pub items: Vec<Value>,
    pub is_cut: bool,
}

/// What was read, as it comes.
#[derive(Debug, Default)]
pub(crate) struct Reads {
    objects: BTreeMap<What, Objects>,
    names: BTreeMap<What, Names>,
    pub notes: Vec<String>,
}

/// How many of a CronJob's newest Jobs are followed to their pods, and how many Services of
/// a route.
const JOBS: usize = 5;
const SERVICES: usize = 10;

/// What the object itself says is to be read. No more than it can use: a pod that names no
/// ConfigMap has none listed.
pub(crate) fn first(root: Root, object: &Value, discovery: Option<&Discovery>) -> Vec<Read> {
    let label = |selector: &Value| asked(selector)?.label;
    let own = label(&object["spec"]["selector"]);
    let mut wanted = Vec::new();
    match root {
        Root::Deployment => wanted.extend(
            own.into_iter()
                .flat_map(|it| [(What::ReplicaSets, Some(it.clone())), (What::Pods, Some(it))]),
        ),
        Root::StatefulSet | Root::DaemonSet | Root::ReplicaSet | Root::Job | Root::Service => {
            wanted.extend(own.map(|it| (What::Pods, Some(it))));
        }
        Root::CronJob => wanted.push((What::Jobs, None)),
        Root::Ingress | Root::Route => wanted.push((What::Services, None)),
        Root::Pod => {}
    }
    match root {
        Root::Ingress if !uses::certificates(object).is_empty() => {
            wanted.push((What::Secrets, None));
        }
        Root::Ingress | Root::Route => {}
        Root::Service => wanted.extend([(What::Ingresses, None), (What::Routes, None)]),
        _ => {
            let uses = uses::all(&uses::template(root, object)["spec"]);
            let is_used = |kind: &str| uses.iter().any(|it| it.kind == kind);
            let is_claiming = !uses::claims(root, object).is_empty();
            for (is_wanted, what) in [
                (is_used("ConfigMap"), What::ConfigMaps),
                (is_used("Secret"), What::Secrets),
                (is_used("PersistentVolumeClaim") || is_claiming, What::Claims),
                (is_used("ServiceAccount"), What::Accounts),
                (true, What::Services),
                (true, What::Ingresses),
                (true, What::Routes),
            ] {
                if is_wanted {
                    wanted.push((what, None));
                }
            }
        }
    }
    all(object, wanted, discovery)
}

fn all(
    object: &Value,
    wanted: Vec<(What, Option<String>)>,
    discovery: Option<&Discovery>,
) -> Vec<Read> {
    let Some(namespace) = object["metadata"]["namespace"].as_str() else { return Vec::new() };
    let read = |(what, label): (What, Option<String>)| {
        Some(Read { what, kind: what.kind(discovery)?, namespace: namespace.into(), label })
    };
    wanted.into_iter().filter_map(read).collect()
}

impl Reads {
    /// What the first lists lead to: the pods of a CronJob's Jobs, and of the Services that
    /// a rule sends to.
    pub fn second(&self, root: Root, object: &Value, discovery: Option<&Discovery>) -> Vec<Read> {
        let selectors: Vec<_> = match root {
            Root::CronJob => {
                self.jobs(object).into_iter().take(JOBS).map(|it| &it["spec"]["selector"]).collect()
            }
            Root::Ingress | Root::Route => {
                let kind = if root == Root::Ingress { "Ingress" } else { "HTTPRoute" };
                let backends = uses::backends(kind, object);
                self.items(What::Services)
                    .filter(|it| backends.iter().any(|to| to.service == name(it)))
                    .take(SERVICES)
                    .map(|it| &it["spec"]["selector"])
                    .collect()
            }
            _ => return Vec::new(),
        };
        let mut wanted = Vec::new();
        for label in selectors.into_iter().filter_map(|it| asked(it)?.label) {
            let one = (What::Pods, Some(label));
            if !wanted.contains(&one) {
                wanted.push(one);
            }
        }
        all(object, wanted, discovery)
    }

    /// A CronJob's, the newest first.
    pub(super) fn jobs(&self, owner: &Value) -> Vec<&Value> {
        let mut jobs: Vec<_> = self.items(What::Jobs).filter(|it| is_owned(it, owner)).collect();
        let created = |it: &&Value| it["metadata"]["creationTimestamp"].as_str().map(str::to_owned);
        jobs.sort_by_key(|it| std::cmp::Reverse(created(it)));
        jobs
    }

    pub(crate) fn list(&self, what: What) -> Option<&Objects> {
        self.objects.get(&what)
    }

    pub(super) fn items(&self, what: What) -> impl Iterator<Item = &Value> {
        self.objects.get(&what).into_iter().flat_map(|it| &it.items)
    }

    pub(super) fn names(&self, what: What) -> Option<&Names> {
        self.names.get(&what)
    }

    pub fn failed(&mut self, read: &Read, why: &str) {
        let (words, namespace) = (read.what.words(), &read.namespace);
        self.notes.push(format!("The {words} in {namespace} couldn't be listed: {why}"));
    }

    pub fn came(&mut self, read: &Read, answer: &[u8]) {
        let is_whole =
            if read.what.is_names() { self.named(read, answer) } else { self.listed(read, answer) };
        let (words, namespace) = (read.what.words(), &read.namespace);
        match is_whole {
            None => self.notes.push(format!(
                "The {words} in {namespace} couldn't be read: the answer is no such list."
            )),
            Some(true) => {}
            Some(false) => {
                let most = read.what.most();
                self.notes.push(format!(
                    "More than {most} {words} in {namespace}: only {most} were read."
                ));
            }
        }
    }

    /// Whether these were all; `None` when it is no list.
    fn listed(&mut self, read: &Read, answer: &[u8]) -> Option<bool> {
        let mut list: Value = serde_json::from_slice(answer).ok().filter(Value::is_object)?;
        let is_cut = text(&list["metadata"]["continue"]).is_some();
        let Value::Array(items) = list["items"].take() else { return None };
        let objects = self.objects.entry(read.what).or_default();
        objects.is_cut |= is_cut;
        for mut item in items {
            strip(&mut item);
            let is_new = !objects.items.iter().any(|it| name(it) == name(&item));
            if is_new && !name(&item).is_empty() {
                objects.items.push(item);
            }
        }
        Some(!is_cut)
    }

    /// Anything but a Table is dropped unread: it would be whole objects.
    fn named(&mut self, read: &Read, answer: &[u8]) -> Option<bool> {
        let fields: BTreeMap<String, &RawValue> = serde_json::from_slice(answer).ok()?;
        if fields.get("kind")?.get() != "\"Table\"" {
            return None;
        }
        drop(fields);
        let listing = Listing::new(read.kind.clone(), Some(&read.namespace));
        let table = listing.reader().read(answer, None).ok()?;
        let state = match read.what {
            What::Secrets => table.columns.find("Type"),
            What::Claims => table.columns.find("Status"),
            _ => None,
        };
        let names = self.names.entry(read.what).or_default();
        names.is_cut |= table.next.is_some();
        names.states.extend(table.rows.iter().map(|row| {
            let state = state.map(|at| row.cell(at).text.to_owned());
            (row.name().to_owned(), state.unwrap_or_default())
        }));
        Some(table.next.is_none())
    }
}

pub(crate) fn is_owned(object: &Value, owner: &Value) -> bool {
    let uid = &owner["metadata"]["uid"];
    uid.is_string() && each(&object["metadata"]["ownerReferences"]).any(|it| it["uid"] == *uid)
}
