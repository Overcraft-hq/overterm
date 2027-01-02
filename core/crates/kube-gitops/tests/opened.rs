//! What the page of an app asks for while it is open, and what becomes of the
//! answers. The names are made up.

mod common;

use std::time::Duration;

use common::apps::{TRACKING, all, by_row, kind, marked, tracked, tracked_in, unread};
use common::{NOW, SECRET, ago, lists};
use overterm_kube_gitops::app::{App, Member, MemberKey};
use overterm_kube_gitops::children::Child;
use overterm_kube_gitops::health::{Health, Kind};
use overterm_kube_gitops::opened::Opened;
use overterm_kube_gitops::tree::Tree;
use overterm_kube_gitops::workload::Workload;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};
use proptest::prelude::*;
use serde_json::{Value, json};

fn app(members: impl IntoIterator<Item = Member>) -> App {
    let apps = all(members);
    let app = App::clone(apps.iter().next().expect("an app"));
    assert_eq!(apps.iter().count(), 1);
    app
}

/// An object that selects its pods so.
fn object(of: &str, name: &str, selector: Value) -> Value {
    let kind = kind(of);
    json!({
        "apiVersion": format!("{}/v1", kind.group()), "kind": of,
        "metadata": { "name": name, "namespace": "acme-pay", "generation": 1 },
        "spec": { "replicas": 1, "selector": selector },
        "status": { "observedGeneration": 1, "replicas": 1, "updatedReplicas": 1,
            "readyReplicas": 1, "availableReplicas": 1 },
    })
}

fn labelled(of: &str, name: &str) -> Value {
    object(of, name, json!({ "matchLabels": { "app": name } }))
}

/// A row: its name and cells, and what made it.
fn row(name: &str, cells: &[&str], owner: Option<(&str, &str)>) -> Value {
    let cells: Vec<&str> = [name].iter().chain(cells).copied().collect();
    let owner = owner.map(|(kind, name)| json!({ "kind": kind, "name": name, "controller": true }));
    json!({ "cells": cells, "object": { "metadata": {
        "name": name, "namespace": "acme-pay", "creationTimestamp": ago(60),
        "ownerReferences": owner.into_iter().collect::<Vec<_>>(),
    } } })
}

const SETS: &[&str] = &["Name", "Desired", "Current", "Ready"];
const PODS: &[&str] = &["Name", "Ready", "Status", "Restarts"];

fn table(columns: &[&str], rows: &[Value]) -> Value {
    json!({
        "kind": "Table", "apiVersion": "meta.k8s.io/v1", "metadata": {},
        "columnDefinitions": columns.iter().map(|name| json!({ "name": name })).collect::<Vec<_>>(),
        "rows": rows,
    })
}

/// One page, and what it has asked for.
struct Page {
    opened: Opened,
    at: Duration,
    /// By their paths, in the order in which they were asked for.
    open: Vec<(Request, String)>,
    asked: Vec<String>,
    closed: usize,
    /// What it handed on.
    read: Vec<(Workload, Now)>,
}

impl Page {
    fn of(discovery: &Discovery) -> Self {
        Self {
            opened: Opened::new(discovery),
            at: Duration::from_secs(1_000),
            open: Vec::new(),
            asked: Vec::new(),
            closed: 0,
            read: Vec::new(),
        }
    }

    fn new() -> Self {
        Self::of(&lists::whole())
    }

    fn now(&self) -> Now {
        Now { since: self.at, clock: NOW }
    }

    fn show(&mut self, app: &App) {
        self.opened.show(app, |_| None, self.now());
        self.go_on();
    }

    fn wait(&mut self, seconds: u64) {
        self.at += Duration::from_secs(seconds);
        self.go_on();
    }

    fn go_on(&mut self) {
        while let Some(step) = self.opened.next(self.now()) {
            match step {
                Step::Ask { request, ask, streams } => {
                    assert!(!streams);
                    let is_list = ask.path.contains('?');
                    let accept = match is_list {
                        true => "application/json;as=Table;v=v1;g=meta.k8s.io",
                        false => "application/json",
                    };
                    assert_eq!(ask.accept, accept, "never whole objects of a list");
                    self.open.push((request, ask.path.clone()));
                    self.asked.push(ask.path);
                }
                Step::Close(request) => {
                    self.open.retain(|(open, _)| *open != request);
                    self.closed += 1;
                }
            }
        }
        assert!(self.open.len() <= 4, "{:?}", self.open);
        let wakes = self.opened.wakes();
        assert!(wakes.is_none_or(|at| at > self.at), "it would go round and round: {wakes:?}");
    }

