//! The Metrics tab against a made-up metrics-server and a made-up Prometheus: what is asked
//! of them, and only while the charts are looked at.

use std::sync::atomic::{AtomicI64, Ordering};

use gpui::point;
use overterm_chart::Window as Time;
use overterm_kube::settings::{Metrics, SavedChart};
use overterm_kube_detail::detail::Logs;
use overterm_kube_detail::tab::Tab;
use overterm_kube_fake::Reply;
use overterm_kube_fake::api::{Group, version};
use overterm_kube_prometheus::reads::When;
use overterm_kube_prometheus::span::Range;
use overterm_kube_rows::shown::Layout;
use serde_json::{Value, json};

use super::detail::speaks;
use super::*;
use crate::detail::metrics::span::{Has, Source};

const MEASURED: &str = "/apis/metrics.k8s.io/v1beta1";
const PROMETHEUS: &str = "/api/v1/namespaces/monitoring/services/prometheus:9090/proxy/api/v1/";
const NODE: &str = "/api/v1/nodes/one";

fn unescaped(text: &str) -> String {
    let mut out = Vec::new();
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        out.push(if byte == b'%' {
            let digits = [bytes.next().unwrap(), bytes.next().unwrap()];
            u8::from_str_radix(str::from_utf8(&digits).unwrap(), 16).unwrap()
        } else {
            byte
        });
    }
    String::from_utf8(out).unwrap()
}

/// A time as Kubernetes writes it.
pub fn stamp(at: i64) -> String {
    let at = jiff::Timestamp::from_second(at).unwrap();
    at.strftime("%Y-%m-%dT%H:%M:%SZ").to_string()
}

/// metrics-server, whose every answer is a quarter of a minute newer than the one before.
pub fn measures(fake: &Fake) {
    let count = AtomicI64::new(0);
    let began = clusters::wall() / 1_000 - 14 * 60;
    fake.makes(MEASURED, move |path| {
        let count = count.fetch_add(1, Ordering::Relaxed);
        let at = stamp((began + count * 15).min(clusters::wall() / 1_000));
        let wave = 60 + (count % 9) * 12;
        let container = |name: &str, cpu: i64, memory: i64| {
            json!({ "name": name, "usage": { "cpu": format!("{cpu}m"), "memory": format!("{memory}Mi") } })
        };
        let pod = |name: &str, more: i64| {
            json!({ "metadata": { "name": name, "namespace": "shop" }, "timestamp": at,
                "window": "15s", "containers": [
                    container("app", wave + more, 120 + wave / 4), container("proxy", 6, 18)] })
        };
        let node = json!({ "metadata": { "name": "one" }, "timestamp": at, "window": "15s",
            "usage": { "cpu": format!("{}m", 900 + wave), "memory": "5120Mi" } });
        let path = path.split('?').next().unwrap();
        let body = match path.rsplit('/').next().unwrap() {
            "pods" => json!({ "items": [pod("cart-7f9", 0), pod("cart-8a1", 25)] }),
            "nodes" => json!({ "items": [node] }),
            "one" => node,
            name => pod(name, 0),
        };
        Reply::json(200, body.to_string())
    });
}

