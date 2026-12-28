use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use overterm_chart::{Level, Role, Zone};
use overterm_kube_metrics::history::{History, Of};
use overterm_kube_metrics::objects::{
    Container, Held, Machine, Metric, Quota, Room, Scaler, Share, Spell, Template, Unit as Counts,
};
use overterm_kube_metrics::ring::{Kept, Key, PodKey, Point, Ring, WorkloadKey};
use overterm_kube_metrics::usage::Usage;
use overterm_kube_prometheus::profile::{GpuLabels, Profile};
use overterm_kube_prometheus::query::PART;
use overterm_kube_prometheus::reads::Reading;
use overterm_kube_rows::wire::Now;
use proptest::prelude::*;

use super::*;
use crate::numbers::{Back, Numbers, Samples};
use crate::tests::{END, line, now, reading, texts};

const MIB: f64 = 1_048_576.0;

fn container(
    name: &str,
    asks: (Option<f64>, Option<f64>),
    may: (Option<f64>, Option<f64>),
) -> Container {
    let share = |(cpu, memory)| Share { cpu, memory };
    Container { name: name.into(), asks: share(asks), may: share(may), ..Container::default() }
}

fn of_prometheus(reading: &Reading) -> Numbers<'_> {
    Numbers { samples: None, reading: Some(reading), profile: None, zone: Zone::UTC }
}

fn sampled<'a>(ring: &'a Ring, history: &'a History, reading: Option<&'a Reading>) -> Numbers<'a> {
    let samples = Samples { ring, history, back: Back::Quarter, now: now() };
    Numbers { samples: Some(samples), reading, profile: None, zone: Zone::UTC }
}

/// The same usage at the end of a minute, every fifteen seconds.
fn take(ring: &mut Ring, key: &Key, cpu: f64, memory: f64) {
    for ago in [45, 30, 15, 0] {
        let point = Point { at: (END - ago) * 1_000, usage: Usage { cpu, memory } };
        ring.take(key, Kept::Page, point, Duration::from_secs(15), now());
    }
}

/// Numbers that were said a minute ago, and still.
fn said(history: &mut History, of: &Of, numbers: &[(&str, f64)]) {
    let numbers: Vec<_> = numbers.iter().map(|(name, value)| ((*name).into(), *value)).collect();
    for ago in [60, 0] {
        let at = Now { clock: (END - ago) * 1_000, ..now() };
        history.take(of, &numbers, Duration::from_secs(60), at);
    }
}

/// `CPU: app, proxy, request` for each chart.
fn drawn(group: &Group) -> Vec<String> {
    let of = |panel: &Panel| {
        let names: Vec<_> = panel.chart.series.iter().map(|series| &*series.name).collect();
        format!("{}: {}", panel.chart.title, names.join(", "))
    };
    group.panels.iter().map(of).collect()
}

fn titles(page: &Page) -> Vec<&str> {
    page.groups.iter().map(|group| &*group.title).collect()
}

fn headline(panel: &Panel) -> &str {
    panel.headline.as_deref().unwrap_or_default()
}

#[test]
fn a_pod_looks_the_same_from_either_place() {
    let of = PodKey::new("shop", "api-1");
    let containers = [
        container("app", (Some(0.5), Some(256.0 * MIB)), (None, Some(512.0 * MIB))),
        container("proxy", (Some(0.1), Some(64.0 * MIB)), (Some(0.2), Some(64.0 * MIB))),
    ];
    let mut ring = Ring::default();
    let key = |name: &str| Key::Container(of.clone(), name.into());
    take(&mut ring, &Key::Pod(of.clone()), 0.35, 320.0 * MIB);
    take(&mut ring, &key("app"), 0.25, 260.0 * MIB);
    take(&mut ring, &key("proxy"), 0.1, 60.0 * MIB);
    let each = |name, value| line(&[("container", name)], &[value, value]);
    let reading = reading(&[
        ("cpu", vec![each("app", 0.25), each("proxy", 0.1)]),
        ("memory", vec![each("app", 260.0 * MIB), each("proxy", 60.0 * MIB)]),
    ]);
    let history = History::default();
    let from = |numbers: &Numbers| pod(&of, &containers, numbers);
    let (first, second) = (from(&sampled(&ring, &history, None)), from(&of_prometheus(&reading)));
    let known = |page: &Page| -> Vec<_> {
        let known = |panel: &Panel| (panel.id.clone(), panel.headline.clone(), panel.chips.clone());
        page.panels().map(known).collect()
    };
    assert_eq!(known(&first), known(&second));
    for page in [&first, &second] {
        assert_eq!(titles(page), ["Pod", "app", "proxy"]);
        // One of them has no CPU limit, so together they have none.
        assert_eq!(
            drawn(&page.groups[0]),
            ["CPU: app, proxy, request", "Memory: app, proxy, request, limit"]
        );
        let [cpu, memory] = &page.groups[0].panels[..] else { panic!() };
        assert!(cpu.chart.is_stacked && memory.chart.is_stacked);
        assert_eq!((&*cpu.id, headline(cpu)), ("Pod/shop/api-1/cpu", "350m now"));
        assert_eq!(texts(cpu), [("58% of request", false), ("no limit", false)]);
        let proxy = &page.groups[2];
        assert_eq!(proxy.container.as_deref(), Some("proxy"));
        assert_eq!(proxy.panels[1].id, "Pod/shop/api-1/container/proxy/memory");
        let risk = ("working set 94% of limit · OOM risk", true);
        assert_eq!(texts(&proxy.panels[1]), [("94% of request", false), risk]);
    }
    assert_eq!(
        first.groups[0].panels[0].from.to_string(),
        "metrics-server, sampled every 15 s while shown"
    );
    assert_eq!(second.groups[1].notes, ["No CPU limit: it is never held back."]);
    assert!(from(&of_prometheus(&Reading::default())).groups.is_empty());
}