    fn hear(&mut self, part: &str, heard: Heard) {
        let is_it = |(_, path): &(_, String)| path.contains(part);
        let at = self.open.iter().position(is_it);
        let at = at.unwrap_or_else(|| panic!("nobody asked for {part}: {:?}", self.open));
        let (request, _) = self.open.remove(at);
        let read = self.opened.heard(request, heard, self.now());
        self.read.extend(read);
        self.go_on();
    }

    fn answer(&mut self, part: &str, code: u16, body: &Value) {
        let body = body.to_string();
        self.hear(part, Heard::Answer { code, retry_after: None, body: body.as_bytes() });
    }

    fn well(&mut self, part: &str, body: &Value) {
        self.answer(part, 200, body);
    }

    /// Everything that is open and comes after it is answered so.
    fn all(&mut self, answer: impl Fn(&str) -> Value) {
        while let Some((_, path)) = self.open.first().cloned() {
            self.well(&path, &answer(&path));
        }
    }

    fn found(&self) -> Vec<&str> {
        self.opened.children().map(|child: &Child| &*child.name).collect()
    }
}

const CART: &str = "/apis/apps/v1/namespaces/acme-pay/deployments/acme-cart";

/// A Deployment, the Service before it, and the one ReplicaSet's pod.
fn cart() -> App {
    app([by_row(tracked("Deployment", "acme-cart", "x")), tracked("Service", "acme-cart", "x")])
}

fn sets() -> Value {
    table(SETS, &[row("acme-cart-5f", &["1", "1", "0"], Some(("Deployment", "acme-cart")))])
}

fn pods() -> Value {
    let cells = ["0/1", "CrashLoopBackOff", "4 (2m ago)"];
    table(PODS, &[row("acme-cart-5f-x2k9p", &cells, Some(("ReplicaSet", "acme-cart-5f")))])
}

/// One that is read whole.
fn read_whole() -> (Page, App) {
    let (mut page, app) = (Page::new(), cart());
    page.show(&app);
    page.well("deployments/", &labelled("Deployment", "acme-cart"));
    page.well("replicasets?", &sets());
    page.well("pods?", &pods());
    assert!(!page.opened.is_reading() && page.open.is_empty());
    (page, app)
}

// What is asked for.

#[test]
fn its_objects_are_read_and_then_what_is_under_them() {
    let (mut page, app) = (Page::new(), cart());
    page.show(&app);
    assert_eq!(page.asked, [CART], "a Service's row says all there is");
    assert!(page.opened.is_reading());
    page.at += Duration::from_secs(2);
    page.well("deployments/", &labelled("Deployment", "acme-cart"));
    let of = "labelSelector=app%3Dacme-cart&includeObject=Metadata";
    assert_eq!(
        page.asked[1..],
        [
            format!("/apis/apps/v1/namespaces/acme-pay/replicasets?limit=50&{of}"),
            format!("/api/v1/namespaces/acme-pay/pods?limit=200&{of}"),
        ]
    );
    page.well("replicasets?", &sets());
    assert!(page.opened.is_reading());
    page.well("pods?", &pods());
    assert!(!page.opened.is_reading());

    // It is handed on, with when it was asked for: what a row says since is newer.
    let [(object, at)] = &page.read[..] else { panic!("{:?}", page.read) };
    assert_eq!((&*object.name, at.since), ("acme-cart", Duration::from_secs(1_000)));
    assert_eq!(object.finding.as_ref().unwrap().health, Some(Health::Healthy));
    let tree = Tree::of(&app, page.opened.children());
    let said: Vec<String> = tree.walk().iter().map(|(_, node)| node.said(false)).collect();
    assert_eq!(
        said[1..],
        [
            "ReplicaSet acme-cart-5f — Progressing: 0/1 ready",
            "Pod acme-cart-5f-x2k9p — Degraded: CrashLoopBackOff",
            "Service acme-cart — Healthy: ready",
        ]
    );
    assert_eq!(page.opened.notes(&app), [""; 0]);
    // No more is asked for, however long it is looked at.
    page.wait(86_400);
    page.show(&app);
    assert_eq!(page.asked.len(), 3);
}