/// A Prometheus behind the API server, with what cAdvisor, kube-state-metrics and
/// node-exporter have.
pub fn queried(fake: &Fake) {
    const NAMES: [&str; 11] = [
        "container_cpu_usage_seconds_total",
        "container_memory_working_set_bytes",
        "container_network_receive_bytes_total",
        "kube_pod_status_phase",
        "kube_pod_container_resource_requests",
        "kube_pod_owner",
        "kube_replicaset_owner",
        "node_uname_info",
        "node_filesystem_avail_bytes",
        "node_filesystem_size_bytes",
        "node_network_receive_bytes_total",
    ];
    fake.makes(PROMETHEUS, |path| {
        let (path, asked) = path.split_once('?').unwrap();
        let of = |name: &str| {
            let mut parts = asked.split('&').filter_map(|it| it.split_once('='));
            parts.find(|it| it.0 == name).map(|it| unescaped(it.1))
        };
        let query = of("query").unwrap_or_default();
        let data = if path.ends_with("_range") {
            let number = |name| of(name).unwrap().parse::<i64>().unwrap();
            let unit = |text: &str| {
                let (count, unit) = text.split_at(text.len() - 1);
                let seconds = [("s", 1), ("m", 60), ("h", 3_600)];
                let seconds = seconds.iter().find(|it| it.0 == unit).unwrap().1;
                count.parse::<i64>().unwrap() * seconds
            };
            let (start, end, step) = (number("start"), number("end"), unit(&of("step").unwrap()));
            let is_bytes = query.contains("memory") || query.contains("filesystem");
            let base = if is_bytes { 180_000_000.0 } else { 0.12 };
            let values: Vec<_> = (0..=(end - start) / step)
                .map(|at| {
                    let wave = f64::from(i32::try_from(at % 40).unwrap()) / 80.0;
                    json!([start + at * step, (base * (1.0 + wave)).to_string()])
                })
                .collect();
            // Only what is asked for in parts says which part it is.
            let named = query.split("\"overterm_s\",\"").skip(1);
            let mut parts: Vec<_> = named.filter_map(|it| it.split('"').next()).collect();
            if parts.is_empty() {
                parts.push("");
            }
            let of = |part: &&str| {
                let mut labels = json!({ "container": "app", "pod": "cart-7f9",
                    "namespace": "shop", "node": "one", "mountpoint": "/", "device": "eth0" });
                if !part.is_empty() {
                    labels["overterm_s"] = json!(part);
                }
                json!({ "metric": labels, "values": values })
            };
            json!({ "resultType": "matrix", "result": parts.iter().map(of).collect::<Vec<_>>() })
        } else {
            let row = |labels: Value, value: &str| json!({ "metric": labels, "value": [1, value] });
            let rows = if query.starts_with("count by (__name__)") {
                NAMES.iter().map(|it| row(json!({ "__name__": it }), "100")).collect()
            } else if query.contains("kube_node_info") {
                vec![row(json!({ "overterm_s": "cadvisor", "job": "kubelet" }), "9")]
            } else if query.starts_with("600 /") {
                vec![row(json!({}), "30")]
            } else if query.contains("_over_time(") {
                let labels = json!({ "pod": "cart-7f9", "namespace": "shop", "container": "app",
                    "workload": "cart", "workload_type": "deployment" });
                vec![row(labels, if query.contains("memory") { "94371840" } else { "0.2" })]
            } else {
                vec![row(json!({ "pod": "cart-7f9" }), "1")]
            };
            json!({ "resultType": "vector", "result": rows })
        };
        Reply::json(200, json!({ "status": "success", "data": data }).to_string())
    });
}

/// A node with one pod on it.
pub fn node(fake: &Fake) {
    let node = json!({ "kind": "Node", "apiVersion": "v1",
        "metadata": { "name": "one", "uid": "n", "resourceVersion": "5",
            "creationTimestamp": "2026-10-01T10:00:00Z" },
        "status": { "capacity": { "cpu": "4", "memory": "16Gi", "pods": "58" },
            "allocatable": { "cpu": "3920m", "memory": "15Gi", "pods": "58" } } });
    fake.list("/api/v1/nodes", |it| it.put("", "one", "Ready"));
    fake.says(NODE, Some(Reply::json(200, node.to_string())));
}

/// The small cluster with autoscalers and quotas, and a metrics-server or none.
pub fn served(is_measured: bool) -> Api {
    let mut api = shop();
    api.group("").versions[0].resources.push(resource("resourcequotas", "ResourceQuota", &[]));
    let scalers = resource("horizontalpodautoscalers", "HorizontalPodAutoscaler", &["hpa"]);
    let versions = vec![version("v2", vec![scalers])];
    api.groups.push(Group { name: "autoscaling", versions });
    api.groups.retain(|it| is_measured || it.name != "metrics.k8s.io");
    api.that_resizes()
}

/// Who scales the Deployment there is.
pub fn scaler(fake: &Fake) {
    let path = "/apis/autoscaling/v2/namespaces/shop/horizontalpodautoscalers";
    let scaler = json!({ "metadata": { "name": "cart-scaler", "namespace": "shop" },
        "spec": { "scaleTargetRef": { "kind": "Deployment", "name": "cart" }, "minReplicas": 2,
            "maxReplicas": 9 },
        "status": { "currentReplicas": 3, "desiredReplicas": 3 } });
    let list = json!({ "kind": "HorizontalPodAutoscalerList", "items": [scaler] });
    fake.says(path, Some(Reply::json(200, list.to_string())));
    fake.says(&format!("{path}/cart-scaler"), Some(Reply::json(200, scaler.to_string())));
}

pub fn with_prometheus() -> Options {
    let query = "sum(rate(orders_total{namespace=\"$namespace\",pod=~\"$pods\"}[$interval]))";
    let orders =
        SavedChart { title: "Orders".into(), query: query.into(), unit: Some("perSecond".into()) };
    let set = ContextSettings {
        prometheus: Some("monitoring/prometheus:9090".into()),
        charts: vec![orders],
        ..Default::default()
    };
    let mut options = options();
    options.contexts.insert("fake-dev".into(), set);
    options
}

