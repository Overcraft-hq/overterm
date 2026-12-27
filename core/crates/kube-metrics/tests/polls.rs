//! What a cluster is asked for while somebody looks, and what is made of the answers. The
//! cluster is made up.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use overterm_kube_metrics::asked::{Measured, Shown};
use overterm_kube_metrics::cell::{Cell, Measure};
use overterm_kube_metrics::history::Of;
use overterm_kube_metrics::objects::Quota;
use overterm_kube_metrics::polls::{Polls, Sample};
use overterm_kube_metrics::ring::{Key, PodKey, WorkloadKey};
use overterm_kube_rows::row::Id;
use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};
use proptest::prelude::*;
use serde_json::{Value, json};

/// 2027-01-15T08:00:00Z.
const START: i64 = 1_800_000_000_000;

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// A pod as metrics-server and the API server have it.
#[derive(Clone, Debug)]
struct Pod {
    namespace: &'static str,
    name: &'static str,
    cpu: u64,
    owner: (&'static str, &'static str),
    hash: &'static str,
    node: &'static str,
}

/// A cluster, and who looks at it.
struct World {
    polls: Polls,
    at: Duration,
    pods: Vec<Pod>,
    /// How often metrics-server looks.
    window: u64,
    /// A node has more pods than are asked for.
    is_crowded: bool,
    /// Paths that begin so are answered with this.
    says: BTreeMap<&'static str, u16>,
    open: Vec<(Request, String)>,
    asked: Vec<String>,
}

const METRICS: &str = "/apis/metrics.k8s.io/v1beta1";

fn pods() -> Vec<Pod> {
    let pod =
        |namespace, name, cpu, owner, hash, node| Pod { namespace, name, cpu, owner, hash, node };
    vec![
        pod(
            "shop",
            "api-7d9f8c6b5-x2x4z",
            250,
            ("ReplicaSet", "api-7d9f8c6b5"),
            "7d9f8c6b5",
            "node-1",
        ),
        pod(
            "shop",
            "api-6c4bd5f8d-q7q9v",
            100,
            ("ReplicaSet", "api-6c4bd5f8d"),
            "6c4bd5f8d",
            "node-2",
        ),
        pod("shop", "agent-b4b5c", 10, ("DaemonSet", "agent"), "", "node-1"),
        pod("web", "front-0", 40, ("StatefulSet", "front"), "", "node-1"),
    ]
}

impl World {
    fn new() -> Self {
        let mut world = Self {
            polls: Polls::default(),
            at: seconds(10_000),
            pods: pods(),
            window: 15,
            is_crowded: false,
            says: BTreeMap::new(),
            open: Vec::new(),
            asked: Vec::new(),
        };
        world.polls.measure(Measured::Yes, world.now());
        world
    }

    fn now(&self) -> Now {
        Now { since: self.at, clock: START + (self.at - seconds(10_000)).as_millis() as i64 }
    }

    fn show(&mut self, who: u64, shown: Vec<Shown>) {
        let now = self.now();
        self.polls.show(who, shown, now);
    }

    /// When metrics-server looked last.
    fn taken(&self) -> String {
        let since = (self.at - seconds(10_000)).as_secs();
        let at = since - since % self.window;
        format!("2027-01-15T{:02}:{:02}:{:02}Z", 8 + at / 3_600, at / 60 % 60, at % 60)
    }

    fn sample(&self, pod: &Pod) -> Value {
        json!({
            "metadata": {
                "name": pod.name, "namespace": pod.namespace,
                "labels": if pod.hash.is_empty() { json!({}) } else { json!({ "pod-template-hash": pod.hash }) },
            },
            "timestamp": self.taken(), "window": format!("{}s", self.window),
            "containers": [
                { "name": "main", "usage": { "cpu": format!("{}m", pod.cpu), "memory": "10Mi" } },
                { "name": "side", "usage": { "cpu": "0", "memory": "2Mi" } },
            ],
        })
    }

    fn node(&self, name: &str) -> Value {
        json!({
            "metadata": { "name": name }, "timestamp": self.taken(), "window": "15s",
            "usage": { "cpu": "1", "memory": "1Gi" },
        })
    }