#[test]
fn what_only_prometheus_has_of_a_pod_stands_beside_its_samples() {
    let of = PodKey::new("shop", "api-1");
    let containers = [container("app", (None, None), (Some(0.5), None))];
    let app = |part, value| line(&[(PART, part), ("container", "app")], &[value]);
    let one = |part, value| line(&[(PART, part)], &[value]);
    let mut reading = reading(&[
        // They are no page's that is sampled.
        ("cpu", vec![line(&[("container", "gone")], &[9.0])]),
        ("throttling", vec![line(&[("container", "app")], &[0.1, 0.4])]),
        ("network", vec![one("received", 2_048.0), one("sent", 1_024.0), one("dropped", 0.5)]),
        ("restarts", vec![line(&[], &[0.0, 0.999, 2.001])]),
        ("storage", vec![app("used", 95.0 * MIB), app("limit", 100.0 * MIB)]),
    ]);
    reading.plan.refused.insert(Topic::Gpus, "No DCGM exporter.".into());
    let mut ring = Ring::default();
    take(&mut ring, &Key::Pod(of.clone()), 0.2, MIB);
    let history = History::default();
    let page = pod(&of, &containers, &sampled(&ring, &history, Some(&reading)));
    assert_eq!(titles(&page), ["Pod", "app"]);
    let [cpu, _, network, restarts] = &page.groups[0].panels[..] else { panic!() };
    // No container of it was sampled, and it was.
    assert_eq!((cpu.chart.series[0].name.as_str(), headline(cpu)), ("CPU", "200m now"));
    assert_eq!(headline(network), "rx 2.0Ki/s · tx 1.0Ki/s");
    assert_eq!(texts(network), [("drops 0.50/s", true)]);
    assert_eq!(headline(restarts), "3 in this time");
    assert!(restarts.chart.is_stepped);
    assert_eq!(page.groups[0].notes, ["No DCGM exporter."]);
    let [_, _, throttling, storage] = &page.groups[1].panels[..] else { panic!() };
    assert_eq!(texts(throttling), [("40% throttled", true)]);
    assert_eq!(texts(storage), [("95% of limit", true)]);

    // One that Prometheus remembers, and of which the object says nothing.
    let page = pod(&of, &containers, &of_prometheus(&reading));
    assert_eq!(titles(&page), ["Pod", "app", "gone"]);
    assert!(page.groups[2].panels[0].chips.is_empty());
}

fn api() -> WorkloadKey {
    WorkloadKey::new("shop", "Deployment", "api")
}

fn template(replicas: i64) -> Template {
    let containers = vec![container("app", (Some(0.5), Some(MIB)), (Some(1.0), None))];
    Template { containers, replicas }
}