#[test]
fn each_workload_is_asked_for_its_own() {
    let members = [
        ("Deployment", "acme-all"),
        ("Deployment", "acme-bare"),
        ("Deployment", "acme-blue"),
        ("Deployment", "acme-cart"),
        ("Rollout", "acme-blue"),
        ("StatefulSet", "acme-db"),
        ("DaemonSet", "acme-logs"),
        ("CronJob", "acme-reindex"),
        ("CronJob", "acme-sweep"),
        ("Job", "acme-seed"),
        ("Service", "acme-cart"),
        ("Ingress", "acme-cart"),
        ("PersistentVolumeClaim", "acme-db"),
    ];
    let app = app(members.map(|(of, name)| tracked(of, name, "x")));
    let mut page = Page::new();
    page.show(&app);
    page.all(|path| {
        let name = path.split('?').next().unwrap().rsplit('/').next().unwrap();
        let tier = json!({ "key": "tier", "operator": "In", "values": ["b", "a"] });
        match path {
            _ if path.contains('?') => table(&["Name"], &[]),
            _ if name == "acme-bare" => object("Deployment", name, Value::Null),
            _ if name == "acme-all" => object("Deployment", name, json!({ "matchLabels": {} })),
            _ if path.contains("/rollouts/") => {
                let mut rollout = object("Rollout", name, Value::Null);
                rollout["spec"]["workloadRef"] = json!({ "kind": "Deployment", "name": name });
                rollout
            }
            _ if name == "acme-db" => object(
                "StatefulSet",
                name,
                json!({ "matchLabels": { "app": name }, "matchExpressions": [tier] }),
            ),
            _ if path.contains("/cronjobs/") => object("CronJob", name, Value::Null),
            _ if path.contains("/jobs/") => labelled("Job", name),
            _ if path.contains("/daemonsets/") => labelled("DaemonSet", name),
            _ => labelled("Deployment", name),
        }
    });
    let objects = page.asked.iter().filter(|path| !path.contains('?'));
    let kinds = objects.map(|path| path.rsplit('/').nth(1).unwrap()).collect::<Vec<_>>();
    assert_eq!(
        kinds,
        [
            &["deployments"; 4][..],
            &["rollouts", "statefulsets", "daemonsets", "cronjobs"],
            &["cronjobs", "jobs"]
        ]
        .concat()
    );
    // The Rollout's are in the lists of the Deployment it stands for; one that
    // selects everything or nothing has none, for they'd be others'.
    let lists = page.asked.iter().filter_map(|path| path.split_once('?'));
    let said = |(path, query): (&str, &str)| {
        let of = query.split('&').find_map(|part| part.strip_prefix("labelSelector="));
        let limit = query.split('&').next().unwrap();
        format!("{} {limit} {}", path.rsplit('/').next().unwrap(), of.unwrap_or("-"))
    };
    assert_eq!(
        lists.map(said).collect::<Vec<_>>(),
        [
            "replicasets limit=50 app%3Dacme-blue",
            "pods limit=200 app%3Dacme-blue",
            "replicasets limit=50 app%3Dacme-cart",
            "pods limit=200 app%3Dacme-cart",
            "pods limit=200 app%3Dacme-db%2Ctier%20in%20%28b%2Ca%29",
            "pods limit=200 app%3Dacme-logs",
            "jobs limit=500 -",
            "pods limit=200 app%3Dacme-seed",
        ]
    );
    assert_eq!(page.opened.notes(&app), [""; 0]);
}

#[test]
fn a_cronjobs_jobs_are_there_with_how_each_went() {
    let app = app([tracked("CronJob", "acme-sweep", "x")]);
    let mut page = Page::new();
    page.show(&app);
    page.well("cronjobs/", &object("CronJob", "acme-sweep", Value::Null));
    let job = |name: &str, status: &str, done: &str, of: &str, before: i64| {
        let mut row = row(name, &[status, done], Some(("CronJob", of)));
        row["object"]["metadata"]["creationTimestamp"] = ago(before).into();
        row
    };
    // By their names, as a server lists them.
    let rows = [
        job("a", "Failed", "0/1", "acme-sweep", 7_200),
        job("b", "Running", "0/1", "acme-sweep", 60),
        job("c", "Complete", "1/1", "acme-sweep", 3_600),
        job("d", "Failed", "0/1", "acme-other", 60),
    ];
    page.well("jobs?", &table(&["Name", "Status", "Completions"], &rows));
    let tree = Tree::of(&app, page.opened.children());
    let said: Vec<String> = tree.walk().iter().map(|(_, node)| node.said(false)).collect();
    assert_eq!(
        said[1..],
        [
            "Job b — Progressing: job running",
            "Job c — Healthy: job complete",
            "Job a — Degraded: job failed",
        ],
        "the newest first, and none of another's"
    );
}