    fn answer(&self, path: &str) -> (u16, Value) {
        if let Some((_, code)) = self.says.iter().find(|(begins, _)| path.starts_with(**begins)) {
            return (*code, json!({ "kind": "Status", "code": code, "message": "it won't" }));
        }
        let list = |items: Vec<Value>| json!({ "items": items, "metadata": {} });
        let parts: Vec<&str> = path.split(['/', '?']).collect();
        let namespace = parts.iter().position(|part| *part == "namespaces").map(|at| parts[at + 1]);
        let ours =
            || self.pods.iter().filter(move |pod| namespace.is_none_or(|it| it == pod.namespace));
        let body = match path {
            _ if path.starts_with(METRICS) && path.contains("/nodes") => match parts.last() {
                Some(&"nodes") => list(vec![self.node("node-1"), self.node("node-2")]),
                Some(name) => self.node(name),
                None => unreachable!(),
            },
            _ if path.starts_with(METRICS) => match parts.iter().position(|part| *part == "pods") {
                Some(at) if parts.len() > at + 1 && !path.contains('?') => {
                    let pod = ours().find(|pod| pod.name == parts[at + 1]);
                    let Some(pod) = pod else { return (404, json!({ "message": "none" })) };
                    self.sample(pod)
                }
                _ => {
                    let is_apis =
                        |pod: &&Pod| !path.contains("labelSelector") || pod.name.starts_with("api");
                    list(ours().filter(is_apis).map(|pod| self.sample(pod)).collect())
                }
            },
            _ if path.starts_with("/api/v1/nodes") => list(vec![json!({
                "metadata": { "name": "node-1" }, "status": {
                    "allocatable": { "cpu": "4", "memory": "4Gi" }, "capacity": { "cpu": "5" },
                },
            })]),
            _ if path.contains("fieldSelector") => {
                let on = |pod: &&Pod| path.contains(&format!("spec.nodeName%3D{}&", pod.node));
                let whole = |pod: &Pod| {
                    json!({
                        "metadata": { "name": pod.name, "namespace": pod.namespace },
                        "spec": { "containers": [{ "name": "main", "resources": {
                            "requests": { "cpu": format!("{}m", pod.cpu * 2), "memory": "20Mi" },
                        } }] },
                        "status": { "phase": "Running" },
                    })
                };
                let mut list = list(self.pods.iter().filter(on).map(whole).collect());
                if self.is_crowded {
                    list["metadata"]["continue"] = "more".into();
                }
                list
            }
            _ if path.contains("/pods?") => {
                let row = |pod: &Pod| {
                    json!({
                        "cells": [pod.name, "Running"], "object": { "metadata": {
                            "name": pod.name, "namespace": pod.namespace,
                            "labels": { "pod-template-hash": pod.hash },
                            "ownerReferences": [{ "kind": pod.owner.0, "name": pod.owner.1, "controller": true }],
                        } },
                    })
                };
                json!({
                    "kind": "Table", "columnDefinitions": [{ "name": "Name" }, { "name": "Status" }],
                    "rows": ours().map(row).collect::<Vec<_>>(),
                })
            }
            _ if path.contains("horizontalpodautoscalers") => json!({
                "spec": { "maxReplicas": 5 }, "status": { "currentReplicas": 2, "desiredReplicas": 2 },
            }),
            _ => json!({ "spec": { "replicas": 2 }, "status": { "availableReplicas": 1 } }),
        };
        (200, body)
    }

    fn ask(&mut self) -> usize {
        let before = self.asked.len();
        while let Some(step) = self.polls.next(self.now()) {
            match step {
                Step::Ask { request, ask, streams } => {
                    assert!(!streams);
                    self.open.push((request, ask.path.clone()));
                    self.asked.push(ask.path);
                }
                Step::Close(request) => self.open.retain(|(open, _)| *open != request),
            }
        }
        let wakes = self.polls.wakes();
        assert!(wakes.is_none_or(|at| at > self.at), "it would go round and round: {wakes:?}");
        self.asked.len() - before
    }

    fn hear(&mut self, at: usize) {
        let (request, path) = self.open.remove(at);
        let (code, body) = self.answer(&path);
        let body = body.to_string();
        let heard = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
        self.polls.heard(request, heard, self.now());
    }