#[test]
fn a_workload_is_its_largest_pods_and_the_others() {
    let (of, template) = (api(), template(7));
    let pods: Vec<_> = (0..7).map(|at| PodKey::new("shop", &format!("api-{at}"))).collect();
    let mut ring = Ring::default();
    for (at, pod) in pods.iter().enumerate() {
        take(&mut ring, &Key::Pod(pod.clone()), at as f64, MIB);
    }
    take(&mut ring, &Key::Workload(of.clone()), 21.0, 7.0 * MIB);
    for (hash, cpu) in [("7d9f8", 20.0), ("5c6b7", 1.0)] {
        take(&mut ring, &Key::Revision(of.clone(), hash.into()), cpu, MIB);
    }
    // Another's isn't its.
    let other = WorkloadKey::new("shop", "Deployment", "web");
    take(&mut ring, &Key::Revision(other, "abc".into()), 1.0, MIB);
    let mut history = History::default();
    let counts = [("desired", 7.0), ("available", 6.0), ("unavailable", 1.0)];
    said(&mut history, &Of::Replicas(of.clone()), &counts);
    let revisions = BTreeMap::from([("7d9f8".to_owned(), "rev 14 (api:1.4)".to_owned())]);
    let numbers = sampled(&ring, &history, None);
    let page = |view, pods| {
        let shown = Workload {
            of: &of,
            template: &template,
            pods,
            revisions: &revisions,
            scaler: None,
            view,
        };
        workload(&shown, &numbers).groups.remove(0)
    };
    let group = page(None, &pods);
    assert_eq!(
        drawn(&group),
        [
            "CPU: api-6, api-5, api-4, api-3, api-2, other, request × 7, limit × 7",
            "Memory: api-6, api-5, api-4, api-3, api-2, other, request × 7",
            "CPU by revision: rev 5c6b7, rev 14 (api:1.4)",
            "Replicas: available, unavailable, desired",
        ]
    );
    let cpu = &group.panels[0];
    assert_eq!((headline(cpu), cpu.chart.series[5].last()), ("total 21000m", Some(1.0)));
    assert_eq!(texts(cpu), [("600% of request", false), ("300% of limit", false)]);
    assert!(group.panels[3].chart.is_stepped && group.notes.is_empty());

    let group = page(Some(View::EachPod), &pods);
    assert!(drawn(&group)[0].ends_with("api-2, request a pod, limit a pod"));
    assert!(!group.panels[0].chart.is_stacked);
    let many: Vec<_> = (0..51).map(|at| PodKey::new("shop", &format!("api-{at}"))).collect();
    let group = page(Some(View::EachPod), &many);
    assert_eq!(drawn(&group)[0], "CPU: total, request × 7, limit × 7");
    assert_eq!(group.notes.len(), 1);
}

#[test]
fn a_workload_is_read_of_prometheus_as_it_was_ranked() {
    let (of, template) = (api(), template(3));
    let pod = |name, value| line(&[("pod", name)], &[value]);
    let part = |name, value| line(&[(PART, name)], &[value, value]);
    let set = |name, value| line(&[("replicaset", name)], &[value]);
    let mut reading = reading(&[
        ("cpu", vec![line(&[], &[3.0])]),
        ("cpu-largest", vec![pod("api-a", 1.0), pod("api-b", 1.5)]),
        ("memory", vec![]),
        ("revisions", vec![set("api-7d9f8", 2.0), set("api-5c6b7", 1.0)]),
        ("replicas", vec![part("desired", 3.0), part("available", 1.0)]),
        (
            "scaler",
            vec![part("current", 3.0), part("desired", 3.0), part("min", 2.0), part("max", 5.0)],
        ),
    ]);
    reading.ranking.names.insert(Topic::Cpu, vec!["api-b".into(), "gone".into(), "api-a".into()]);
    reading.plan.refused.insert(Topic::Memory, "Too much.".into());
    let scaler = ScaledBy { name: "api-scaler", stands: None };
    let revisions = BTreeMap::new();
    let mut shown = Workload {
        of: &of,
        template: &template,
        pods: &[],
        revisions: &revisions,
        scaler: Some(scaler),
        view: Some(View::Total),
    };
    let page = workload(&shown, &of_prometheus(&reading));
    assert_eq!(titles(&page), ["Deployment", "Autoscaler api-scaler"]);
    let group = &page.groups[0];
    assert_eq!(
        drawn(group),
        [
            "CPU: api-b, api-a, other, request × 3, limit × 3",
            "Memory: total, request × 3",
            "CPU by revision: rev 5c6b7, rev 7d9f8",
            // A StatefulSet doesn't say how many it lacks.
            "Replicas: available, unavailable, desired, HPA min, HPA max",
        ]
    );
    assert_eq!(group.panels[0].chart.series[2].last(), Some(0.5));
    assert_eq!(group.panels[1].why.as_deref(), Some("Too much."));
    assert_eq!(group.panels[3].chart.series[1].last(), Some(2.0));
    shown.view = None;
    let page = workload(&shown, &of_prometheus(&reading));
    assert_eq!(drawn(&page.groups[0])[0], "CPU: api-b, api-a, request a pod, limit a pod");
}

#[test]
fn a_job_counts_its_pods() {
    let of = WorkloadKey::new("shop", "Job", "import");
    let mut history = History::default();
    let counts = [("active", 1.0), ("succeeded", 2.0), ("failed", 0.0)];
    said(&mut history, &Of::Replicas(of.clone()), &counts);
    let (ring, template, revisions) = (Ring::default(), Template::default(), BTreeMap::new());
    let shown = Workload {
        of: &of,
        template: &template,
        pods: &[],
        revisions: &revisions,
        scaler: None,
        view: None,
    };
    let page = workload(&shown, &sampled(&ring, &history, None));
    assert_eq!(
        drawn(&page.groups[0]),
        ["CPU: total", "Memory: total", "Pods: active, succeeded, failed"]
    );
}

