//! `k8s_why`: what there is to know of something that fails, read once and put together as
//! what a person hands to an agent from the page is.
//!
//! What couldn't be read is said, and the rest is answered all the same.

mod gitops;
mod template;
mod trouble;
mod words;

use std::time::Duration;

use overterm_bridge::{Call, ToolError};
use overterm_kube_detail::object::{Object, selector};
use overterm_kube_gitops::object::Role;
use overterm_kube_rows::ask::Listing;
use overterm_kube_rows::discovery::Served;
use overterm_kube_rows::kind::{Kind, escaped};
use serde_json::Value;

use crate::Agents;
use crate::describe::events_said;
use crate::logs::Query;
use crate::place::{Place, is_name, name, needs, text};
use crate::reads::{Failed, Read, api, pods, selectors};
use crate::rollout::{REVISION, is_owned};
use crate::text::{Masker, each, finished, said, whole};
pub(crate) use gitops::role;
use trouble::Trouble;

/// So long each read may take. None of them is worth more than the others' answers.
const WAITS: Duration = Duration::from_secs(10);
/// And what it uses, which often nobody can say.
const USAGE: Duration = Duration::from_secs(8);
/// So many lines of a log, and so much of it is asked for.
const TAIL: usize = 60;
const LOG: usize = 256 << 10;
const SETS: usize = 100;
const NODES: usize = 50;

const KINDS: &str = "k8s_why is a pod's, a Deployment's, or an Argo CD or Flux object's: “kind” \
                     is pod, deployment, application, applicationset, kustomization or \
                     helmrelease.";

enum Asked {
    Pod,
    Deployment,
    GitOps(Role),
}

impl Asked {
    fn of(kind: &str) -> Option<Self> {
        Some(match &*kind.to_lowercase() {
            "pod" | "pods" | "po" => Self::Pod,
            "deployment" | "deployments" | "deploy" | "deployments.apps" => Self::Deployment,
            kind => Self::GitOps(role(kind)?),
        })
    }
}

/// What is told, as it comes together.
struct Brief<'a> {
    place: &'a Place,
    call: &'a Call,
    question: String,
    text: String,
    parts: Vec<(String, String)>,
    /// What couldn't be read, and why.
    notes: Vec<String>,
}

impl Agents {
    pub(crate) fn why(&self, call: &Call) -> Result<String, ToolError> {
        const TOOL: &str = "k8s_why";
        let kind = text(call, "kind").unwrap_or("pod");
        let kind = Asked::of(kind).ok_or_else(|| ToolError::arguments(KINDS))?;
        let mut place = self.place(call)?;
        place.waits = WAITS;
        let hint = "a failing pod's, Deployment's, or Argo CD or Flux object's name, from \
                    k8s_get or k8s_gitops";
        let named = name(needs(call, TOOL, "name", hint)?, "an object's")?;
        let namespace = place.needs_namespace(TOOL)?;
        match kind {
            Asked::Pod => self.why_pod(call, &place, namespace, named),
            Asked::Deployment => self.why_deployment(call, &place, namespace, named),
            Asked::GitOps(role) => self.why_gitops(call, &place, role, namespace, named),
        }
    }

    fn why_pod(
        &self,
        call: &Call,
        place: &Place,
        namespace: &str,
        named: &str,
    ) -> Result<String, ToolError> {
        let object = place.object(call, &pods(), Some(namespace), named)?;
        let pod = object.json();
        let Some(trouble) = Trouble::of_pod(pod) else {
            let phase = said(&pod["status"]["phase"]).unwrap_or("unknown");
            return Ok(place.fine(&format!("pod/{named} isn't failing: {phase}.")));
        };
        let mut brief =
            Brief::new(place, call, trouble.question(&format!("pod {namespace}/{named}")));

        let (mut owners, mut last) = (Vec::new(), None);
        let mut at = object.clone();
        // A pod's ReplicaSet and that one's Deployment, a Job and its CronJob.
        for _ in 0..2 {
            let Some(owner) = controller(at.json()) else { break };
            let what = format!("{} {}", owner.kind, owner.name);
            owners.push(what.clone());
            if owner.kind == "Secret" {
                brief.notes.push(format!("its owner {what} (a Secret is never read)"));
                break;
            }
            match self.owner(call, place, namespace, &owner) {
                Ok(object) => {
                    if object.json()["spec"]["template"].is_object() {
                        last = Some((what, object.clone()));
                    }
                    at = object;
                }
                Err(why) => {
                    brief.unread(&format!("its owner {what}"), why)?;
                    break;
                }
            }
            if owner.kind == "Deployment" {
                break;
            }
        }

        let mut masker = Masker::of(pod);
        if let Some((_, owner)) = &last {
            masker = masker.and(owner.json());
        }
        let at = place.words();
        brief.text = words::pod(pod, &trouble, (&at, &place.context.name), &owners);
        brief.events("events", "Pod", &object, "its events")?;
        let usage = self.usage_of(call, place, &object, trouble.container())?;
        brief.part("usage", usage);
        brief.logs(pod, &trouble, &masker, None)?;
        if trouble == Trouble::Pending {
            brief.scheduling(pod)?;
        }
        if let Some((what, owner)) = &last {
            brief.part("pod template", template::whole(&owner.json()["spec"]["template"], what));
            if owner.kind() == "Deployment" {
                let sets = brief.sets(owner)?;
                brief.changes(&sets);
            }
        }
        Ok(brief.said(&masker))
    }