#[test]
fn an_autoscaler_is_read_where_its_row_does_not_say_it() {
    let said = tracked("HorizontalPodAutoscaler", "said", "x");
    let unsaid = unread(tracked("HorizontalPodAutoscaler", "unsaid", "x"), "a target is unknown");
    let bare = Member { finding: None, ..tracked("HorizontalPodAutoscaler", "bare", "x") };
    let mut page = Page::new();
    page.show(&app([said, unsaid, bare]));
    let path = "/apis/autoscaling/v2/namespaces/acme-pay/horizontalpodautoscalers";
    assert_eq!(page.asked, [format!("{path}/bare"), format!("{path}/unsaid")]);
}

#[test]
fn fifty_objects_are_read_and_four_at_once() {
    let many = |count: usize| {
        app((0..count).map(|at| by_row(tracked("Deployment", &format!("web-{at:02}"), "x"))))
    };
    let mut page = Page::new();
    let sixty = many(60);
    page.show(&sixty);
    assert_eq!(page.open.len(), 4);
    page.well("web-01", &labelled("Deployment", "web-01"));
    assert_eq!((page.open.len(), page.asked.len()), (4, 5), "one more for each that came");
    page.all(|path| match path.contains('?') {
        true => table(&["Name"], &[]),
        false => labelled("Deployment", path.rsplit('/').next().unwrap()),
    });
    let objects = page.asked.iter().filter(|path| !path.contains('?')).count();
    assert_eq!((objects, page.asked.len()), (50, 150));
    assert_eq!(page.opened.notes(&sixty), ["objects: the first 50 read, 10 more not"]);
    let mut page = Page::new();
    page.show(&many(50));
    assert_eq!(page.opened.notes(&many(50)), [""; 0]);
}

#[test]
fn what_was_read_just_now_is_not_read_again() {
    let object = Workload::read(labelled("Deployment", "acme-cart").to_string().as_bytes());
    let object = object.unwrap().unwrap();
    let mut page = Page::new();
    let now = page.now();
    page.opened.show(&cart(), |key| (key.kind == Kind::Deployment).then_some(&object), now);
    page.go_on();
    assert!(!page.asked.iter().any(|path| path == CART), "{:?}", page.asked);
    assert_eq!(page.asked.len(), 2, "its lists all the same");
    page.all(|_| table(&["Name"], &[]));
    assert!(page.read.is_empty(), "nobody is told what was known");
}

#[test]
fn no_name_makes_a_path_of_its_own() {
    let odd = |name: &str| {
        let mut member = by_row(tracked("Deployment", "web", "x"));
        member.key = MemberKey { name: name.into(), ..member.key };
        member
    };
    let app = App { members: vec![odd(".."), odd("a/b"), odd("a?b"), odd("web")], ..cart() };
    let mut page = Page::new();
    page.show(&app);
    assert_eq!(page.asked, ["/apis/apps/v1/namespaces/acme-pay/deployments/web"]);
}

// When.

#[test]
fn it_is_read_again_when_it_is_old_or_asked_for() {
    let (mut page, app) = read_whole();
    // Away for a moment, and back.
    page.opened.hide();
    page.wait(29);
    page.show(&app);
    assert_eq!((page.asked.len(), page.found().len()), (3, 2));
    // Read again it is there as it was, until all of it came.
    let now = page.now();
    page.opened.refresh(&app, now);
    page.go_on();
    assert_eq!(page.asked.len(), 4);
    assert!(page.opened.is_reading());
    page.well("deployments/", &labelled("Deployment", "acme-cart"));
    page.well("replicasets?", &sets());
    assert_eq!(page.found(), ["acme-cart-5f", "acme-cart-5f-x2k9p"], "each once");
    page.well("pods?", &table(PODS, &[]));
    assert_eq!(page.found(), ["acme-cart-5f"]);

    page.opened.hide();
    page.wait(30);
    assert!(!page.opened.is_reading() && page.asked.len() == 6);
    page.show(&app);
    assert_eq!(page.asked.len(), 7);
}