fn standing(is_limited: bool) -> Scaler {
    let metric = |name: &str, unit| Metric { name: name.into(), current: None, target: None, unit };
    let metrics = vec![metric("cpu", Counts::Share), metric("queue", Counts::Count)];
    Scaler { current: 5, desired: 6, least: 2, most: 5, is_limited, metrics }
}

#[test]
fn an_autoscaler_stands_between_its_bounds() {
    let of = PodKey::new("shop", "api");
    let key = Of::Scaler(of.clone());
    let mut history = History::default();
    for (at, current) in [2.0, 3.0, 2.0, 3.0, 4.0, 5.0].into_iter().enumerate() {
        let limited = if (1..3).contains(&at) || at == 5 { 1.0 } else { 0.0 };
        let numbers = [
            ("current", current),
            ("desired", 6.0),
            ("least", 2.0),
            ("most", 5.0),
            ("limited", limited),
            ("cpu is", 0.9),
            ("cpu goal", 0.8),
        ]
        .map(|(name, value)| (name.to_owned(), value));
        let at = Now { clock: (END - 75 + 15 * at as i64) * 1_000, ..now() };
        history.take(&key, &numbers.into(), Duration::from_secs(15), at);
    }
    let ring = Ring::default();
    let page = scaler(&of, Some(&standing(true)), &sampled(&ring, &history, None));
    let group = &page.groups[0];
    // The queue was never measured.
    assert_eq!(drawn(group), ["Replicas: current, desired, min, max", "cpu: current, target"]);
    let [replicas, cpu] = &group.panels[..] else { panic!() };
    assert_eq!(headline(replicas), "5 now · 2–5");
    let chips = [("flapping: changed 5 times in 1h", true), ("ScalingLimited", false)];
    assert_eq!(texts(replicas), chips);
    let bands: Vec<_> = replicas.chart.bands.iter().map(|band| band.window).collect();
    let ago =
        |start: i64, end: i64| Window { start: (END - start) * 1_000, end: (END - end) * 1_000 };
    assert_eq!(bands, [ago(60, 30), ago(0, 0)]);
    assert_eq!((headline(cpu), texts(cpu)), ("90% now", vec![("113% of target", true)]));
}

#[test]
fn two_goals_of_one_metric_are_no_sum() {
    let of = |part, kind, value| {
        line(&[(PART, part), ("metric_name", "cpu"), ("metric_target_type", kind)], &[value])
    };
    let reading = reading(&[(
        "scaler-metrics",
        vec![
            of("current", "utilization", 45.0),
            of("target", "utilization", 90.0),
            of("current", "average", 0.25),
            of("target", "average", 0.25),
        ],
    )]);
    let page = scaler(&PodKey::new("shop", "api"), None, &of_prometheus(&reading));
    let said: Vec<_> = page.panels().map(headline).collect();
    assert_eq!(said, ["250m now", "45% now"]);
    let chips: Vec<_> = page.panels().flat_map(texts).collect();
    assert_eq!(chips, [("100% of target", false), ("50% of target", false)]);
}

fn big() -> Machine {
    let usage = |cpu, memory| Some(Usage { cpu, memory });
    let room = Room { allocatable: usage(4.0, 100.0 * MIB), capacity: usage(5.0, 0.0) };
    let spells = vec![
        Spell { title: "DiskPressure", since: None },
        Spell { title: "Cordoned", since: Some((END - 60) * 1_000) },
    ];
    Machine { room, pods: Some(10), spells }
}

#[test]
fn a_node_is_held_against_its_room() {
    let mut ring = Ring::default();
    take(&mut ring, &Key::Node("n-1".into()), 3.8, 10.0 * MIB);
    let mut history = History::default();
    let asks = [("pods", 9.0), ("cpu", 5.0), ("memory", 50.0 * MIB)];
    said(&mut history, &Of::Placed("n-1".into()), &asks);
    let page = node("n-1", &big(), &sampled(&ring, &history, None));
    let group = &page.groups[0];
    // No capacity of nought.
    assert_eq!(
        drawn(group),
        [
            "CPU: CPU, requested, allocatable, capacity",
            "Memory: Memory, requested, allocatable",
            "Pods: pods, allocatable",
        ]
    );
    let [cpu, _, pods] = &group.panels[..] else { panic!() };
    let chips = [("95% of allocatable", true), ("requests 125% of allocatable", true)];
    assert_eq!(texts(cpu), chips);
    assert_eq!((headline(pods), texts(pods)), ("9 active", vec![("90% of allocatable", true)]));
    let bands: Vec<_> = cpu.chart.bands.iter().map(|it| (&*it.title, it.window.start)).collect();
    let quarter = (END - 900) * 1_000;
    assert_eq!(bands, [("DiskPressure", quarter), ("Cordoned", (END - 60) * 1_000)]);
}