    fn why_deployment(
        &self,
        call: &Call,
        place: &Place,
        namespace: &str,
        named: &str,
    ) -> Result<String, ToolError> {
        let kind = api("apps", "v1", "deployments", "Deployment", "deployment");
        let object = place.object(call, &kind, Some(namespace), named)?;
        let json = object.json();
        let Some(trouble) = Trouble::of_deployment(json) else {
            let why = format!("deploy/{named} is rolled out and available: nothing to ask about.");
            return Ok(place.fine(&why));
        };
        let question = trouble.question(&format!("deployment {namespace}/{named}"));
        let mut brief = Brief::new(place, call, question);
        let mut masker = Masker::of(json);

        let sets = brief.sets(&object)?;
        for set in sets.iter() {
            masker = masker.and(set.json());
        }
        let at = place.words();
        let of = (&*at, &*place.context.name);
        let (current, previous) = (sets.current.as_ref(), sets.previous.as_ref());
        let json_of = (current.map(Object::json), previous.map(Object::json));
        brief.text = words::deployment(json, &trouble, of, json_of);
        brief.events("events", "Deployment", &object, "its events")?;
        if let Some(set) = current {
            brief.events("ReplicaSet events", "ReplicaSet", set, "its ReplicaSet's events")?;
        }

        if let Some(failing) = brief.pods(&object, current)? {
            match place.object(call, &pods(), Some(namespace), &failing) {
                Ok(pod) => {
                    masker = masker.and(pod.json());
                    brief.first_failing(&failing, pod.json(), &masker)?;
                }
                Err(why) => brief.unread(&format!("pod {failing}"), why)?,
            }
        }
        let template = &json["spec"]["template"];
        brief.part("pod template", template::whole(template, &format!("deploy/{named}")));
        brief.changes(&sets);
        Ok(brief.said(&masker))
    }

    /// What a pod uses, if that is told soon.
    fn usage_of(
        &self,
        call: &Call,
        place: &Place,
        pod: &Object,
        container: Option<&str>,
    ) -> Result<Option<String>, ToolError> {
        let place = Place {
            context: place.context.clone(),
            scope: place.scope.clone(),
            ways: place.ways.clone(),
            waits: USAGE,
        };
        self.usage_of_pod(call, &place, pod, container)
    }

    /// The object that `owner` names, which never is a Secret.
    fn owner(&self, call: &Call, place: &Place, namespace: &str, owner: &Owner) -> Read<Object> {
        let group = owner.version.rsplit_once('/').map_or("", |it| it.0);
        let known = USUAL.iter().find(|it| (it.0, it.2) == (group, &*owner.kind));
        let kind = match known {
            Some((group, plural, kind)) => api(group, "v1", plural, kind, &kind.to_lowercase()),
            None => {
                let discovery = self.discovery(call, place)?;
                let is_it = |it: &&Served| it.kind.group == group && it.name == owner.kind;
                let found = discovery.kinds().iter().find(is_it).cloned();
                found.ok_or_else(|| Failed::Said("its kind isn't served here".into()))?
            }
        };
        if !is_name(&owner.name) {
            return Err(Failed::Said("its name is none".into()));
        }
        let namespace = kind.kind.namespaced.then_some(namespace);
        place.object(call, &kind, namespace, &owner.name)
    }
}

/// What makes pods, and what makes that: groups, plurals and kinds.
const USUAL: [(&str, &str, &str); 6] = [
    ("apps", "replicasets", "ReplicaSet"),
    ("apps", "deployments", "Deployment"),
    ("apps", "statefulsets", "StatefulSet"),
    ("apps", "daemonsets", "DaemonSet"),
    ("batch", "jobs", "Job"),
    ("batch", "cronjobs", "CronJob"),
];