    /// Everything is asked for and answered. What was asked, in order.
    fn settle(&mut self) -> Vec<String> {
        let before = self.asked.len();
        self.ask();
        while !self.open.is_empty() {
            self.hear(0);
            self.ask();
        }
        let mut asked = self.asked[before..].to_vec();
        asked.sort();
        asked
    }

    /// The same for so long.
    fn go(&mut self, count: u64) -> usize {
        let (before, end) = (self.asked.len(), self.at + seconds(count));
        loop {
            self.settle();
            match self.polls.wakes().filter(|at| *at <= end) {
                Some(at) => self.at = at,
                None => break,
            }
        }
        self.at = end;
        self.asked.len() - before
    }

    fn cell(&self, shown: &Shown, namespace: Option<&str>, name: &str, measure: Measure) -> String {
        match self.polls.cell(shown, Id { namespace, name }, measure, self.now()) {
            Cell::None(why) => why,
            cell => cell.to_string(),
        }
    }

    /// When each sample was taken, in seconds, a run after another.
    fn times(&self, key: &Key) -> Vec<Vec<i64>> {
        let of = |run: &Vec<overterm_kube_metrics::ring::Point>| {
            run.iter().map(|point| (point.at - START) / 1_000).collect()
        };
        self.polls.ring().runs(key, self.now()).iter().map(of).collect()
    }

    fn cpu(&self, key: &Key) -> Option<i64> {
        let runs = self.polls.ring().runs(key, self.now());
        Some((runs.last()?.last()?.usage.cpu * 1_000.0).round() as i64)
    }
}

fn all_pods() -> Shown {
    in_namespaces(&[])
}

fn in_namespaces(names: &[&str]) -> Shown {
    let namespaces: BTreeSet<_> = names.iter().map(|name| (*name).into()).collect();
    Shown::Pods { namespaces, labels: None }
}

fn pod(namespace: &str, name: &str) -> Key {
    Key::Pod(PodKey::new(namespace, name))
}

const API: &str = "api-7d9f8c6b5-x2x4z";

#[test]
fn only_what_is_shown_is_asked_for() {
    let mut world = World::new();
    assert_eq!(world.go(60), 0);
    world.show(1, vec![all_pods()]);
    assert_eq!(world.settle(), [format!("{METRICS}/pods")]);
    assert_eq!(world.go(60), 4, "every fifteen seconds");
    assert_eq!(world.times(&pod("shop", API)), [vec![60, 75, 90, 105, 120]]);
    // Another window that shows the same costs nothing.
    world.show(2, vec![all_pods()]);
    assert_eq!(world.settle(), [""; 0]);
    world.show(1, vec![]);
    assert_eq!(world.go(30), 2);
    world.at += seconds(15);
    world.ask();
    assert_eq!(world.open.len(), 1);
    world.show(2, vec![]);
    assert_eq!((world.ask(), world.open.len(), world.polls.wakes()), (0, 0, None));
}

#[test]
fn a_metrics_server_that_looks_seldom_is_asked_less() {
    let mut world = World::new();
    world.window = 60;
    world.show(1, vec![all_pods()]);
    world.settle();
    assert_eq!(world.go(120), 4);
    // The same sample twice is one, and a minute between two is no gap.
    assert_eq!(world.times(&pod("shop", API)), [vec![0, 60, 120]]);
}

#[test]
fn a_page_keeps_what_it_saw_for_who_comes_back() {
    let mut world = World::new();
    let shown = || vec![Shown::Pod(PodKey::new("shop", API))];
    world.show(1, shown());
    world.go(30);
    world.show(1, vec![]);
    world.at += seconds(600);
    world.show(1, shown());
    world.settle();
    assert_eq!(world.times(&pod("shop", API)), [vec![0, 15, 30], vec![630]]);
    let container = Key::Container(PodKey::new("shop", API), "main".into());
    assert_eq!((world.cpu(&container), world.cpu(&pod("shop", API))), (Some(250), Some(250)));
    assert_eq!(world.asked[0], format!("{METRICS}/namespaces/shop/pods/{API}"));
}