#[test]
fn a_node_was_under_pressure_when_prometheus_says_so() {
    let part = |name, value| line(&[(PART, name)], &[value]);
    let reading = reading(&[
        ("cpu", vec![part("usage", 1.0), part("requests", 2.0)]),
        ("memory", vec![part("usage", MIB), part("total", 2.0 * MIB)]),
        ("pods", vec![line(&[], &[4.0])]),
        ("conditions", vec![line(&[("condition", "Unschedulable")], &[1.0, 1.0, 0.0])]),
    ]);
    let page = node("n-1", &Machine::default(), &of_prometheus(&reading));
    let group = &page.groups[0];
    let expected = ["CPU: CPU, requested", "Memory: Memory, node total", "Pods: pods"];
    assert_eq!(drawn(group), expected);
    let bands = &group.panels[0].chart.bands;
    let window = Window { start: (END - 60) * 1_000, end: END * 1_000 };
    assert_eq!((&*bands[0].title, bands[0].window, bands.len()), ("Cordoned", window, 1));
}

#[test]
fn a_nodes_largest_pods_and_its_disks_are_read_by_themselves() {
    let pod = |at: usize| {
        let labels =
            [("namespace", "shop"), ("pod", ["a", "b", "c", "d", "e", "f", "g", "h", "i"][at])];
        line(&labels, &[at as f64])
    };
    let disk = |part, mount, value| line(&[(PART, part), ("mountpoint", mount)], &[value]);
    let reading = reading(&[
        ("cpu-of-pods", (0..9).map(pod).collect()),
        (
            "disks",
            vec![
                disk("used", "/", 95.0 * MIB),
                disk("size", "/", 100.0 * MIB),
                disk("used", "/local", MIB),
            ],
        ),
        ("node-network", vec![]),
    ]);
    let group = largest_pods("n-1", &[], &of_prometheus(&reading));
    assert_eq!(drawn(&group), ["Largest pods' CPU: i, h, g, f, e, d, c, b, other"]);
    assert_eq!(group.panels[0].chart.series[0].id, "shop/i");
    let group = machine("n-1", &of_prometheus(&reading));
    assert_eq!(drawn(&group), ["Disk /: used, size", "Disk /local: used"]);
    let disk = &group.panels[0];
    assert_eq!((headline(disk), texts(disk)), ("95Mi of 100Mi", vec![("95% used", true)]));
    assert_eq!(
        group.notes,
        ["node-exporter has no network interface of this node but virtual ones."]
    );

    let mut ring = Ring::default();
    let small = PodKey::new("shop", "small");
    take(&mut ring, &Key::Node("n-1".into()), 3.0, MIB);
    take(&mut ring, &Key::Pod(small.clone()), 1.0, MIB);
    let history = History::default();
    let group = largest_pods("n-1", &[small], &sampled(&ring, &history, None));
    assert_eq!(drawn(&group), ["Largest pods' CPU: small", "Largest pods' memory: small"]);
}

#[test]
fn a_namespace_is_its_workloads_against_its_quota() {
    let mut ring = Ring::default();
    let share = |owner: &str, namespace: &str| Key::Share {
        namespace: namespace.into(),
        owner: owner.into(),
    };
    take(&mut ring, &Key::Namespace("shop".into()), 3.0, 3.0 * MIB);
    take(&mut ring, &share("Deployment/api", "shop"), 2.0, MIB);
    take(&mut ring, &share("StatefulSet/db", "shop"), 1.0, 2.0 * MIB);
    take(&mut ring, &share("Deployment/pay", "payments"), 1.0, MIB);
    let mut history = History::default();
    said(&mut history, &Of::Phases("shop".into()), &[("Running", 3.0), ("Failed", 0.0)]);
    let quota = Quota { cpu: Some(Held { may: 10.0, has: Some(9.0) }), memory: None };
    let numbers = sampled(&ring, &history, None);
    let page = namespace("shop", Some(&quota), &numbers);
    let group = &page.groups[0];
    let expected =
        ["CPU: api, db, quota (requests), quota used", "Memory: api, db", "Pods by phase: Running"];
    assert_eq!(drawn(group), expected);
    assert_eq!(texts(&group.panels[0]), [("requests 90% of quota", true)]);
    assert!(group.notes.is_empty());
    let page = namespace("shop", Some(&Quota::default()), &numbers);
    assert_eq!(page.groups[0].notes, ["No ResourceQuota on requests here."]);
    // It wasn't read yet.
    assert!(namespace("shop", None, &numbers).groups[0].notes.is_empty());
}