#[test]
fn other_members_are_read_and_another_app_begins_with_nothing() {
    let (mut page, mut app) = read_whole();
    app.members.push(by_row(tracked("StatefulSet", "acme-db", "x")));
    page.show(&app);
    assert_eq!(page.asked[3..], [CART, "/apis/apps/v1/namespaces/acme-pay/statefulsets/acme-db"]);
    assert_eq!(page.found().len(), 2);
    // The same objects, which another app has now.
    let other = App { members: app.members, ..self::app([tracked("Deployment", "a", "other")]) };
    page.show(&other);
    assert_eq!((page.closed, page.found().len()), (2, 0), "its own may be others of these names");
    assert_eq!(page.asked[5..], page.asked[3..5]);
}

#[test]
fn nothing_is_asked_while_nobody_looks() {
    let (mut page, app) = (Page::new(), cart());
    page.show(&app);
    let (late, _) = page.open[0].clone();
    page.opened.hide();
    page.go_on();
    assert_eq!((page.closed, page.open.len()), (1, 0));
    assert!(!page.opened.is_reading() && page.opened.wakes().is_none());
    // What comes all the same is of nothing any more.
    let body = labelled("Deployment", "acme-cart").to_string();
    let heard = Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() };
    assert!(page.opened.heard(late, heard, page.now()).is_none());
    page.wait(600);
    assert_eq!(page.asked.len(), 1);
    page.show(&app);
    assert_eq!(page.asked, [CART, CART], "it wasn't read whole");
}

#[test]
fn it_says_when_it_has_something_to_do() {
    let five = app((0..5).map(|at| by_row(tracked("Deployment", &format!("web-{at}"), "x"))));
    let mut page = Page::new();
    let now = page.now();
    page.opened.show(&five, |_| None, now);
    assert_eq!(page.opened.wakes(), Some(Duration::ZERO));
    page.go_on();
    page.at += Duration::from_secs(10);
    page.well("web-0", &labelled("Deployment", "web-0"));
    assert_eq!(page.asked.len(), 5);
    assert_eq!(page.opened.wakes(), Some(Duration::from_secs(1_090)), "the first that is due");
    page.opened.hide();
    assert_eq!(page.opened.wakes(), Some(Duration::ZERO), "there is something to close");
    page.go_on();
    assert_eq!((page.closed, page.opened.wakes()), (4, None));
}

#[test]
fn an_answer_that_does_not_come_is_not_waited_for() {
    let (mut page, app) = (Page::new(), cart());
    page.show(&app);
    assert_eq!(page.opened.wakes(), Some(Duration::from_secs(1_090)));
    page.wait(89);
    assert!(page.opened.is_reading());
    page.wait(1);
    assert_eq!((page.closed, page.opened.is_reading()), (1, false));
    let note = "Deployment acme-cart: not read — no answer; from its row";
    assert_eq!(page.opened.notes(&app), [note]);
}

// What becomes of it.

#[test]
fn what_could_not_be_read_is_said() {
    let status = |message: &str| json!({ "kind": "Status", "message": message });
    let said = |code, body: &Value| {
        let (mut page, app) = (Page::new(), cart());
        page.show(&app);
        page.answer("deployments/", code, body);
        assert!(!page.opened.is_reading() && page.read.is_empty());
        let [note] = &page.opened.notes(&app)[..] else { panic!("{:?}", page.opened.notes(&app)) };
        let note = note.strip_prefix("Deployment acme-cart: not read — ").unwrap();
        note.strip_suffix("; from its row").unwrap().to_owned()
    };
    assert_eq!(said(403, &status("no")), "forbidden");
    assert_eq!(said(404, &status("no")), "gone since its row was read");
    assert_eq!(said(500, &status("etcd is\n\u{202e}away")), "etcd is away");
    assert_eq!(said(200, &labelled("Deployment", "acme-other")), "its answer can't be read");
    let mut elsewhere = labelled("Deployment", "acme-cart");
    elsewhere["metadata"]["namespace"] = "acme-web".into();
    assert_eq!(said(200, &elsewhere), "its answer can't be read");
    assert_eq!(said(200, &status("no")), "its answer can't be read");
    let mut long = labelled("Deployment", "acme-cart");
    long["metadata"]["annotations"] = json!({ "a": "x".repeat(8 * 1024 * 1024) });
    assert_eq!(said(200, &long), "its answer is too long");

    let (mut page, app) = (Page::new(), cart());
    page.show(&app);
    page.hear("deployments/", Heard::Broke("connection\nreset"));
    let note = "Deployment acme-cart: not read — connection reset; from its row";
    assert_eq!(page.opened.notes(&app), [note]);
    // Where the row says nothing it isn't from there, and the object may have been
    // read since.
    let mut unread = app.clone();
    unread.members[0].finding = None;
    assert_eq!(page.opened.notes(&unread), ["Deployment acme-cart: not read — connection reset"]);
}