struct Owner {
    version: String,
    kind: String,
    name: String,
}

/// Which object made this one.
fn controller(object: &Value) -> Option<Owner> {
    let all = || each(&object["metadata"]["ownerReferences"]);
    let owner = all().find(|it| it["controller"] == true).or_else(|| all().next())?;
    let of = |key: &str| said(&owner[key]).map(ToOwned::to_owned);
    Some(Owner { version: of("apiVersion")?, kind: of("kind")?, name: of("name")? })
}

/// A Deployment's ReplicaSets: what it wants now, and what it wanted before.
#[derive(Default)]
struct Sets {
    current: Option<Object>,
    previous: Option<Object>,
}

impl Sets {
    fn iter(&self) -> impl Iterator<Item = &Object> {
        self.current.iter().chain(&self.previous)
    }

    fn of(items: Vec<Value>, deployment: &Object) -> Self {
        let revision = |it: &Value| whole(&it["metadata"]["annotations"][REVISION]);
        let own = items.into_iter().filter(|it| is_owned(it, deployment));
        let mut sets: Vec<_> = own.filter_map(|it| Some((revision(&it)?, it))).collect();
        sets.sort_by_key(|it| std::cmp::Reverse(it.0));
        let now = revision(deployment.json());
        let at = sets.iter().position(|it| Some(it.0) == now).unwrap_or(0);
        let mut sets = sets.into_iter().skip(at).filter_map(|(_, mut it)| {
            // The items of a list don't say what they are.
            it["kind"] = "ReplicaSet".into();
            it["apiVersion"] = "apps/v1".into();
            Object::of(it).ok()
        });
        Self { current: sets.next(), previous: sets.next() }
    }
}

impl Place {
    /// `context acme-dev (read-only for Overterm)`: where it is, within a sentence.
    fn words(&self) -> String {
        let name = &self.context.name;
        match () {
            () if self.context.is_production() => {
                format!("PRODUCTION context {name} (read only: change nothing there)")
            }
            () if self.context.is_writable() => format!("context {name}"),
            () => format!("context {name} (read-only for Overterm)"),
        }
    }

    fn fine(&self, why: &str) -> String {
        finished(&format!("{}\n{why}", self.header(None)))
    }
}

impl<'a> Brief<'a> {
    fn new(place: &'a Place, call: &'a Call, question: String) -> Self {
        let (text, parts, notes) = Default::default();
        Self { place, call, question, text, parts, notes }
    }

    fn part(&mut self, title: impl Into<String>, text: Option<String>) {
        self.parts.extend(text.map(|it| (title.into(), it)));
    }

    /// The rest goes on without it, unless nobody waits any more.
    fn unread(&mut self, what: &str, why: Failed) -> Result<(), ToolError> {
        let why = match why {
            Failed::GivenUp(_) => return Err(why.into()),
            Failed::Late(waits) => format!("no answer in {} seconds", waits.as_secs()),
            why => why.to_string(),
        };
        self.notes.push(format!("{what} ({})", why.trim_end_matches('.')));
        Ok(())
    }

    fn events(
        &mut self,
        title: &str,
        kind: &str,
        object: &Object,
        what: &str,
    ) -> Result<(), ToolError> {
        let (namespace, name) = (object.namespace(), object.name());
        match self.place.events_of(self.call, kind, namespace, name, object.uid()) {
            Ok(events) => {
                let short =
                    if kind == "Deployment" { "deploy".into() } else { kind.to_lowercase() };
                let about = format!("{short}/{name}");
                self.part(title, Some(events_said(&events, &about, self.place.now())));
                Ok(())
            }
            Err(why) => self.unread(what, why),
        }
    }

    /// Those containers' that tell the most. `of`: whose they are, where the brief is about
    /// something else.
    fn logs(
        &mut self,
        pod: &Value,
        trouble: &Trouble,
        masker: &Masker,
        of: Option<&str>,
    ) -> Result<(), ToolError> {
        let id = &pod["metadata"];
        let (Some(namespace), Some(name)) = (said(&id["namespace"]), said(&id["name"])) else {
            return Ok(());
        };
        for (container, is_previous) in words::logs_of(pod, trouble) {
            let since = None;
            let (tail, bytes) = (TAIL, LOG);
            let query = Query { namespace, pod: name, container, is_previous, tail, since, bytes };
            let which = if is_previous { "previous log" } else { "log" };
            match self.place.log(self.call, &query) {
                Ok(read) => {
                    let mask = |line: &str| masker.mask(line);
                    let log = words::log(&read, (container, is_previous), LOG, mask);
                    let title = match of {
                        Some(of) => format!("log of {of}"),
                        None => format!("{which} of {container}"),
                    };
                    let log = log.map(|it| match of {
                        Some(of) => format!("Pod {of}. {it}"),
                        None => it,
                    });
                    self.part(title, log);
                }
                Err(why) => self.unread(&format!("the {which} of {container}"), why)?,
            }
        }
        Ok(())
    }