#[test]
fn a_namespaces_quota_is_drawn_as_it_was() {
    let owner = |kind, name, value| line(&[("workload_type", kind), ("workload", name)], &[value]);
    let quota = |resource, kind, value| line(&[("resource", resource), ("type", kind)], &[value]);
    let mut reading = reading(&[
        ("cpu", vec![line(&[], &[4.0])]),
        // The rule writes a kind small.
        ("cpu-largest", vec![owner("deployment", "api", 1.0), owner("Job", "import", 2.0)]),
        (
            "quota",
            vec![
                quota("cpu", "hard", 99.0),
                quota("requests.cpu", "hard", 8.0),
                quota("requests.cpu", "used", 2.0),
            ],
        ),
        ("idle", vec![line(&[(PART, "cpu")], &[0.75]), line(&[(PART, "memory")], &[-1.0])]),
        ("phases", vec![line(&[("phase", "Pending")], &[1.0])]),
    ]);
    let names = vec!["Job/import".into(), "Deployment/api".into()];
    reading.ranking.names.insert(Topic::Cpu, names);
    let page = namespace("shop", None, &of_prometheus(&reading));
    let group = &page.groups[0];
    assert_eq!(
        drawn(group),
        [
            "CPU: import, api, other, quota (requests), quota used",
            "Memory: total",
            "Pods by phase: Pending"
        ]
    );
    let idle = ("requested but idle: 750m on average", false);
    assert_eq!(texts(&group.panels[0]), [("requests 25% of quota", false), idle]);
    assert_eq!(group.panels[0].chart.series[2].last(), Some(1.0));
    assert!(texts(&group.panels[1]).is_empty());
}

fn with_gpus() -> Profile {
    let gpus = GpuLabels {
        pod: "exported_pod",
        namespace: "exported_namespace",
        container: "exported_container",
        names_pods: true,
        node: Some("Hostname"),
        has_instances: true,
    };
    Profile { gpus: Some(gpus), ..Profile::default() }
}

#[test]
fn a_gpu_that_is_held_and_idle_is_said() {
    let gpu = |part, index, pod, values: &[f64]| {
        let labels = [
            (PART, part),
            ("gpu", index),
            ("exported_pod", pod),
            ("exported_namespace", "ml"),
            ("modelName", "H100"),
        ];
        line(&labels, values)
    };
    let reading = reading(&[(
        "gpus",
        vec![
            gpu("busy", "10", "train", &[0.9, 0.8]),
            // Held by two in turn, and it is one GPU.
            gpu("busy", "2", "idle-a", &[0.01, 0.0]),
            gpu("busy", "2", "idle-b", &[0.0, 0.02]),
            gpu("busy", "3", "nvidia-dcgm-exporter-x", &[0.0, 0.0]),
            gpu("used", "10", "train", &[60.0 * MIB]),
            gpu("total", "10", "train", &[80.0 * MIB]),
            gpu("power", "10", "train", &[300.0]),
            gpu("heat", "10", "train", &[71.0]),
            gpu("odd", "11", "train", &[1.0]),
        ],
    )]);
    let profile = with_gpus();
    let numbers = Numbers { profile: Some(&profile), ..of_prometheus(&reading) };
    let page = node("n-1", &Machine::default(), &numbers);
    let group = &page.groups[1];
    assert_eq!(
        drawn(group),
        [
            "GPU utilisation: GPU 2, GPU 3, GPU 10",
            "GPU memory: GPU 10, total",
            "GPU power: GPU 10",
            "GPU temperature: GPU 10"
        ]
    );
    let said: Vec<_> = group.panels.iter().map(headline).collect();
    assert_eq!(said, ["27% now · H100", "60Mi of 80Mi", "300 W now", "hottest 71 °C"]);
    // Nobody holds the third: the exporter only says its own name.
    assert_eq!(texts(&group.panels[0]), [("1 held GPU idle", true)]);
    let note = "GPU 2, held by ml/idle-a, ml/idle-b, was idle all this time (never above 2%): it \
                is held and paid for, and nobody uses it.";
    assert_eq!(group.notes, [note]);
}

#[test]
fn a_part_of_a_gpu_is_named_and_the_busiest_are_drawn() {
    let gpu = |part, index: usize, value: f64| {
        let index = index.to_string();
        let labels =
            [(PART, part), ("gpu", &*index), ("GPU_I_PROFILE", "1g.10gb"), ("GPU_I_ID", "7")];
        line(&labels, &[value, value])
    };
    let mut lines: Vec<_> = (0..14).map(|at| gpu("engine", at, 0.1 + at as f64 / 100.0)).collect();
    // What the device says of itself isn't its part's.
    lines.push(gpu("busy", 13, 0.0));
    lines.push(gpu("used", 20, MIB));
    let reading = reading(&[("gpus", lines)]);
    let profile = with_gpus();
    let numbers = Numbers { profile: Some(&profile), ..of_prometheus(&reading) };
    let page = pod(&PodKey::new("ml", "train"), &[], &numbers);
    let group = &page.groups[1];
    let busy = &group.panels[0].chart.series;
    assert_eq!((busy.len(), &*busy[0].name), (12, "pod · GPU 2 · MIG 1g.10gb #7"));
    assert_eq!(busy[11].last(), Some(0.23));
    assert_eq!(group.notes.len(), 2);
    assert_eq!(group.notes[1], "3 more GPUs aren't drawn: these are the 12 busiest.");
}