#[test]
fn a_list_that_could_not_be_read_is_said() {
    let (mut page, app) = (Page::new(), cart());
    page.show(&app);
    page.well("deployments/", &labelled("Deployment", "acme-cart"));
    page.answer("replicasets?", 403, &json!({ "kind": "Status" }));
    page.hear("pods?", Heard::Ended);
    let of = "of Deployment acme-cart";
    let refused = format!("ReplicaSets {of}: refused");
    let notes = [refused.clone(), format!("pods {of}: not read — no answer")];
    assert_eq!(page.opened.notes(&app), notes);

    let said = |pods: &Value| {
        let now = Page::new().now();
        let mut page = Page::new();
        page.opened.refresh(&app, now);
        page.go_on();
        page.well("deployments/", &labelled("Deployment", "acme-cart"));
        page.answer("replicasets?", 403, &json!({ "kind": "Status" }));
        page.well("pods?", pods);
        let mut notes = page.opened.notes(&app);
        assert_eq!(notes.remove(0), refused);
        let note = notes.pop().unwrap_or_default();
        let count = page.found().len();
        (count, note.strip_prefix("pods of Deployment acme-cart: ").map(str::to_owned))
    };
    let many = |count: usize, metadata: Value| {
        let name = |at| format!("acme-cart-5f-{at:03}");
        let rows: Vec<Value> =
            (0..count).map(|at| row(&name(at), &["1/1", "Running"], None)).collect();
        let mut table = table(PODS, &rows);
        table["metadata"] = metadata;
        table
    };
    let not = |count, note: &str| (count, Some(note.to_owned()));
    let none = json!({});
    assert_eq!(said(&many(200, none.clone())), (200, None));
    // A server that sends more than it was asked for.
    assert_eq!(said(&many(203, none)), not(200, "the first 200 read, 3 more not"));
    let counted = json!({ "continue": "next", "remainingItemCount": 11 });
    assert_eq!(said(&many(200, counted.clone())), not(200, "the first 200 read, 11 more not"));
    assert_eq!(said(&many(201, counted)), not(200, "the first 200 read, 12 more not"));
    let more = json!({ "continue": "next", "remainingItemCount": 0 });
    assert_eq!(said(&many(200, more)), not(200, "the first 200 read, more not"));
    assert_eq!(said(&json!({ "kind": "Pod" })), not(0, "not read — its answer can't be read"));
}

#[test]
fn a_kind_the_server_has_not_is_not_asked_for() {
    // It has only the four of `apps`: no pods, for it didn't say that it has.
    let members = [tracked("Deployment", "acme-cart", "x"), tracked("CronJob", "acme-cron", "x")];
    let app = app(members.map(by_row));
    let mut page = Page::of(&lists::plain());
    page.show(&app);
    page.well("deployments/", &labelled("Deployment", "acme-cart"));
    page.well("replicasets?", &sets());
    assert_eq!(page.asked.len(), 2);
    assert_eq!(
        page.opened.notes(&app),
        [
            "CronJob acme-cron: not read — CronJobs aren't listed here; from its row",
            "pods of Deployment acme-cart: not listed here",
        ]
    );
    // Without a word of what there is nothing is asked at all.
    let mut page = Page::of(&Discovery::default());
    page.show(&app);
    assert_eq!((page.asked.len(), page.opened.is_reading()), (0, false));
}

#[test]
fn once_nobody_is_signed_in_nothing_more_is_asked() {
    let members = (0..9).map(|at| by_row(tracked("Deployment", &format!("web-{at}"), "x")));
    let app = app(members);
    let not = |at, why| format!("Deployment web-{at}: not read — {why}; from its row");
    for why in ["not signed in", "aws: sign in first"] {
        let mut page = Page::new();
        page.show(&app);
        page.well("web-0", &labelled("Deployment", "web-0"));
        match why {
            "not signed in" => page.answer("web-1", 401, &json!({ "kind": "Status" })),
            _ => page.hear("web-1", Heard::Stopped(why)),
        }
        assert_eq!((page.closed, page.asked.len(), page.open.len()), (3, 5, 0));
        assert!(!page.opened.is_reading());
        let mut notes: Vec<String> = (1..9).map(|at| not(at, why)).collect();
        notes.push(format!("ReplicaSets of Deployment web-0: not read — {why}"));
        notes.push(format!("pods of Deployment web-0: not read — {why}"));
        assert_eq!(page.opened.notes(&app), notes);
        // A person who signed in asks again.
        let now = page.now();
        page.opened.refresh(&app, now);
        page.go_on();
        assert_eq!(page.open.len(), 4);
    }
}