    fn scheduling(&mut self, pod: &Value) -> Result<(), ToolError> {
        let path = format!("/api/v1/nodes?limit={NODES}");
        let nodes = match self.place.items(self.call, path) {
            Ok((nodes, _)) => Ok(nodes),
            Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
            Err(why) => Err(why.to_string()),
        };
        self.part("scheduling", Some(words::scheduling(pod, &nodes)));
        Ok(())
    }

    fn sets(&mut self, deployment: &Object) -> Result<Sets, ToolError> {
        let picks = selector(&deployment.json()["spec"]["selector"]);
        let Some(picks) = picks else { return Ok(Sets::default()) };
        let path = Kind::new("apps", "v1", "replicasets", true).path(deployment.namespace());
        let path = format!("{path}?labelSelector={}&limit={SETS}", escaped(&picks));
        match self.place.items(self.call, path) {
            Ok((items, _)) => Ok(Sets::of(items, deployment)),
            Err(why) => {
                self.unread("its ReplicaSets", why)?;
                Ok(Sets::default())
            }
        }
    }

    fn changes(&mut self, sets: &Sets) {
        let Some(current) = &sets.current else { return };
        let template = |it: &'_ Object| it.json()["spec"]["template"].clone();
        let text = match &sets.previous {
            Some(previous) => template::changes(
                (&template(previous), previous.name()),
                (&template(current), current.name()),
            ),
            None => format!(
                "No previous ReplicaSet: ReplicaSet {} is the Deployment's only revision kept.",
                current.name()
            ),
        };
        self.part("template diff", Some(text));
    }

    /// The pods of what a Deployment wants now, and the first of them that is in trouble.
    fn pods(
        &mut self,
        deployment: &Object,
        set: Option<&Object>,
    ) -> Result<Option<String>, ToolError> {
        let picks = selector(&deployment.json()["spec"]["selector"]);
        let Some(mut picks) = picks else { return Ok(None) };
        let of = match set {
            Some(set) => {
                let hash = said(&set.json()["metadata"]["labels"]["pod-template-hash"]);
                picks += &hash.map(|it| format!(",pod-template-hash={it}")).unwrap_or_default();
                format!("ReplicaSet {}", set.name())
            }
            None => format!("deploy/{}", deployment.name()),
        };
        let listing = Listing::new(Kind::pods(), deployment.namespace());
        match self.place.rows(self.call, &listing.of(selectors(Some(&picks), None)), 500) {
            Ok(table) => {
                let Some((text, failing)) = words::pods(&table, &of) else { return Ok(None) };
                self.part("pods", Some(text));
                Ok(failing)
            }
            Err(why) => self.unread("its pods", why).map(|()| None),
        }
    }

    fn first_failing(&mut self, name: &str, pod: &Value, masker: &Masker) -> Result<(), ToolError> {
        let Some(trouble) = Trouble::of_pod(pod) else { return Ok(()) };
        let reason = trouble.reason();
        let mut lines = vec![format!("Pod {name}, the first of them failing: {reason}.")];
        for (key, role) in [("initContainers", "Init container"), ("containers", "Container")] {
            for one in each(&pod["spec"][key]) {
                let status = trouble::statuses(pod).find(|it| it["name"] == one["name"]);
                lines.extend(words::container(one, status, role));
            }
        }
        self.part(format!("pod/{name}"), Some(lines.join("\n")));
        if trouble == Trouble::Pending {
            self.scheduling(pod)?;
        }
        self.logs(pod, &trouble, masker, Some(name))
    }

    fn said(self, masker: &Masker) -> String {
        let mut text = format!("Question: {}\n\n{}", self.question, self.text);
        if !self.notes.is_empty() {
            let notes = self.notes.join("; ");
            text = format!("{text}\nNot in this brief, couldn't be read: {notes}.");
        }
        for (title, part) in &self.parts {
            text = format!("{text}\n\n## {title}\n{part}");
        }
        finished(&masker.mask(&text))
    }
}