#[test]
fn a_saved_query_is_drawn_or_says_why_not() {
    let code = |code: usize| line(&[("code", &*code.to_string())], &[code as f64]);
    let mut reading = reading(&[
        ("saved-0", (0..14).map(code).collect()),
        ("saved-1", (0..14).map(code).collect()),
        ("saved-2", vec![]),
        // Answers to what isn't asked for any more.
        ("saved-3", vec![code(1)]),
        ("saved-6", vec![code(1)]),
        ("saved-4", vec![line(&[("job", "x")], &[0.5])]),
    ]);
    reading.plan.refused_saved.insert(3, "it has to name the workload.".into());
    let query = |title: &str, unit| Saved { title: title.into(), unit };
    let queries = [
        query("Requests", Unit::PerSecond),
        query("Latency", Unit::Seconds),
        query("None", Unit::Count),
        query("Refused", Unit::Count),
        query("Errors", Unit::Ratio),
        query("Unread", Unit::Count),
        query("One too many", Unit::Count),
    ];
    let group = saved(&api(), &queries, &of_prometheus(&reading));
    let said: Vec<_> = group.panels.iter().map(headline).collect();
    assert_eq!(said, ["14 lines", "14 lines", "50% now"]);
    let requests = &group.panels[0].chart.series;
    assert_eq!((requests.len(), &*requests[0].name, requests[12].last()), (13, "13", Some(1.0)));
    assert_eq!(group.panels[1].chart.series.len(), 12);
    assert_eq!(
        group.notes,
        [
            "1 more saved queries aren't asked: at most 6 are.",
            "“Latency”: 2 more lines aren't drawn: these are the largest.",
            "“None”: Prometheus has nothing for this workload in this time.",
            "“Refused”: it has to name the workload.",
        ]
    );
}

#[test]
fn a_line_isnt_named_by_our_own_label() {
    let of = |part: &str| {
        let labels = [(PART, part), ("code", part)];
        labels.map(|(name, value)| (name.to_owned(), value.to_owned())).into()
    };
    let lines: [BTreeMap<_, _>; 2] = ["a", "b"].map(of);
    assert_eq!(names(&lines.iter().collect::<Vec<_>>()), ["a", "b"]);
}

#[test]
fn four_changes_an_hour_are_no_flapping() {
    let count = |values: &[f64]| {
        let current = line(&[(PART, "current")], values);
        let reading = reading(&[("scaler", vec![current])]);
        let page = scaler(&PodKey::new("shop", "api"), None, &of_prometheus(&reading));
        page.groups[0].panels[0].chips.len()
    };
    assert_eq!(count(&[1.0, 2.0, 1.0, 2.0, 1.0]), 0);
    assert_eq!(count(&[1.0, 2.0, 1.0, 2.0, 1.0, 2.0]), 1);
}

#[test]
fn what_is_sampled_isnt_asked_of_prometheus() {
    let node = Subject::Node("n-1".into());
    assert_eq!(topics(&node, true), [Topic::Gpus].into());
    assert!(topics(&node, false).contains(&Topic::Cpu));
    assert!(topics(&Subject::Namespace("shop".into()), true).is_empty());
    // What is further down is asked for by itself.
    let further = [Later::LargestPods, Later::Machine, Later::Saved].map(Later::topics);
    assert!(further.iter().flatten().all(|topic| !topics(&node, false).contains(topic)));
}

#[test]
fn a_group_is_there_before_it_is_read() {
    let node = Subject::Node("n-1".into());
    assert_eq!(later(&node, &Profile::default(), 0), [Later::LargestPods, Later::Machine]);
    let known = |metrics: &[&str]| Profile {
        metrics: Some(metrics.iter().map(|name| ((*name).to_owned(), 1)).collect()),
        node_label: None,
        ..Profile::default()
    };
    assert_eq!(later(&node, &known(&["up"]), 0), []);
    let workload = Subject::Workload {
        namespace: "shop".into(),
        kind: "Deployment".into(),
        name: "api".into(),
        scaler: None,
    };
    assert_eq!(later(&workload, &Profile::default(), 0), []);
    assert_eq!(later(&workload, &Profile::default(), 2), [Later::Saved]);
}