#[test]
fn a_namespace_that_refuses_is_left_out() {
    let mut world = World::new();
    world.says.insert("/apis/metrics.k8s.io/v1beta1/namespaces/web", 403);
    let shown = in_namespaces(&["shop", "web"]);
    world.show(1, vec![shown.clone()]);
    assert_eq!(world.settle().len(), 2);
    assert_eq!(world.cell(&shown, Some("shop"), API, Measure::Cpu), "250m");
    let refusal = "metrics-server answered 403: you can't list pods.metrics.k8s.io in web.";
    assert_eq!(world.cell(&shown, Some("web"), "front-0", Measure::Cpu), refusal);
    assert_eq!(world.polls.note(&shown, world.now()).as_deref(), Some(refusal));
    let missing = "metrics-server has no sample of this pod yet: it looks at those that run.";
    assert_eq!(world.cell(&shown, Some("shop"), "new", Measure::Cpu), missing);
    // It isn't asked for again, until somebody says so.
    assert_eq!(world.go(30), 2);
    world.says.clear();
    world.polls.retry(Occasion::Network, world.now());
    assert_eq!(world.settle(), [""; 0]);
    world.polls.retry(Occasion::Press, world.now());
    assert_eq!(world.settle().len(), 2);
    assert_eq!(world.cell(&shown, Some("web"), "front-0", Measure::Memory), "12Mi");
    assert_eq!(world.polls.note(&shown, world.now()), None);
}

#[test]
fn too_many_namespaces_are_asked_for_at_once() {
    let mut world = World::new();
    let names: Vec<_> = (0..10).map(|at| format!("team-{at}")).chain(["shop".into()]).collect();
    let shown = in_namespaces(&names.iter().map(|name| &**name).collect::<Vec<_>>());
    world.show(1, vec![shown.clone()]);
    assert_eq!(world.settle(), [format!("{METRICS}/pods")]);
    assert_eq!(world.cell(&shown, Some("shop"), API, Measure::Cpu), "250m");
}

#[test]
fn what_may_not_be_read_at_all_is_asked_for_once() {
    let mut world = World::new();
    world.says.insert(METRICS, 403);
    world.show(1, vec![all_pods(), Shown::Nodes]);
    world.go(120);
    let measured = world.asked.iter().filter(|path| path.starts_with(METRICS)).count();
    assert_eq!(measured, 2);
    assert_eq!(
        world.cell(&all_pods(), Some("shop"), API, Measure::Cpu),
        "metrics-server answered 403: you can't list pods.metrics.k8s.io across the cluster."
    );
    assert_eq!(
        world.polls.note(&Shown::Nodes, world.now()).unwrap(),
        "metrics-server answered 403: you can't list nodes.metrics.k8s.io."
    );
}

#[test]
fn what_fails_for_now_gets_old_and_is_said_to_be() {
    let mut world = World::new();
    world.show(1, vec![all_pods()]);
    world.settle();
    world.says.insert(METRICS, 503);
    world.go(60);
    let cell = |world: &World| world.cell(&all_pods(), Some("shop"), API, Measure::Cpu);
    assert_eq!(cell(&world), "250m");
    world.go(20);
    assert_eq!(cell(&world), "Usage not read for 80s: it won't");
    assert_eq!(world.polls.note(&all_pods(), world.now()), Some(cell(&world)));
    // It was never read at all.
    let mut world = World::new();
    world.says.insert(METRICS, 500);
    world.show(1, vec![all_pods()]);
    assert_eq!(cell(&world), "…");
    world.settle();
    assert_eq!(cell(&world), "Usage couldn't be read: it won't");
    // An answer that never comes is given up, and another network is a reason to try.
    world.says.clear();
    world.at += seconds(15);
    world.ask();
    world.at += seconds(30);
    world.ask();
    assert_eq!(world.open, []);
    world.polls.retry(Occasion::Network, world.now());
    assert_eq!(world.settle().len(), 1);
    assert_eq!(cell(&world), "250m");
}

#[test]
fn a_server_that_asks_for_a_pause_gets_it() {
    let mut world = World::new();
    world.show(1, vec![all_pods()]);
    world.ask();
    let (request, _) = world.open.remove(0);
    let heard = Heard::Answer { code: 429, retry_after: Some("60"), body: b"" };
    world.polls.heard(request, heard, world.now());
    assert_eq!(world.polls.wakes(), Some(world.at + seconds(60)));
}

