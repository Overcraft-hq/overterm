//! The tree, of what was read.

use serde_json::Value;

use super::reads::{Reads, What, is_owned};
use super::uses::{self, Use};
use super::{Health, Node, Relation, Root, Tree, health};
use crate::object::{Link, count, each, is_empty, name, picks, plural, said, text, whole};
use crate::overview::{Tone, container_now};

/// How many pods stand under one owner; the others are counted.
const PODS: usize = 50;

const REVISION: &str = "deployment.kubernetes.io/revision";

pub(crate) fn build(root: Root, object: &Value, reads: &Reads) -> Tree {
    let kind = object["kind"].as_str().unwrap_or("");
    let version = object["apiVersion"].as_str().unwrap_or("v1");
    let mut builds = Builds {
        root,
        object,
        reads,
        namespace: object["metadata"]["namespace"].as_str(),
        notes: reads.notes.clone(),
    };
    let mut node = builds.node(object, kind, version, Relation::Root);
    match root {
        Root::Service => builds.service(&mut node),
        Root::Ingress | Root::Route => builds.route(&mut node),
        _ => builds.workload(&mut node),
    }
    Tree { root: node, notes: builds.notes }
}

struct Builds<'a> {
    root: Root,
    object: &'a Value,
    reads: &'a Reads,
    namespace: Option<&'a str>,
    notes: Vec<String>,
}

impl<'a> Builds<'a> {
    fn node(&self, object: &Value, kind: &str, version: &str, relation: Relation) -> Node {
        let mut node = self.named(kind, version, name(object), relation);
        let (health, words) = health::of(kind, object);
        node.is(health, words);
        node
    }

    /// One in the same namespace, known by its name alone.
    fn named(&self, kind: &str, version: &str, name: &str, relation: Relation) -> Node {
        let link = Link::new(version, kind, self.namespace, name);
        Node { link: Some(link), ..Node::new(kind, name, relation) }
    }

    /// By name; `owner` is whose they are, for the note where they are too many.
    fn pods(&mut self, mut pods: Vec<&Value>, owner: &str, relation: Relation) -> Vec<Node> {
        pods.sort_by_key(|it| name(it));
        if let Some(more) = pods.len().checked_sub(PODS + 1) {
            let more = more + 1;
            self.notes.push(format!("{owner}: {more} more pods not drawn — the first {PODS} are."));
        }
        let one = |pod: &&Value| {
            let mut node = self.node(pod, "Pod", "v1", relation);
            if relation == Relation::Owns {
                node.children = containers(pod);
            }
            node
        };
        pods.iter().take(PODS).map(one).collect()
    }