impl Stage {
    pub fn charted(options: Options, is_measured: bool, cx: &mut TestAppContext) -> Self {
        let mut stage = Self::with(options, cx);
        stage.fake.serves(served(is_measured));
        scaler(&stage.fake);
        speaks(&stage.fake);
        measures(&stage.fake);
        queried(&stage.fake);
        node(&stage.fake);
        stage.toggle();
        stage.until("its pods are there", |it| it.names().len() == 2);
        // Here it is about the tab alone.
        let hidden = ["metrics.cpu", "metrics.memory"].map(ToOwned::to_owned).to_vec();
        stage.update(|it, _, cx| it.set_layout(Layout { hidden, ..it.layout.clone() }, cx));
        stage
    }

    fn kind(&mut self, kind: &str, first: &str) {
        self.types(":");
        self.types(kind);
        self.keys("enter");
        self.until(kind, |it| it.names().first().is_some_and(|it| it == first));
    }

    /// The charts that have a line.
    pub fn drawn(&mut self) -> Vec<String> {
        self.update(|it, _, _| it.opened_detail().map(|it| it.drawn_panels()).unwrap_or_default())
    }

    /// What Prometheus was asked, as it was written.
    fn queries(&self) -> Vec<String> {
        let asked = self.all_asked().into_iter().filter(|it| it.contains(PROMETHEUS));
        asked.map(|it| unescaped(&it)).collect()
    }