#[test]
fn who_has_to_sign_in_sees_nothing_of_before() {
    let mut world = World::new();
    world.show(1, vec![all_pods(), Shown::Pod(PodKey::new("shop", API)), Shown::Nodes]);
    world.go(30);
    world.at += seconds(15);
    world.ask();
    let (request, _) = world.open.remove(0);
    world.polls.heard(request, Heard::Stopped("Sign in to acme."), world.now());
    assert_eq!((world.ask(), world.open.len(), world.polls.wakes()), (0, 0, None));
    assert!(world.polls.ring().is_empty() && world.polls.history().is_empty());
    assert_eq!(world.cell(&all_pods(), Some("shop"), API, Measure::Cpu), "Sign in to acme.");
    world.polls.retry(Occasion::Press, world.now());
    assert!(world.settle().len() >= 3);
    assert_eq!(world.polls.stopped(), None);
}

#[test]
fn a_nodes_page_is_what_it_has_and_what_its_pods_ask_for() {
    let mut world = World::new();
    world.show(1, vec![Shown::Node("node-1".into())]);
    let asked = world.settle();
    assert_eq!(
        asked,
        [
            "/api/v1/nodes?limit=500",
            "/api/v1/pods?fieldSelector=spec.nodeName%3Dnode-1&limit=250",
            "/apis/metrics.k8s.io/v1beta1/nodes/node-1",
        ]
    );
    let key = Of::Placed("node-1".into());
    let line =
        |world: &World, name: &str| world.polls.history().line(&key, name, START, world.now());
    assert_eq!(line(&world, "cpu"), [[(START, 0.6)]]);
    assert_eq!(line(&world, "pods"), [[(START, 3.0)]]);
    assert_eq!(world.go(300), 22, "only what is used every fifteen seconds");
    assert_eq!(line(&world, "pods"), [[(START, 3.0), (START + 300_000, 3.0)]]);
    // Its largest pods, each by itself: where they are is known by its pods.
    world.show(1, vec![Shown::Node("node-1".into()), Shown::Largest("node-1".into())]);
    let asked = world.settle();
    let of = |name: &str| format!("{METRICS}/namespaces/{name}/pods");
    assert_eq!(asked, [of("shop"), of("web")]);
    let largest: Vec<_> =
        world.polls.largest("node-1").iter().map(|pod| pod.name.to_string()).collect();
    assert_eq!(largest, [API, "front-0", "agent-b4b5c"]);
    assert_eq!(world.cpu(&pod("web", "front-0")), Some(40));
    assert_eq!(world.cpu(&pod("shop", "api-6c4bd5f8d-q7q9v")), None, "it is on another node");
}

#[test]
fn where_the_largest_pods_are_is_asked_for_first() {
    let mut world = World::new();
    world.show(1, vec![Shown::Largest("node-1".into())]);
    let asked = world.settle();
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert_eq!(world.cpu(&pod("web", "front-0")), Some(40));
}

#[test]
fn a_part_of_a_nodes_pods_is_not_said_to_be_all_they_ask_for() {
    let mut world = World::new();
    world.is_crowded = true;
    world.show(1, vec![Shown::Node("node-1".into())]);
    world.settle();
    let names = world.polls.history().names(&Of::Placed("node-1".into()), world.now()).to_vec();
    assert_eq!(names, ["pods"]);
}

#[test]
fn without_a_metrics_server_the_objects_still_say_something() {
    let mut world = World::new();
    let shown = Shown::Node("node-1".into());
    world.show(1, vec![shown.clone(), all_pods()]);
    for (measured, why) in [
        (Measured::No, "No metrics-server"),
        (Measured::Down, "metrics-server is there, and doesn't answer."),
    ] {
        world.polls.measure(measured, world.now());
        world.asked.clear();
        world.go(300);
        assert!(!world.asked.iter().any(|path| path.starts_with(METRICS)), "{:?}", world.asked);
        assert!(world.cell(&all_pods(), Some("shop"), API, Measure::Cpu).starts_with(why));
        assert!(world.polls.note(&all_pods(), world.now()).unwrap().starts_with(why));
    }
    assert!(matches!(world.polls.readings(&shown)[1].sample, Some(Sample::Placed { .. })));
    world.polls.measure(Measured::Unknown, world.now());
    assert_eq!(world.cell(&all_pods(), Some("shop"), API, Measure::Cpu), "…");
}