#[test]
fn a_list_is_said_with_its_namespace_where_there_are_several() {
    let of = |namespace| by_row(tracked_in(namespace, "web", "Deployment", "x"));
    let app = app([of("team-1"), of("team-2")]);
    let mut page = Page::new();
    page.show(&app);
    page.answer("team-1/", 403, &json!({}));
    let mut web = labelled("Deployment", "web");
    web["metadata"]["namespace"] = "team-2".into();
    page.well("team-2/", &web);
    page.answer("replicasets?", 403, &json!({}));
    page.well("pods?", &table(PODS, &[]));
    assert_eq!(
        page.opened.notes(&app),
        [
            "Deployment team-1/web: not read — forbidden; from its row",
            "ReplicaSets of Deployment team-2/web: refused",
        ]
    );
}

#[test]
fn only_what_somebody_went_through_is_kept_of_a_row() {
    let (mut page, app) = (Page::new(), cart());
    page.show(&app);
    page.well("deployments/", &labelled("Deployment", "acme-cart"));
    let mark = "x:apps/Deployment:acme-pay/acme-cart";
    let set = |name: &str, mark: &str, owners: Value| {
        let mut set = row(name, &["1", "1", "0"], None);
        let metadata = set["object"]["metadata"].as_object_mut().unwrap();
        metadata.insert("ownerReferences".into(), owners);
        metadata.insert("labels".into(), json!({ "app": SECRET }));
        let annotations = json!({
            (TRACKING): mark, "kubectl.kubernetes.io/last-applied-configuration": SECRET,
            "acme.example/token": SECRET,
        });
        metadata.insert("annotations".into(), annotations);
        let fields = json!([{ "manager": SECRET, "fieldsV1": { SECRET: {} } }]);
        metadata.insert("managedFields".into(), fields);
        set
    };
    let owner = |name: &str, is_controller: Option<bool>| json!({ "kind": "Deployment", "name": name, "uid": SECRET, "controller": is_controller });
    let own = "x:apps/ReplicaSet:acme-pay/own";
    page.well(
        "replicasets?",
        &table(
            SETS,
            &[
                set(
                    "copied",
                    mark,
                    json!([owner("other", Some(false)), owner("acme-cart", Some(true))]),
                ),
                set("own", own, json!([owner("first", None), owner("second", Some(false))])),
                set("odd", "what is this", json!([])),
                set("odder", mark, json!([{ "kind": "Deployment" }])),
                set("oddest", mark, json!("acme-cart")),
            ],
        ),
    );
    let mut elsewhere = row("elsewhere", &["1/1", "Running"], None);
    elsewhere["object"]["metadata"]["namespace"] = "acme-web".into();
    let mut marked = row("marked", &["1/1", "Running"], None);
    marked["object"]["metadata"]["annotations"] = json!({ (TRACKING): mark });
    page.well("pods?", &table(PODS, &[elsewhere, marked]));
    let said = |child: &Child| {
        let owner = child.owner.as_ref().map(|(kind, name)| format!("{kind} {name}"));
        let copied = child.copied.as_ref().map(|id| id.name.clone());
        (child.name.clone(), owner.unwrap_or_default(), copied.unwrap_or_default())
    };
    let is = |name: &str, owner: &str, copied: &str| (name.into(), owner.into(), copied.into());
    assert_eq!(
        page.opened.children().map(said).collect::<Vec<_>>(),
        [
            is("copied", "Deployment acme-cart", "acme-cart"),
            is("own", "Deployment first", ""),
            is("odd", "", ""),
            is("odder", "", "acme-cart"),
            is("oddest", "", "acme-cart"),
            // Nobody asked for one of another namespace, and what a pod is marked with
            // its template says.
            is("marked", "", ""),
        ]
    );
    assert!(!format!("{:?}", page.opened).contains(SECRET));
}