    fn workload(&mut self, node: &mut Node) {
        let (object, reads) = (self.object, self.reads);
        let owned = |owner: &Value| -> Vec<&'a Value> {
            reads.items(What::Pods).filter(|it| is_owned(it, owner)).collect()
        };
        let mut all: Vec<&Value> = Vec::new();
        let mut jobs = 0;
        match self.root {
            Root::Pod => {
                node.children = containers(object);
                all.push(object);
            }
            Root::Deployment => {
                let revision = |set: &Value| count(&set["metadata"]["annotations"][REVISION]);
                let mut sets: Vec<_> =
                    reads.items(What::ReplicaSets).filter(|it| is_owned(it, object)).collect();
                sets.sort_by_key(|it| std::cmp::Reverse(revision(it)));
                let mut hidden = 0;
                for (at, set) in sets.into_iter().enumerate() {
                    let pods = owned(set);
                    if at > 0 && pods.is_empty() && count(&set["spec"]["replicas"]) == 0 {
                        hidden += 1;
                        continue;
                    }
                    let mut child = self.node(set, "ReplicaSet", "apps/v1", Relation::Owns);
                    child.how =
                        Some(revision(set)).filter(|it| *it > 0).map(|it| format!("revision {it}"));
                    child.children = self.pods(pods.clone(), name(set), Relation::Owns);
                    node.children.push(child);
                    all.extend(pods);
                }
                if hidden > 0 {
                    let sets = plural(hidden, "older ReplicaSet");
                    self.notes.push(format!("{sets}, scaled to 0, left out."));
                }
            }
            Root::CronJob => {
                for job in reads.jobs(object) {
                    let pods = owned(job);
                    let mut child = self.node(job, "Job", "batch/v1", Relation::Owns);
                    child.children = self.pods(pods.clone(), name(job), Relation::Owns);
                    node.children.push(child);
                    all.extend(pods);
                    jobs += 1;
                }
            }
            _ => {
                all = owned(object);
                node.children = self.pods(all.clone(), name(object), Relation::Owns);
            }
        }
        let template = uses::template(self.root, object);
        for one in uses::all(&template["spec"]) {
            node.children.push(self.used(&one));
        }
        for claim in uses::claims(self.root, object) {
            node.children.extend(self.claimed(claim));
        }
        node.children.extend(self.services(template, &all, jobs));
    }

    /// The Services that select its pods, and what routes to them.
    fn services(&self, template: &Value, pods: &[&Value], jobs: usize) -> Vec<Node> {
        // That there is no pod to select is no fault where none is wanted, and isn't known
        // where they weren't listed.
        let is_listed = self.root == Root::Pod || self.reads.list(What::Pods).is_some();
        let idle = if pods.is_empty() { self.idle(jobs, is_listed) } else { None };
        let mut nodes = Vec::new();
        for service in self.reads.items(What::Services) {
            let selector = &service["spec"]["selector"];
            if !picks(selector, template) {
                continue;
            }
            let mut node = self.node(service, "Service", "v1", Relation::Selects);
            let selected = pods.iter().filter(|it| picks(selector, it)).count();
            match (selected, idle) {
                _ if self.root == Root::Pod => node.is(Health::Good, "selects this pod"),
                (0, Some(why)) => node.is(Health::Dim, why),
                (0, None) if !is_listed => {
                    node.is(Health::Unknown, "not checked: its pods weren't listed");
                }
                (0, None) => node.is(Health::Bad, "selects none of its pods"),
                (selected, _) => {
                    node.is(
                        Health::Good,
                        format!(
                            "selects {selected} of its {}",
                            if selected == 1 { "pod" } else { "pods" }
                        ),
                    );
                }
            }
            node.how = uses::ports(service);
            node.children = self.routes_to(service);
            nodes.push(node);
        }
        nodes
    }

    /// Why there is no pod where none should be.
    fn idle(&self, jobs: usize, is_listed: bool) -> Option<&'static str> {
        let (spec, status) = (&self.object["spec"], &self.object["status"]);
        match self.root {
            Root::Deployment | Root::StatefulSet | Root::ReplicaSet => {
                (whole(&spec["replicas"]) == Some(0)).then_some("scaled to 0: no pod to select")
            }
            Root::DaemonSet => (whole(&status["desiredNumberScheduled"]) == Some(0))
                .then_some("schedules no pod: none to select"),
            Root::Job => {
                let is_done = !status["completionTime"].is_null()
                    || (count(&status["active"]) == 0 && count(&status["succeeded"]) > 0);
                is_done.then_some("the Job is done: no pod to select")
            }
            Root::CronJob if jobs == 0 => Some("no Job now: no pod to select"),
            Root::CronJob if is_listed => Some("none of its Jobs has a pod now"),
            _ => None,
        }
    }

    fn service(&mut self, node: &mut Node) {
        let object = self.object;
        let selector = &object["spec"]["selector"];
        if is_empty(selector) {
            node.is(Health::Dim, "no selector: its endpoints are set by hand");
        } else if self.reads.list(What::Pods).is_some() {
            let pods: Vec<_> =
                self.reads.items(What::Pods).filter(|it| picks(selector, it)).collect();
            selects(node, pods.len());
            node.children = self.pods(pods, name(object), Relation::Selects);
        }
        node.children.extend(self.routes_to(object));
    }

    /// The Services that an Ingress or a route sends to, with their pods; a route's
    /// gateways, an Ingress's certificates.
    fn route(&mut self, node: &mut Node) {
        let object = self.object;
        let is_ingress = self.root == Root::Ingress;
        if !is_ingress {
            for parent in each(&object["spec"]["parentRefs"]) {
                let Some(name) = text(&parent["name"]) else { continue };
                let group = text(&parent["group"]).unwrap_or("gateway.networking.k8s.io");
                let kind = text(&parent["kind"]).unwrap_or("Gateway");
                let namespace = text(&parent["namespace"]).or(self.namespace);
                let mut child = Node::new(kind, name, Relation::Uses);
                child.link = Some(Link::new(&format!("{group}/v1"), kind, namespace, name));
                let listener = text(&parent["sectionName"]);
                child.how =
                    Some(listener.map_or("parent".into(), |it| format!("parent, listener {it}")));
                match uses::accepted(object, Some(name)) {
                    Some(Ok(())) => child.is(Health::Good, "Accepted"),
                    Some(Err(why)) => child.is(Health::Bad, why),
                    None => {}
                }
                node.children.push(child);
            }
        }
        let mut backends = uses::backends(if is_ingress { "Ingress" } else { "HTTPRoute" }, object);
        backends.dedup_by(|a, b| (&a.service, &a.port) == (&b.service, &b.port));
        let reads = self.reads;
        for to in backends {
            let mut child = self.named("Service", "v1", &to.service, Relation::Routes);
            child.how = Some(to.words);
            let services = reads.list(What::Services);
            let found = reads.items(What::Services).find(|it| name(it) == to.service);
            match (services, found) {
                (None, _) => child.is(Health::Unknown, "not checked"),
                (Some(list), None) if list.is_cut => {
                    child.is(Health::Unknown, "not checked: the list was cut");
                }
                (_, None) => child.is(Health::Missing, "not found"),
                (_, Some(service)) => {
                    let selector = &service["spec"]["selector"];
                    let pods: Vec<_> =
                        reads.items(What::Pods).filter(|it| picks(selector, it)).collect();
                    match to.port.filter(|it| !uses::has_port(service, it)) {
                        Some(port) => child.is(Health::Bad, format!("has no port {port}")),
                        None if is_empty(selector) => child.is(Health::Dim, "no selector"),
                        None if pods.is_empty() && reads.list(What::Pods).is_none() => {
                            child.is(Health::Unknown, "not checked: its pods weren't listed");
                        }
                        None => selects(&mut child, pods.len()),
                    }
                    child.children = self.pods(pods, &to.service, Relation::Selects);
                }
            }
            node.children.push(child);
        }
        if is_ingress {
            for name in uses::certificates(object) {
                let how = vec!["tls".to_owned()];
                let one = Use { kind: "Secret", name: name.into(), how, is_optional: false };
                node.children.push(self.used(&one));
            }
        }
    }

    /// What is named, checked against the names there are.
    fn used(&self, one: &Use) -> Node {
        let mut node = self.named(one.kind, "v1", &one.name, Relation::Uses);
        node.how = Some(one.how.join(", "));
        let what = match one.kind {
            "ConfigMap" => What::ConfigMaps,
            "Secret" => What::Secrets,
            "PersistentVolumeClaim" => What::Claims,
            _ => What::Accounts,
        };
        let Some(names) = self.reads.names(what) else {
            node.is(Health::Unknown, "not checked");
            return node;
        };
        match names.states.get(&one.name).map(String::as_str) {
            Some(state) if what == What::Claims => {
                let health = match state {
                    "Bound" | "" => Health::Good,
                    "Lost" => Health::Bad,
                    _ => Health::Waiting,
                };
                node.is(health, state);
            }
            Some(state) => node.is(Health::Good, state),
            None if names.is_cut => node.is(Health::Unknown, "not checked: the list was cut"),
            None if one.is_optional => node.is(Health::Dim, "not found (optional)"),
            None => node.is(Health::Missing, "not found"),
        }
        node
    }

    /// A StatefulSet's claims of one template: `data-db-0`, `data-db-1`.
    fn claimed(&self, template: &str) -> Vec<Node> {
        let first = format!("{template}-{}-", name(self.object));
        let how = vec![format!("volumeClaimTemplate {template}")];
        let Some(names) = self.reads.names(What::Claims) else {
            let mut node = Node::new("PersistentVolumeClaim", &format!("{first}*"), Relation::Uses);
            node.how = Some(how.join(", "));
            node.is(Health::Unknown, "not checked");
            return vec![node];
        };
        let number = |name: &String| name.strip_prefix(&first)?.parse::<u32>().ok();
        let mut claims: Vec<_> =
            names.states.keys().filter_map(|it| Some((number(it)?, it))).collect();
        claims.sort_unstable();
        let one = |(_, name): (u32, &String)| {
            let (name, how) = (name.clone(), how.clone());
            self.used(&Use { kind: "PersistentVolumeClaim", name, how, is_optional: false })
        };
        claims.into_iter().map(one).collect()
    }

    /// Who sends to a Service, and whether to a port it has.
    fn routes_to(&self, service: &Value) -> Vec<Node> {
        let mut nodes = Vec::new();
        for (what, kind, version) in [
            (What::Ingresses, "Ingress", "networking.k8s.io/v1"),
            (What::Routes, "HTTPRoute", "gateway.networking.k8s.io/v1"),
        ] {
            for route in self.reads.items(what) {
                let mut backends = uses::backends(kind, route);
                backends.retain(|it| it.service == name(service));
                if backends.is_empty() {
                    continue;
                }
                let version = text(&route["apiVersion"]).unwrap_or(version);
                let mut node = self.node(route, kind, version, Relation::Routes);
                let words: Vec<_> = backends.iter().map(|it| it.words.as_str()).collect();
                node.how = Some(words.join(", "));
                let mut ports = backends.iter().filter_map(|it| it.port.as_deref());
                let missing = ports.find(|it| !uses::has_port(service, it));
                match (missing, uses::accepted(route, None)) {
                    (Some(port), _) => {
                        let words = format!("sends to port {port}, which {} hasn't", name(service));
                        node.is(Health::Bad, words);
                    }
                    (None, Some(Err(why))) => node.is(Health::Bad, why),
                    _ => node.is(Health::Good, ""),
                }
                nodes.push(node);
            }
        }
        nodes
    }
}

fn selects(node: &mut Node, pods: usize) {
    if pods == 0 {
        node.is(Health::Bad, "selects no pod");
    } else {
        node.is(Health::Good, format!("selects {}", plural(pods, "pod")));
    }
}

fn containers(pod: &Value) -> Vec<Node> {
    let statuses = &pod["status"]["containerStatuses"];
    let one = |container: &Value| {
        let status = each(statuses).find(|it| it["name"] == container["name"]);
        let now = container_now(container, status);
        let mut node = Node::new("Container", &said(&container["name"]), Relation::Container);
        node.how = text(&container["image"]).map(Into::into);
        let health = match now.tone {
            Tone::Good => Health::Good,
            Tone::Waiting => Health::Waiting,
            Tone::Bad => Health::Bad,
            Tone::Dim => Health::Dim,
            Tone::Plain => Health::Unknown,
        };
        node.is(health, now.value);
        node
    };
    each(&pod["spec"]["containers"]).map(one).collect()
}