#[test]
fn six_hours_are_shown_by_the_minute() {
    let of = PodKey::new("shop", "api-1");
    let mut ring = Ring::default();
    for ago in 0..40 {
        let usage = Usage { cpu: f64::from(ago % 4), memory: f64::from(ago % 4) * MIB };
        let point = Point { at: (END - i64::from(40 - ago) * 15) * 1_000, usage };
        ring.take(&Key::Pod(of.clone()), Kept::Page, point, Duration::from_secs(15), now());
    }
    let history = History::default();
    let mut numbers = sampled(&ring, &history, None);
    numbers.samples.as_mut().unwrap().back = Back::SixHours;
    let page = pod(&of, &[], &numbers);
    let [cpu, memory] = &page.groups[0].panels[..] else { panic!() };
    let whole = |panel: &Panel| panel.chart.series[0].points().nth(3).unwrap().1;
    // Of memory the highest is what counts.
    assert_eq!((whole(cpu), whole(memory)), (1.5, 3.0 * MIB));
    assert_eq!((cpu.chart.step, cpu.chart.window.length()), (60_000, 6 * 3_600_000));
    // A part of it is still held against the same.
    let window = Window { start: (END - 120) * 1_000, end: END * 1_000 };
    let page = page.within(window);
    assert!(page.panels().all(|panel| panel.chart.window == window));
}

#[test]
fn a_level_of_the_pages_is_no_line() {
    let reading = reading(&[("cpu", vec![line(&[("container", "app")], &[f64::INFINITY])])]);
    let odd = container("app", (Some(f64::INFINITY), None), (Some(1.0), None));
    let page = pod(&PodKey::new("shop", "api"), &[odd], &of_prometheus(&reading));
    let roles: Vec<_> = page.groups[1].panels[0].chart.series.iter().map(|it| it.role).collect();
    assert_eq!(roles, [Role::Line, Role::Level(Level::Limit)]);
}

/// Its part, its labels, its points.
type Odd = (usize, usize, Vec<(i64, f64)>);

fn anything() -> impl Strategy<Value = Vec<Odd>> {
    let value = prop_oneof![
        Just(f64::INFINITY),
        Just(f64::MAX),
        Just(f64::MIN),
        Just(0.0),
        any::<f64>(),
        0.0..1e12
    ];
    let at = prop_oneof![any::<i64>(), (END - 4_000) * 1_000..(END + 100) * 1_000];
    let points = proptest::collection::vec((at, value), 0..6);
    proptest::collection::vec((0..12_usize, 0..4_usize, points), 0..12)
}

proptest! {
    /// Prometheus may say anything.
    #[test]
    fn no_page_breaks_on_an_odd_answer(lines in anything(), replicas in any::<i64>()) {
        const PARTS: [&str; 12] = ["", "usage", "requests", "total", "used", "limit", "current",
            "target", "busy", "power", "desired", "available"];
        const LABELS: [&str; 14] = ["container", "pod", "namespace", "workload", "workload_type",
            "replicaset", "phase", "resource", "type", "condition", "mountpoint", "metric_name",
            "metric_target_type", "gpu"];
        let line = |(part, name, points): (usize, usize, Vec<_>)| {
            let name = ["", "a", "9999999999999999999999", "é/"][name];
            let labels = LABELS.iter().map(|label| ((*label).to_owned(), name.to_owned()));
            let labels = labels.chain([(PART.to_owned(), PARTS[part].to_owned())]).collect();
            overterm_kube_prometheus::answer::Series { labels, points }
        };
        let lines: Vec<_> = lines.into_iter().map(line).collect();
        let ids = ["cpu", "memory", "cpu-largest", "memory-largest", "peaks", "resident",
            "throttling", "network", "storage", "restarts", "revisions", "replicas", "scaler",
            "scaler-metrics", "pods", "conditions", "cpu-of-pods", "memory-of-pods", "phases",
            "quota", "idle", "disks", "node-network", "gpus", "saved-0"];
        let mut reading = reading(&ids.map(|id| (id, Vec::new())));
        for id in ids {
            reading.answers.insert(id.into(), Arc::new(lines.clone()));
        }
        reading.ranking.names.insert(Topic::Cpu, vec!["a".into(), "a/a".into()]);
        let profile = with_gpus();
        let numbers = Numbers { profile: Some(&profile), ..of_prometheus(&reading) };
        pod(&PodKey::new("a", "a"), &[container("a", (None, None), (None, None))], &numbers);
        let (of, template) = (api(), template(replicas));
        let shown = Workload {
            of: &of,
            template: &template,
            pods: &[],
            revisions: &BTreeMap::new(),
            scaler: Some(ScaledBy { name: "a", stands: None }),
            view: None,
        };
        workload(&shown, &numbers);
        node("a", &big(), &numbers);
        largest_pods("a", &[], &numbers);
        machine("a", &numbers);
        namespace("a", None, &numbers);
        saved(&of, &[Saved { title: "a".into(), unit: Unit::Count }], &numbers);
    }
}