#[test]
fn a_nodes_row_says_how_much_of_it_is_used() {
    let mut world = World::new();
    world.show(1, vec![Shown::Nodes]);
    world.settle();
    let cell = |name, measure| world.cell(&Shown::Nodes, None, name, measure);
    assert_eq!(cell("node-1", Measure::Cpu), "1000m (25%)");
    assert_eq!(cell("node-1", Measure::Memory), "1024Mi (25%)");
    assert_eq!(cell("node-2", Measure::Cpu), "1000m", "nobody says what it has");
    assert_eq!(cell("node-3", Measure::Cpu), "metrics-server has no sample of this node.");
    assert_eq!(world.cpu(&Key::Cluster), Some(2_000));
}

fn workload() -> Shown {
    Shown::Workload {
        of: WorkloadKey::new("shop", "Deployment", "api"),
        labels: "app=api".into(),
        path: "/apis/apps/v1/namespaces/shop/deployments/api".into(),
    }
}

#[test]
fn a_workload_is_its_pods_together_and_by_revision() {
    let mut world = World::new();
    world.show(1, vec![workload()]);
    let asked = world.settle();
    let pods = format!("{METRICS}/namespaces/shop/pods?labelSelector=app%3Dapi");
    assert_eq!(asked, ["/apis/apps/v1/namespaces/shop/deployments/api".into(), pods]);
    let of = WorkloadKey::new("shop", "Deployment", "api");
    assert_eq!(world.cpu(&Key::Workload(of.clone())), Some(350));
    let revision = |hash: &str| Key::Revision(of.clone(), hash.into());
    assert_eq!(world.cpu(&revision("7d9f8c6b5")), Some(250));
    assert_eq!(world.cpu(&revision("6c4bd5f8d")), Some(100));
    assert_eq!(world.cpu(&pod("shop", API)), Some(250));
    let replicas = Of::Replicas(of);
    let lacks = world.polls.history().line(&replicas, "unavailable", START, world.now());
    assert_eq!(lacks, [[(START, 1.0)]]);
    assert_eq!(world.go(60), 5, "its object once a minute");
}

#[test]
fn a_namespace_is_its_pods_together_and_by_workload() {
    let mut world = World::new();
    world.show(1, vec![Shown::Namespace("shop".into())]);
    // Before anybody says whose a pod is, its name does.
    world.says.insert("/api/v1/namespaces/shop/pods", 503);
    world.settle();
    let share = |owner: &str| Key::Share { namespace: "shop".into(), owner: owner.into() };
    assert_eq!(world.cpu(&Key::Namespace("shop".into())), Some(360));
    assert_eq!(world.cpu(&share("Deployment/api")), Some(350));
    assert_eq!(world.cpu(&share("agent")), Some(10));
    world.says.clear();
    world.go(90);
    assert_eq!(world.cpu(&share("DaemonSet/agent")), Some(10));
    assert_eq!(world.cpu(&share("agent")), None, "that was only a guess");
    let phases = Of::Phases("shop".into());
    let running = world.polls.history().line(&phases, "Running", START, world.now());
    assert_eq!(running[0][0].1, 3.0);
}

#[test]
fn an_autoscaler_is_asked_without_a_metrics_server_too() {
    let mut world = World::new();
    world.polls.measure(Measured::No, world.now());
    let api = PodKey::new("shop", "api");
    world.show(1, vec![Shown::Scaler(api.clone())]);
    assert_eq!(
        world.settle(),
        ["/apis/autoscaling/v2/namespaces/shop/horizontalpodautoscalers/api"]
    );
    assert_eq!(world.go(30), 2);
    let line = world.polls.history().line(&Of::Scaler(api), "current", START, world.now());
    assert_eq!(line, [[(START, 2.0), (START + 30_000, 2.0)]]);
    assert_eq!(Quota::default().cpu, None);
}

#[test]
fn the_pages_that_were_shown_last_are_asked_for() {
    let mut world = World::new();
    for who in 0..12 {
        world.show(who, vec![Shown::Node(format!("node-{who}").into())]);
    }
    world.settle();
    let node = |who: u64| format!("{METRICS}/nodes/node-{who}");
    assert!(!world.asked.contains(&node(3)) && world.asked.contains(&node(4)));
    // One of the others is looked at again.
    world.asked.clear();
    world.show(3, vec![Shown::Node("node-3".into()), Shown::Nodes]);
    world.show(3, vec![Shown::Node("node-3".into())]);
    world.settle();
    assert!(!world.asked.contains(&node(3)), "it was shown all along");
    world.show(3, vec![]);
    world.show(3, vec![Shown::Node("node-3".into())]);
    world.settle();
    assert!(world.asked.contains(&node(3)));
}

