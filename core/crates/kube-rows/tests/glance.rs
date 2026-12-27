//! A cluster at a glance, from its lists alone.

mod common;

use common::*;
use overterm_kube_rows::ask::Carried;
use overterm_kube_rows::health::Tone;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::overview::{Application, Member, Overview, Part, most, parts};
use overterm_kube_rows::rows::Rows;
use serde_json::{Value, json};

const NOW: i64 = 1_793_700_000_000;

fn list(kind: &Kind, names: &[&str], cells: &[Value]) -> Rows {
    let mut rows = Rows::new(kind.clone());
    rows.list(None, read(kind, Some("shop"), &table(definitions(names), cells)), NOW);
    rows
}

fn pods(cells: &[Value]) -> Rows {
    list(&Kind::pods(), &POD_COLUMNS[..5], cells)
}

fn labelled(kind: &Kind, all: &[(&str, &str, Value)]) -> Rows {
    let cells: Vec<_> = all.iter().map(|(name, ready, _)| json!([name, ready])).collect();
    let mut answer = table(definitions(&["Name", "Ready"]), &cells);
    for (at, (name, _, labels)) in all.iter().enumerate() {
        answer["rows"][at]["object"] = json!({ "kind": "PartialObjectMetadata",
            "metadata": { "name": name, "namespace": "shop", "labels": labels } });
    }
    let mut rows = Rows::new(kind.clone());
    rows.list(None, read(kind, None, &answer), NOW);
    rows
}

fn events(cells: &[Value]) -> Rows {
    let names = ["Last Seen", "Type", "Reason", "Object", "Message"];
    list(&Kind::new("", "v1", "events", true), &names, cells)
}

#[test]
fn a_pod_that_fails_is_counted_once_and_as_that() {
    let running = pods(&[
        json!(["web-1", "1/1", "Running", 0, "5m"]),
        json!(["web-2", "0/1", "CrashLoopBackOff", "14 (2m ago)", "5m"]),
        json!(["web-3", "1/1", "Running", 0, "5m"]),
    ]);
    let pending = pods(&[
        json!(["new-1", "0/1", "ImagePullBackOff", 0, "5m"]),
        json!(["new-2", "0/1", "Pending", 0, "5m"]),
    ]);
    let succeeded = pods(&[json!(["job-1", "0/1", "Completed", 0, "5m"])]);
    let failed = pods(&[json!(["job-2", "0/1", "NodeLost", 1, "5m"])]);
    let it = Overview::of(
        [
            (Part::Pods("Failed"), &failed),
            (Part::Pods("Succeeded"), &succeeded),
            (Part::Pods("Pending"), &pending),
            (Part::Pods("Running"), &running),
        ],
        NOW,
    );
    let phases = [("Running", 3), ("Pending", 2), ("Succeeded", 1), ("Failed", 1)];
    assert_eq!(it.phases, phases);
    let [count] = &it.counts[..] else { panic!("{:?}", it.counts) };
    assert_eq!((count.title, count.total), ("Pods", 7));
    assert_eq!(count.line, "2 running · 1 completed · 1 pending · 3 failing");
    let bar = [(Tone::Good, 2), (Tone::Done, 1), (Tone::Waiting, 1), (Tone::Failed, 3)];
    assert!(count.bar == bar && count.is_failing());
    let troubles: Vec<_> = it.troubles.iter().map(|it| (&*it.title, &*it.why)).collect();
    assert_eq!(
        troubles,
        [
            ("pod/web-2", "CrashLoopBackOff · 14×"),
            ("pod/job-2", "NodeLost · 1×"),
            ("pod/new-1", "ImagePullBackOff"),
        ]
    );
    assert_eq!(it.attention().as_deref(), Some("3 need attention"));
}

#[test]
fn nodes_come_before_pods_and_pods_before_workloads() {
    let nodes = list(
        &Kind::new("", "v1", "nodes", false),
        &["Name", "Status"],
        &[json!(["one", "Ready"]), json!(["two", "NotReady,SchedulingDisabled"])],
    );
    let running = pods(&[json!(["web-1", "0/1", "CrashLoopBackOff", 9, "5m"])]);
    let web = list(&deployments(), &["Name", "Ready"], &[json!(["web", "2/3"])]);
    let logs = Kind::new("apps", "v1", "daemonsets", true);
    let logs = list(&logs, &["Name", "Desired", "Ready"], &[json!(["logs", 4, 3])]);
    let jobs = Kind::new("batch", "v1", "jobs", true);
    let jobs = list(&jobs, &["Name", "Status"], &[json!(["tidy", "Failed"])]);
    let read = [
        (Part::Workloads("Jobs"), &jobs),
        (Part::Workloads("Deployments"), &web),
        (Part::Workloads("DaemonSets"), &logs),
        (Part::Pods("Running"), &running),
        (Part::Nodes, &nodes),
    ];
    let it = Overview::of(read, NOW);
    let troubles: Vec<_> = it.troubles.iter().map(|it| (&*it.title, &*it.why)).collect();
    assert_eq!(
        troubles,
        [
            ("node/two", "NotReady"),
            ("pod/web-1", "CrashLoopBackOff · 9×"),
            ("daemonset/logs", "3/4 ready"),
            ("deployment/web", "2/3 ready"),
            ("job/tidy", "Failed"),
        ]
    );
    let counts: Vec<_> = it.counts.iter().map(|it| (it.title, &*it.line)).collect();
    assert_eq!(
        counts,
        [
            ("Pods", "1 failing"),
            ("Deployments", "1 not ready"),
            ("DaemonSets", "1 not ready"),
            ("Jobs", "1 not ready"),
            ("Nodes", "1 ready · 1 not ready"),
        ]
    );
    assert_eq!(it.nodes, Some(2));
}