#[test]
fn a_server_without_tables_is_not_read_as_if_it_had() {
    let (mut page, app) = (Page::new(), cart());
    page.show(&app);
    page.well("deployments/", &labelled("Deployment", "acme-cart"));
    let item = json!({
        "metadata": { "name": "acme-cart-5f", "namespace": "acme-pay" },
        "spec": { "containers": [{ "env": [{ "name": "PW", "value": SECRET }] }] },
    });
    page.well("replicasets?", &json!({ "kind": "ReplicaSetList", "items": [item] }));
    assert!(!format!("{:?}", page.opened).contains(SECRET));
    let tree = Tree::of(&app, page.opened.children());
    assert_eq!(tree.members[0].below.len(), 0, "nothing says whose it is");
}

#[test]
fn a_mark_alone_brings_no_object_under_another() {
    // The ReplicaSet of another Deployment, whose selector is wider.
    let id = "x:apps/Deployment:acme-pay/acme-cart";
    let copy = marked(kind("Ingress"), (Some("acme-pay"), "acme-cart"), &[(TRACKING, id)], &[]);
    let mut members = cart().members;
    members.push(copy);
    let app = app(members);
    let mut page = Page::new();
    page.show(&app);
    page.well("deployments/", &labelled("Deployment", "acme-cart"));
    let other = row("acme-web-1", &["1", "1", "1"], Some(("Deployment", "acme-web")));
    page.well("replicasets?", &table(SETS, &[other]));
    page.well("pods?", &table(PODS, &[]));
    let tree = Tree::of(&app, page.opened.children());
    let below: Vec<_> =
        tree.members[0].below.iter().map(|node| node.id.object.to_string()).collect();
    assert_eq!(below, ["Ingress acme-cart"]);
}

// Whatever comes.

#[derive(Clone, Debug)]
enum Event {
    Answer(usize, u16, bool),
    Broke(usize),
    Wait(u64),
    Hide,
    Show(usize),
    Refresh(usize),
}

fn event() -> impl Strategy<Value = Event> {
    let codes = prop::sample::select(&[200u16, 200, 200, 200, 401, 403, 404, 429, 500][..]);
    prop_oneof![
        8 => (0..4usize, codes, prop::bool::weighted(0.9)).prop_map(|(at, code, is_well)| {
            Event::Answer(at, code, is_well)
        }),
        1 => (0..4usize).prop_map(Event::Broke),
        1 => (1..100u64).prop_map(Event::Wait),
        1 => Just(Event::Hide),
        2 => (0..4usize).prop_map(Event::Show),
        1 => (0..4usize).prop_map(Event::Refresh),
    ]
}

proptest! {
    #[test]
    fn it_always_comes_to_an_end(events in prop::collection::vec(event(), 0..60)) {
        let apps = [1usize, 2, 7, 60].map(|count| {
            app((0..count).map(|at| by_row(tracked("Deployment", &format!("web-{at}"), "x"))))
        });
        let answer = |path: &str| match path.contains('?') {
            true => sets(),
            false => labelled("Deployment", path.rsplit('/').next().unwrap()),
        };
        let mut page = Page::new();
        let mut shown = &apps[0];
        page.show(shown);
        for event in events {
            match event {
                Event::Answer(at, code, is_well) => {
                    let Some((_, path)) = page.open.get(at).cloned() else { continue };
                    let body = if is_well { answer(&path) } else { json!([1]) };
                    page.answer(&path, code, &body);
                }
                Event::Broke(at) => {
                    let Some((_, path)) = page.open.get(at).cloned() else { continue };
                    page.hear(&path, Heard::Broke("reset"));
                }
                Event::Wait(seconds) => page.wait(seconds),
                Event::Hide => {
                    page.opened.hide();
                    page.go_on();
                    prop_assert!(page.open.is_empty());
                }
                Event::Show(at) => {
                    shown = &apps[at];
                    page.show(shown);
                }
                Event::Refresh(at) => {
                    shown = &apps[at];
                    let now = page.now();
                    page.opened.refresh(shown, now);
                    page.go_on();
                }
            }
        }
        page.show(shown);
        page.all(answer);
        prop_assert!(!page.opened.is_reading());
        prop_assert!(page.open.is_empty() && page.opened.wakes().is_none());
        // Read once more it is whole, whatever was before: each object and each list
        // once.
        page.asked.clear();
        let now = page.now();
        page.opened.refresh(shown, now);
        page.go_on();
        page.all(answer);
        let count = page.asked.len();
        prop_assert_eq!(count, shown.members.len().min(50) * 3);
        page.asked.sort();
        page.asked.dedup();
        prop_assert_eq!(page.asked.len(), count);
        prop_assert_eq!(page.opened.notes(shown).len(), usize::from(count == 150));
    }
}