#[test]
fn a_clock_that_is_far_ahead_is_not_believed() {
    let mut world = World::new();
    world.show(1, vec![Shown::Pod(PodKey::new("shop", API))]);
    world.ask();
    let (request, _) = world.open.remove(0);
    let mut sample = world.sample(&world.pods[0]);
    sample["timestamp"] = "2099-01-15T08:00:00Z".into();
    let body = sample.to_string();
    let heard = Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() };
    world.polls.heard(request, heard, world.now());
    world.go(30);
    assert_eq!(world.times(&pod("shop", API)), [vec![0, 15, 30]]);
}

#[derive(Clone, Debug)]
enum Happens {
    Shows(u64, Vec<u8>),
    Hears(usize, u8),
    Waits(u16),
    Measured(u8),
    Retry(bool),
}

fn happens() -> impl Strategy<Value = Happens> {
    prop_oneof![
        2 => (0..3_u64, prop::collection::vec(0..8_u8, 0..4)).prop_map(|(who, what)| Happens::Shows(who, what)),
        6 => (0..4_usize, 0..12_u8).prop_map(|(at, how)| Happens::Hears(at, how)),
        4 => (0..40_u16).prop_map(Happens::Waits),
        1 => (0..4_u8).prop_map(Happens::Measured),
        1 => any::<bool>().prop_map(Happens::Retry),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Whatever happens: the same is never asked for twice at once, nothing that isn't shown is
    /// asked for, it never goes round with nothing to do, and in the end all is read.
    #[test]
    fn whatever_happens_what_is_shown_is_read_in_the_end(
        what in prop::collection::vec(happens(), 0..120),
    ) {
        let shown = |which: &u8| match which {
            0 => all_pods(),
            1 => in_namespaces(&["shop", "web"]),
            2 => Shown::Nodes,
            3 => Shown::Pod(PodKey::new("shop", API)),
            4 => Shown::Node("node-1".into()),
            5 => workload(),
            6 => Shown::Namespace("shop".into()),
            _ => Shown::Largest("node-1".into()),
        };
        let mut world = World::new();
        for what in what {
            match what {
                Happens::Shows(who, what) => world.show(who, what.iter().map(shown).collect()),
                Happens::Hears(at, how) if at < world.open.len() => match how {
                    0 | 1 => {
                        let (request, _) = world.open.remove(at);
                        let code = if how == 0 { 403 } else { 503 };
                        let heard = Heard::Answer { code, retry_after: None, body: b"odd" };
                        world.polls.heard(request, heard, world.now());
                    }
                    2 => {
                        let (request, _) = world.open.remove(at);
                        world.polls.heard(request, Heard::Broke("gone"), world.now());
                    }
                    3 => {
                        let (request, _) = world.open.remove(at);
                        world.polls.heard(request, Heard::Stopped("sign in"), world.now());
                    }
                    _ => world.hear(at),
                },
                Happens::Hears(..) => {}
                Happens::Waits(count) => world.at += seconds(count.into()),
                Happens::Measured(which) => {
                    let measured = [Measured::Yes, Measured::No, Measured::Down, Measured::Unknown];
                    let now = world.now();
                    world.polls.measure(measured[usize::from(which)], now);
                }
                Happens::Retry(is_press) => {
                    let on = if is_press { Occasion::Press } else { Occasion::Front };
                    world.polls.retry(on, world.now());
                }
            }
            world.ask();
            let open: BTreeSet<_> = world.open.iter().map(|(_, path)| path).collect();
            prop_assert_eq!(open.len(), world.open.len());
        }
        world.polls.measure(Measured::Yes, world.now());
        world.show(9, (0..8).map(|which| shown(&which)).collect());
        world.polls.retry(Occasion::Press, world.now());
        world.go(60);
        for which in 0..8 {
            let shown = shown(&which);
            for reading in world.polls.readings(&shown) {
                prop_assert!(reading.sample.is_some() && reading.problem.is_none(), "{:?}: {:?}", shown, reading);
            }
        }
    }
}