    pub fn passes(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.cx.executor().advance_clock(Duration::from_secs(1));
            self.cx.run_until_parked();
        }
        std::thread::sleep(Duration::from_millis(30));
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn a_pods_charts_are_sampled_only_while_they_show(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(options(), true, cx);
    assert!(stage.asked(MEASURED) <= 1, "the list, before its columns were hidden");
    stage.keys("down");
    stage.types("m");
    let last = "Pod/shop/cart-7f9/container/app/cpu".to_owned();
    stage.until("its containers' too", |it| it.drawn().contains(&last));
    let drawn = stage.drawn();
    for id in ["memory", "container/app/cpu", "container/proxy/memory"] {
        assert!(drawn.iter().any(|it| it.ends_with(id)), "{id}: {drawn:?}");
    }
    assert!(stage.queries().is_empty(), "nobody said that there is a Prometheus");
    let asked = stage.asked(MEASURED);
    stage.passes(40);
    let more = stage.asked(MEASURED);
    assert!(more > asked && more <= asked + 4, "{asked} then {more}");
    // Another tab, and then nobody at all.
    stage.types("i");
    let asked = stage.asked(MEASURED);
    stage.passes(60);
    assert_eq!(stage.asked(MEASURED), asked);
    stage.types("m");
    stage.until("it goes on", |it| it.asked(MEASURED) > asked);
    stage.toggle();
    let asked = stage.asked(MEASURED);
    stage.passes(60);
    assert_eq!(stage.asked(MEASURED), asked);
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn without_anybody_there_it_stops(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(options(), true, cx);
    stage.keys("down");
    stage.types("m");
    stage.until("a line", |it| !it.drawn().is_empty());
    stage.passes(15 * 60 + 5);
    assert!(stage.update(|it, _, _| it.charting.is_paused));
    let asked = stage.asked(MEASURED);
    stage.passes(60);
    assert_eq!(stage.asked(MEASURED), asked);
    stage.update(|it, _, cx| it.resume(cx));
    stage.until("it goes on", |it| it.asked(MEASURED) > asked);
}

#[gpui::test]
fn without_a_metrics_server_it_says_so(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(options(), false, cx);
    stage.keys("down");
    stage.types("m");
    stage.until("the object", |it| {
        it.update(|it, _, _| it.opened_detail().unwrap().kept.read(|it| it.object().is_some()))
    });
    stage.until("a sentence", |it| {
        it.update(|it, _, cx| it.why_no_charts(cx)).contains("metrics.k8s.io")
    });
    assert!(stage.asked(MEASURED) <= 1, "the list, before its columns were hidden");
}

#[gpui::test]
fn a_context_may_have_no_metrics(cx: &mut TestAppContext) {
    let mut options = options();
    let set = ContextSettings { metrics: Some(Metrics::Nothing), ..Default::default() };
    options.contexts.insert("fake-dev".into(), set);
    let mut stage = Stage::charted(options, true, cx);
    stage.keys("down");
    stage.types("m");
    stage.passes(30);
    assert_eq!(stage.asked(MEASURED) + stage.queries().len(), 0);
    let why = stage.update(|it, _, cx| it.why_no_charts(cx));
    assert_eq!(why, "Metrics are off for this context (its metrics setting is none).");
}

#[gpui::test]
fn prometheus_is_asked_for_what_shows(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(with_prometheus(), false, cx);
    stage.passes(20);
    assert!(stage.queries().is_empty(), "no chart shows");
    stage.keys("down");
    stage.types("m");
    stage.passes(30);
    stage.until("a line", |it| it.drawn().iter().any(|it| it.ends_with("/cpu")));
    let ranged = |it: &Stage| it.queries().iter().filter(|it| it.contains("query_range")).count();
    let asked = ranged(&stage);
    // Another range is another question.
    stage.types(".");
    stage.until("six hours", |it| ranged(it) > asked);
    assert!(stage.update(|it, _, _| it.charting.range == Some(Range::SixHours)));
    // A part of it is asked for by itself, and Esc goes back to all of it.
    let now = clusters::wall();
    let window = Time { start: now - 2 * 3_600_000, end: now - 3_600_000 };
    let asked = ranged(&stage);
    stage.update(|it, _, cx| it.zoomed(window, cx));
    stage.until("the part", |it| ranged(it) > asked);
    let when = stage.update(|it, _, cx| it.source_of_charts(cx)).when();
    assert!(matches!(when, Some(When::Between { .. })), "{when:?}");
    stage.keys("escape");
    let when = stage.update(|it, _, cx| it.source_of_charts(cx)).when();
    assert_eq!(when, Some(When::Last(Range::SixHours)));
    assert!(stage.update(|it, _, _| it.opened_detail().is_some()));
    // The six hours were left before they were all read, so they may be read again first.
    stage.until("what it asks", |it| {
        let text = it.update(|it, _, cx| it.queries_of("Pod/shop/cart-7f9/cpu", cx));
        text.is_some_and(|it| it.contains("container_cpu_usage_seconds_total"))
    });
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn what_is_further_down_waits_until_it_is_on_the_screen(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(with_prometheus(), true, cx);
    stage.kind("nodes", "one");
    stage.keys("down");
    stage.types("m");
    stage.until("a line", |it| it.drawn().contains(&"Node/one/cpu".to_owned()));
    // Nothing is further down before Prometheus has said what it holds, and what is there
    // goes down again with each chart above that gets its line.
    stage.until("all that is above", |it| {
        let place = it.cx.debug_bounds("Disks and network (node-exporter)");
        place.is_some() && it.drawn().len() == 3
    });
    stage.passes(20);
    let of_disks =
        |it: &Stage| it.queries().iter().any(|it| it.contains("node_filesystem_size_bytes{"));
    assert!(!of_disks(&stage), "{:#?}", stage.queries());
    stage.update(|it, _, cx| {
        it.opened_detail().unwrap().scroll.set_offset(point(px(0.0), px(-5_000.0)));
        cx.notify();
    });
    stage.until("its disks", |it| of_disks(it));
}

#[gpui::test]
fn a_workloads_first_250_pods_are_marked(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(options(), true, cx);
    let pod: Value = {
        let ended = json!({ "reason": "OOMKilled", "exitCode": 137,
            "finishedAt": stamp(clusters::wall() / 1_000 - 120) });
        json!({ "metadata": { "name": "cart-7f9", "namespace": "shop", "uid": "p" },
            "spec": { "containers": [{ "name": "app" }] },
            "status": { "containerStatuses": [{ "name": "app", "restartCount": 2,
                "lastState": { "terminated": ended } }] } })
    };
    let list = json!({ "kind": "PodList", "metadata": { "continue": "more" }, "items": [pod] });
    let path = "/api/v1/namespaces/shop/pods?labelSelector=app%3Dcart&limit=250";
    stage.fake.says(path, Some(Reply::json(200, list.to_string())));
    stage.kind("deploy", "cart");
    stage.keys("down");
    stage.types("m");
    stage.until("a line", |it| !it.drawn().is_empty());
    let note = "More than 250 pods: restarts and OOMKills are marked for the first 250 read.";
    stage.until("the note", |it| {
        it.update(|it, _, _| it.opened_detail().unwrap().chart_notes().contains(&note.to_owned()))
    });
    assert_eq!(stage.asked("horizontalpodautoscalers?limit=250"), 1, "who scales it");
    stage
        .until("its scaler is followed", |it| it.asked("horizontalpodautoscalers/cart-scaler") > 0);
    stage.passes(61);
    stage.until("once a minute", |it| it.asked("pods?labelSelector=app%3Dcart&limit=250") == 2);
    // What a mark is about opens from it: the log before that end.
    let id = stage.update(|it, _, _| it.opened_detail().unwrap().mark_of_container("app"));
    stage.update(|it, _, cx| it.open_marked(&id.unwrap(), cx));
    stage.until("the log before", |it| {
        it.update(|it, _, _| {
            let opened = it.opened_detail().unwrap();
            let is_previous =
                opened.kept.read(|it| matches!(it.logs(), Logs::One(log) if log.is_previous));
            it.tab == Tab::Logs && &*opened.place.name == "cart-7f9" && is_previous
        })
    });
}

#[gpui::test]
fn what_a_pod_uses_is_on_its_overview(cx: &mut TestAppContext) {
    use crate::detail::usage::Uses;
    let mut stage = Stage::charted(options(), true, cx);
    stage.kind("po", "cart-7f9");
    let of_pod = format!("{MEASURED}/namespaces/shop/pods/cart-7f9");
    assert_eq!(stage.asked(&of_pod), 0);
    stage.keys("down enter");
    stage.update(|it, _, cx| it.show_tab(Tab::Overview, cx));
    let uses = |it: &mut Stage| it.update(|it, _, cx| it.pod_uses(cx));
    stage.until("it is read", |it| matches!(uses(it), Some(Uses::Read(..))));
    let Some(Uses::Read(lines, _)) = uses(&mut stage) else { panic!() };
    assert_eq!(lines.iter().map(|it| &*it.container).collect::<Vec<_>>(), ["app", "proxy"]);
    assert!(lines[0].memory.ends_with("of its 256Mi limit"), "{lines:?}");
    // Another tab needs none of it.
    stage.update(|it, _, cx| it.show_tab(Tab::Yaml, cx));
    let count = stage.asked(&of_pod);
    stage.cx.executor().advance_clock(Duration::from_secs(120));
    stage.cx.run_until_parked();
    assert_eq!((stage.asked(&of_pod), uses(&mut stage)), (count, None));
}

#[gpui::test]
fn a_chart_leads_to_what_was_logged_then(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(options(), true, cx);
    stage.kind("po", "cart-7f9");
    stage.keys("down");
    stage.types("m");
    stage.update(|it, _, cx| it.log_from(Some("proxy".into()), 1_793_700_123_456, cx));
    stage.until("its log from then", |it| it.asked("container=proxy&sinceTime=") == 1);
    let asked = stage.all_asked().into_iter().rfind(|it| it.contains("/log?")).unwrap();
    assert!(asked.contains("limitBytes=8388608") && !asked.contains("follow"), "{asked}");
    let line = stage.update(|it, _, _| it.detail_as_kubectl()).unwrap();
    assert!(line.contains("-c proxy --since-time=2026-"), "{line}");
    stage.until("it is over", |it| it.log().lines().count() == 4);
    stage.press("Whole Log");
    stage.until("the whole", |it| it.asked("container=proxy&follow=true") == 1);
}

#[gpui::test]
fn a_chart_stands_apart_and_goes_on_without_its_page(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(options(), true, cx);
    let button = |it: &mut Stage| it.cx.debug_bounds("aside kubernetes-chart").is_some();
    assert!(!button(&mut stage), "there is none to show");
    stage.keys("down");
    stage.types("m");
    let id = "Pod/shop/cart-7f9/container/app/cpu";
    stage.until("its chart", |it| it.drawn().iter().any(|it| it == id));
    stage.update(|it, _, cx| it.expand(id, cx));
    let apart = |it: &mut Stage| {
        let chart = it.host.chart.borrow().clone().unwrap();
        chart.read_with(&it.cx, |it, _| it.says())
    };
    stage.until("it stands there", |it| apart(it) == Some((id.to_owned(), true)));
    assert!(button(&mut stage));
    // The page goes: its chart is read on, and no list for it.
    stage.toggle();
    assert!(!stage.update(|it, _, _| it.is_shown) && stage.update(|it, _, _| it.is_lending()));
    let asked = stage.all_asked().len();
    stage.passes(40);
    let more = stage.all_asked().split_off(asked);
    assert!(more.iter().any(|it| it.starts_with(MEASURED)), "{more:?}");
    assert!(!more.iter().any(|it| it.starts_with("/api/v1/pods")), "{more:?}");
    // Nobody is there for a quarter of an hour: it stops as the tab does.
    stage.passes(15 * 60);
    assert!(stage.update(|it, _, _| it.charting.is_paused));
    stage.update(|it, _, cx| it.resume(cx));
    // The page is on something else: it stays as it was, and says of when.
    stage.toggle();
    stage.keys("escape");
    stage.until("no longer", |it| apart(it) == Some((id.to_owned(), false)));
    stage.press("Show in Kubernetes");
    stage.until("it is followed again", |it| apart(it) == Some((id.to_owned(), true)));
    assert!(stage.update(|it, _, _| it.tab == Tab::Metrics && it.is_lending()));
    // Given back, nothing is read for it.
    stage.press("close the chart");
    assert_eq!(apart(&mut stage), None);
    assert!(!stage.update(|it, _, _| it.is_lending()) && !button(&mut stage));
    stage.toggle();
    let asked = stage.asked(MEASURED);
    stage.passes(60);
    assert_eq!(stage.asked(MEASURED), asked);
}

#[gpui::test]
fn an_agent_is_asked_about_a_chart(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(options(), true, cx);
    stage.keys("down");
    stage.types("m");
    let id = "Pod/shop/cart-7f9/container/app/cpu";
    stage.until("its chart", |it| it.drawn().iter().any(|it| it == id));
    let asked = stage.all_asked().len();
    stage.update(|it, _, cx| it.ask_about_chart(id, cx));
    let told = stage.told();
    assert!(told.subject.ends_with(" of Pod shop/cart-7f9"), "{}", told.subject);
    let text = &told.text;
    assert!(text.starts_with("A chart of Pod shop/cart-7f9, in context fake-dev: "), "{text}");
    assert!(text.contains("\napp · ") && text.contains("last ") && told.is_made, "{text}");
    assert!(!text.contains("proxy · "), "the others are left out: {text}");
    let more = stage.all_asked().split_off(asked);
    assert!(more.iter().all(|it| it.starts_with(MEASURED)), "nothing is read for it: {more:?}");
    // One that went meanwhile is none.
    stage.update(|it, _, cx| it.ask_about_chart("Pod/shop/gone/cpu", cx));
    assert!(!stage.has_told());
}

#[gpui::test]
fn a_workload_that_wont_show_its_pods_is_said_and_left(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(options(), true, cx);
    let refusal = json!({ "kind": "Status", "code": 403, "reason": "Forbidden",
        "message": "pods is forbidden" });
    let path = "/api/v1/namespaces/shop/pods?labelSelector=app%3Dcart&limit=250";
    stage.fake.says(path, Some(Reply::json(403, refusal.to_string())));
    stage.kind("deploy", "cart");
    stage.keys("down");
    stage.types("m");
    stage.until("the reason", |it| {
        it.update(|it, _, _| {
            let notes = it.opened_detail().unwrap().chart_notes();
            notes.iter().any(|it| it.starts_with("Its pods' restarts couldn't be read: "))
        })
    });
    let asked = stage.asked("pods?labelSelector=app%3Dcart&limit=250");
    stage.passes(130);
    assert_eq!(stage.asked("pods?labelSelector=app%3Dcart&limit=250"), asked);
}

#[test]
fn what_there_is_decides_what_is_offered() {
    let has = Has { samples: true, prometheus: false };
    assert!(
        !has.offers(Range::Week) && matches!(has.source(Range::Live, None), Source::Samples(_))
    );
}

/// How often a week's usage was asked for.
fn weeks(stage: &Stage) -> usize {
    stage.queries().iter().filter(|it| it.contains("quantile_over_time(0.95")).count()
}

#[gpui::test]
fn sizing_is_asked_once_on_a_press(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(with_prometheus(), false, cx);
    stage.keys("down");
    stage.types("m");
    stage.until("a line", |it| it.drawn().iter().any(|it| it.ends_with("/cpu")));
    assert_eq!(weeks(&stage), 0, "nobody pressed");
    stage.press("Sizing");
    stage.until("it is read", |it| it.update(|it, _, _| it.sized().is_some()));
    let said = stage.update(|it, _, _| it.sized().unwrap());
    assert!(said[0].starts_with("app: CPU p50 "), "{said:?}");
    assert!(said[0].contains("suggested request ≈ p95 × 1.15 = "), "{said:?}");
    let asked = weeks(&stage);
    assert!(asked > 0);
    // Not again by itself, nor with the page's other numbers.
    stage.passes(120);
    stage.update(|it, _, cx| it.read_charts_again(cx));
    stage.passes(5);
    assert_eq!(weeks(&stage), asked);
    stage.press("Copy as YAML");
    let copied = stage.window.read_with(&stage.cx, |it, cx| it.copied(cx)).unwrap().unwrap();
    assert!(copied.contains("containers:\n  - name: app\n    resources:"), "{copied}");
    // What it suggests is typed into the pod's own card, which asks as ever.
    stage.press("Resize…");
    stage.until("the card is there", |it| it.update(|it, _, cx| it.resizes(cx).is_some()));
    let (typed, _) = stage.update(|it, _, cx| it.resizes(cx)).unwrap();
    assert!(typed[0][0].ends_with('m') && typed[0][0] != "100m", "{typed:?}");
    assert!(typed[0][1].is_empty() && typed[0][2] == typed[0][3], "{typed:?}");
    assert_eq!(typed[1], <[String; 4]>::default(), "nothing is suggested for it");
    stage.keys("escape");
    // It stands while another tab is looked at, and a press asks again.
    stage.types("o");
    stage.types("m");
    assert!(stage.update(|it, _, _| it.sized().is_some()));
    assert_eq!(weeks(&stage), asked);
    stage.press("Ask Again");
    stage.until("it is read again", |it| {
        weeks(it) > asked && it.update(|it, _, _| it.sized().is_some())
    });
    stage.press("Hide");
    assert!(!stage.update(|it, _, _| it.is_sizing()));
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn what_sizing_suggests_is_handed_to_an_agent_of_the_checkout(cx: &mut TestAppContext) {
    let cart = "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: cart\n";
    let Some((mut stage, checkout)) = Stage::railed(&[("k8s/cart.yaml", cart)], cx) else {
        return;
    };
    let processes = checkout.processes.clone();
    stage.clusters.update(&mut stage.cx, |it, cx| {
        it.processes = Some(processes);
        it.set(with_prometheus(), cx);
    });
    stage.fake.serves(served(false));
    speaks(&stage.fake);
    queried(&stage.fake);
    stage.toggle();
    stage.until("its pods are there", |it| it.names().len() == 2);
    let sizes = |stage: &mut Stage| {
        stage.types("m");
        stage.until("it is offered", |it| {
            it.update(|it, _, cx| it.size_now(cx));
            it.update(|it, _, _| it.is_sizing())
        });
        stage.until("it is read", |it| it.update(|it, _, _| it.sized().is_some()));
    };
    let is_offered = |stage: &mut Stage| {
        stage.cx.run_until_parked();
        stage.cx.debug_bounds("Write to Checkout…").is_some()
    };
    stage.kind("deploy", "cart");
    stage.keys("down");
    sizes(&mut stage);
    assert!(!is_offered(&mut stage), "nobody bound it");
    stage.binds("fake-dev", "payments", &checkout);
    stage.update(|_, _, cx| cx.notify());
    assert!(!is_offered(&mut stage), "it goes elsewhere");
    stage.binds("fake-dev", "shop", &checkout);
    stage.update(|_, _, cx| cx.notify());
    stage.press("Write to Checkout…");
    let told = stage.told();
    assert_eq!(told.folder.as_ref(), Some(&checkout.top));
    assert!(told.question.contains("Deployment shop/cart into this checkout's manifests"));
    assert!(told.text.contains("- k8s/cart.yaml"), "{}", told.text);
    assert!(told.parts[0].text.contains("- name: app\n    resources:"), "{:?}", told.parts);
    // Neither the checkout nor the cluster is another.
    assert_eq!(std::fs::read_to_string(checkout.top.join("k8s/cart.yaml")).unwrap(), cart);
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn a_finding_is_handed_to_an_agent_of_the_checkout(cx: &mut TestAppContext) {
    let cart = "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: cart\n";
    let Some((mut stage, checkout)) = Stage::railed(&[("k8s/cart.yaml", cart)], cx) else {
        return;
    };
    let processes = checkout.processes.clone();
    stage.clusters.update(&mut stage.cx, |it, _| it.processes = Some(processes));
    super::glance::busy(&stage.fake);
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    stage.types("1");
    stage.until("the checks", |it| it.glance(|it| it.checked().is_some()) == Some(true));
    stage.press("check K101");
    let is_offered = |stage: &mut Stage| {
        stage.update(|_, _, cx| cx.notify());
        stage.cx.run_until_parked();
        stage.cx.debug_bounds("fix K101 0").is_some()
    };
    assert!(!is_offered(&mut stage), "nobody bound it");
    stage.binds("fake-dev", "shop", &checkout);
    assert!(is_offered(&mut stage));
    // What isn't to be mended in a file has none.
    assert!(stage.cx.debug_bounds("fix K501 0").is_none());
    let name = stage.glance(|it| {
        let all = it.checked().unwrap().findings.iter();
        all.clone().find(|it| it.check.code() == "K101").unwrap().about.name.clone()
    });
    assert_eq!(name.as_deref(), Some("cart"));
    stage.brings("fix K101 0");
    stage.press("fix K101 0");
    let told = stage.told();
    assert_eq!(told.folder.as_ref(), Some(&checkout.top));
    assert!(told.question.starts_with("Fix K101 of Deployment shop/cart in this checkout"));
    assert!(told.text.contains("- k8s/cart.yaml"), "{}", told.text);
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn a_namespaces_sizing_is_a_table_of_its_workloads(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(with_prometheus(), false, cx);
    let shop = json!({ "kind": "Namespace", "apiVersion": "v1",
        "metadata": { "name": "shop", "uid": "s" }, "status": { "phase": "Active" } });
    stage.fake.says("/api/v1/namespaces/shop", Some(Reply::json(200, shop.to_string())));
    stage.types(":");
    stage.types("namespaces");
    stage.keys("enter");
    stage.until("they are listed", |it| it.names().iter().any(|it| it == "shop"));
    let at = stage.names().iter().position(|it| it == "shop").unwrap();
    (0..=at).for_each(|_| stage.keys("down"));
    stage.types("m");
    stage.until("it is offered", |it| {
        it.update(|it, _, cx| it.size_now(cx));
        it.update(|it, _, _| it.is_sizing())
    });
    stage.until("it is read", |it| it.update(|it, _, _| it.sized().is_some()));
    assert_eq!(stage.update(|it, _, _| it.sized().unwrap()), ["deployment/cart"]);
    stage.press("Copy as CSV");
    let copied = stage.window.read_with(&stage.cx, |it, cx| it.copied(cx)).unwrap().unwrap();
    assert!(
        copied.starts_with("workload,kind,container,") && copied.contains("\ncart,Deployment,app,")
    );
    // A row leads to its workload.
    stage.press("sized deployment/cart");
    stage.until("it is open", |it| {
        it.update(|it, _, _| it.opened_detail().is_some_and(|it| &*it.place.name == "cart"))
    });
}

#[gpui::test]
fn sizing_that_is_left_before_it_came_is_given_up(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(with_prometheus(), false, cx);
    stage.keys("down");
    stage.types("m");
    stage.until("a line", |it| it.drawn().iter().any(|it| it.ends_with("/cpu")));
    stage.update(|it, _, cx| {
        it.size_now(cx);
        it.show_tab(Tab::Overview, cx);
    });
    stage.types("m");
    stage.passes(10);
    assert!(!stage.update(|it, _, _| it.is_sizing()));
    assert_eq!(weeks(&stage), 0);
}

#[gpui::test]
fn without_prometheus_there_is_no_sizing(cx: &mut TestAppContext) {
    let mut stage = Stage::charted(options(), true, cx);
    stage.keys("down");
    stage.types("m");
    stage.until("a line", |it| !it.drawn().is_empty());
    stage.update(|it, _, cx| it.size_now(cx));
    assert!(!stage.update(|it, _, _| it.is_sizing()));
    assert!(stage.queries().is_empty());
}

#[gpui::test]
fn a_claims_volume_is_charted_on_its_overview(cx: &mut TestAppContext) {
    let mut stage = Stage::with(with_prometheus(), cx);
    speaks(&stage.fake);
    queried(&stage.fake);
    super::used::claims(&mut stage);
    let claim = "/api/v1/namespaces/shop/persistentvolumeclaims/cart";
    let object = json!({ "kind": "PersistentVolumeClaim", "apiVersion": "v1",
        "metadata": { "name": "cart", "namespace": "shop", "uid": "c", "resourceVersion": "5" },
        "status": { "phase": "Bound" } });
    stage.fake.says(claim, Some(Reply::json(200, object.to_string())));
    stage.keys("down");
    stage.keys("enter");
    let said = |stage: &mut Stage| {
        stage.update(|it, _, _| it.opened_detail().map(|_| it.volume_said()).unwrap_or_default())
    };
    let ranged = |it: &Stage| it.queries().into_iter().filter(|it| it.contains("query_range"));
    stage.until("its chart", |it| said(it).len() == 1);
    let used = said(&mut stage).remove(0);
    assert!(used.starts_with("volume/shop/cart/used ") && used.contains('%'), "{used}");
    assert!(ranged(&stage).all(|it| !it.contains("inodes")), "not before somebody asks");
    // Prometheus may answer before the claim is read, and until it is the tab says only
    // that it reads it.
    stage.until("it is drawn", |it| it.cx.debug_bounds("volume inodes").is_some());
    stage.press("volume inodes");
    stage.until("its files", |it| said(it).len() == 2);
    assert!(ranged(&stage).any(|it| it.contains("kubelet_volume_stats_inodes_used")));
    // Another tab: nothing more is asked of it.
    stage.types("v");
    let asked = ranged(&stage).count();
    stage.passes(300);
    assert_eq!(ranged(&stage).count(), asked);
}