#[test]
fn nothing_wrong_is_said_shortly() {
    let two = json!(["web-2", "1/1", "Running", 0, "5m"]);
    let one = json!(["web-1", "1/1", "Running", 0, "5m"]);
    for (cells, line) in
        [(vec![one.clone(), two], "all 2 running"), (vec![one], "running"), (vec![], "none")]
    {
        let it = Overview::of([(Part::Pods("Running"), &pods(&cells))], NOW);
        assert_eq!(it.counts[0].line, line);
        assert_eq!(it.attention(), None);
    }
    assert_eq!(Overview::of([], NOW), Overview::default());
}

#[test]
fn an_application_is_what_was_installed_together() {
    let label = |name: &str, instance: &str, whole: &str| {
        let mut labels = json!({ "app.kubernetes.io/name": name });
        for (key, value) in [("instance", instance), ("part-of", whole)] {
            if !value.is_empty() {
                labels[format!("app.kubernetes.io/{key}")] = json!(value);
            }
        }
        labels
    };
    let deployments = labelled(
        &deployments(),
        &[
            ("cart", "1/1", label("cart", "cart-blue", "shop")),
            ("till", "0/1", label("till", "", "")),
            ("plain", "1/1", json!({ "app": "plain" })),
        ],
    );
    let sets = Kind::new("apps", "v1", "statefulsets", true);
    let sets = labelled(&sets, &[("cart-db", "0/1", label("cart", "cart-blue", "shop"))]);
    let read =
        [(Part::Workloads("Deployments"), &deployments), (Part::Workloads("StatefulSets"), &sets)];
    let it = Overview::of(read, NOW);
    let said: Vec<_> = it
        .applications
        .iter()
        .map(|it| (it.part_of.as_deref(), &*it.name, it.members.len(), it.not_ready()))
        .collect();
    assert_eq!(said, [(Some("shop"), "cart", 2, 1), (None, "till", 1, 1)]);
    assert_eq!(it.unlabelled, 1);
}

#[test]
fn a_warning_is_of_the_last_hour_and_ages() {
    let rows = events(&[
        json!(["50m", "Warning", "Unhealthy", "pod/web-1", "no answer"]),
        json!(["2m", "Warning", "BackOff", "pod/web-2", "again"]),
        json!(["90m", "Warning", "Failed", "pod/web-3", "long ago"]),
        json!(["1m", "Normal", "Pulled", "pod/web-4", "fine"]),
        json!(["<unknown>", "Warning", "Odd", "pod/web-5", "no time"]),
    ]);
    let said = |now: i64| {
        let it = Overview::of([(Part::Warnings, &rows)], now);
        it.warnings.iter().map(|it| it.reason.clone()).collect::<Vec<_>>()
    };
    assert_eq!(said(NOW), ["BackOff", "Unhealthy", "Odd"]);
    // A quarter of an hour later nothing new came, and the older one is over.
    assert_eq!(said(NOW + 15 * 60_000), ["BackOff", "Odd"]);
}

#[test]
fn the_parts_share_the_watches_there_are() {
    let parts = parts(None);
    assert!(parts.iter().all(|(part, _)| matches!(part, Part::Pods(_))) && parts.len() == 5);
    assert_eq!((most(&parts), most(&[])), (2, 10));
    let field = Part::Pods("Pending").selectors().field;
    assert_eq!(field.as_deref(), Some("status.phase=Pending"));
    assert_eq!(Part::Warnings.selectors().field.as_deref(), Some("type=Warning"));
    assert_eq!(Part::Workloads("Jobs").carried(), Carried::Metadata);
    assert_eq!(Part::Nodes.carried(), Carried::Nothing);
}

#[test]
fn what_isnt_ready_is_among_the_first_applications() {
    let member = |is_ready| Member { kind: Kind::pods(), name: "it".into(), is_ready };
    let of = |(name, is_ready): (&str, bool)| Application {
        name: name.into(),
        instance: None,
        part_of: None,
        namespace: None,
        members: vec![member(is_ready)],
    };
    let all = [("a", true), ("b", true), ("c", false), ("d", true), ("e", false)].map(of);
    let first = |most| {
        let shown = Application::first(&all, most);
        shown.iter().map(|it| it.name.as_str()).collect::<Vec<_>>()
    };
    assert_eq!(first(3), ["a", "c", "e"]);
    assert_eq!(first(1), ["c"]);
    assert_eq!(first(9), ["a", "b", "c", "d", "e"]);
}
