//! What the pods and the nodes of a list use: asked for only while a column of it shows, and
//! what isn't known is a dash that says why.

use overterm_kube_fake::Reply;
use overterm_kube_metrics::asked::Shown as Sampled;
use overterm_kube_metrics::polls::Sample;
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::shown::{ColumnId, Layout, Used};
use overterm_kube_rows::view::Sort;
use serde_json::{Value, json};

use super::detail::speaks;
use super::metrics::{measures, node, served, with_prometheus};
use super::*;
use crate::used::Said;

const PODS: &str = "/apis/metrics.k8s.io/v1beta1/namespaces/shop/pods";
const NODES: &str = "/apis/metrics.k8s.io/v1beta1/nodes";
const ASKED: &str = "/services/prometheus:9090/proxy/api/v1/query?";

/// What two pods use: one of them all of its limit.
fn uses(fake: &Fake) {
    let at = super::metrics::stamp(clusters::wall() / 1_000);
    let pod = |name: &str, cpu: &str, memory: &str| {
        json!({ "metadata": { "name": name, "namespace": "shop" }, "timestamp": at, "window": "15s",
            "containers": [{ "name": "app", "usage": { "cpu": cpu, "memory": memory } }] })
    };
    let items = [pod("cart-7f9", "50m", "64Mi"), pod("desk-2b1", "400m", "32Mi")];
    fake.says(PODS, Some(Reply::json(200, json!({ "items": items }).to_string())));
}

/// kube-state-metrics' word on what they ask for: of the one all, of the other only the CPU.
fn asks(fake: &Fake) {
    fake.makes("/api/v1/namespaces/monitoring/services/prometheus:9090/proxy/api/v1/", |path| {
        let row = |labels: Value, value: &str| json!({ "metric": labels, "value": [1, value] });
        let part = |pod: &str, part: &str, resource: &str, value: &str| {
            let labels = json!({ "pod": pod, "namespace": "shop", "overterm_s": part,
                "resource": resource });
            row(labels, value)
        };
        let rows = if path.contains("__name__") {
            let names = ["kube_pod_container_info", "kube_pod_container_resource_requests"];
            names.map(|it| row(json!({ "__name__": it }), "9")).to_vec()
        } else if path.contains("kube_node_info") {
            let job = |of: &str, job: &str| row(json!({ "overterm_s": of, "job": job }), "9");
            vec![job("cadvisor", "kubelet"), job("ksm", "states")]
        } else if path.contains("kube_pod_container_info") {
            vec![
                part("cart-7f9", "containers", "", "1"),
                part("cart-7f9", "requests", "cpu", "0.1"),
                part("desk-2b1", "containers", "", "1"),
                part("desk-2b1", "requests", "cpu", "0.8"),
                part("desk-2b1", "limits", "cpu", "0.4"),
            ]
        } else {
            vec![]
        };
        let data = json!({ "resultType": "vector", "result": rows });
        Reply::json(200, json!({ "status": "success", "data": data }).to_string())
    });
}

impl Stage {
    fn listed(options: Options, is_measured: bool, cx: &mut TestAppContext) -> Self {
        let mut stage = Self::with(options, cx);
        stage.fake.serves(served(is_measured));
        speaks(&stage.fake);
        uses(&stage.fake);
        asks(&stage.fake);
        node(&stage.fake);
        stage.toggle();
        stage.until("its pods are there", |it| it.names().len() == 2);
        stage
    }

    fn uses(&mut self, name: &str, used: Used) -> Said {
        let id = RowId::new((name != "one").then_some("shop"), name);
        self.update(|it, _, cx| it.said_of(id.as_ref(), used, cx))
    }

    fn heads(&mut self) -> Vec<String> {
        self.update(|it, _, _| it.columns.iter().map(|it| it.title.clone()).collect())
    }

    fn wide(&mut self) {
        self.update(|it, _, cx| it.set_layout(Layout { wide: true, ..it.layout.clone() }, cx));
    }
}

#[gpui::test]
fn the_pods_say_what_they_use_and_are_sorted_by_it(cx: &mut TestAppContext) {
    let mut stage = Stage::listed(options(), true, cx);
    stage.until("it is read", |it| it.uses("cart-7f9", Used::Cpu).of.is_some());
    assert_eq!(stage.uses("cart-7f9", Used::Cpu).words, "50m");
    assert_eq!(stage.uses("desk-2b1", Used::Memory).words, "32Mi");
    let gone = stage.uses("cart-new", Used::Cpu);
    assert_eq!((&*gone.words, gone.of), ("—", None), "never a 0");
    assert!(gone.why.unwrap().contains("has no sample of this pod yet"));
    let heads = stage.heads();
    assert!(heads.ends_with(&["CPU".to_owned(), "Memory".to_owned()]), "{heads:?}");
    assert!(!heads.iter().any(|it| it.starts_with('%')), "of a Prometheus nothing was said");

    let by = |used| Some(Sort { column: ColumnId::Used(used), descending: true });
    stage.update(|it, _, cx| it.sort_by(by(Used::Cpu), cx));
    assert_eq!(stage.names(), ["desk-2b1", "cart-7f9"]);
    stage.update(|it, _, cx| it.sort_by(by(Used::Memory), cx));
    assert_eq!(stage.names(), ["cart-7f9", "desk-2b1"]);
    assert_eq!(stage.asked(ASKED), 0);
}

#[gpui::test]
fn what_is_used_is_read_only_while_it_shows(cx: &mut TestAppContext) {
    let mut stage = Stage::listed(options(), true, cx);
    stage.until("it is read", |it| it.asked(PODS) > 0);
    let sampled = Sampled::Pods { namespaces: ["shop".to_owned()].into(), labels: None };
    let is_kept = |stage: &mut Stage| {
        stage.update(|it, _, cx| {
            let looks = it.looks.as_ref().unwrap();
            let polls = looks.numbers.read(cx).polls();
            polls.read(|it| {
                it.readings(&sampled).iter().any(|it| matches!(it.sample, Some(Sample::Pods(_))))
            })
        })
    };
    stage.until("it is kept", is_kept);
    let hidden = ["metrics.cpu", "metrics.memory"].map(ToOwned::to_owned).to_vec();
    stage.update(|it, _, cx| it.set_layout(Layout { hidden, ..it.layout.clone() }, cx));
    assert!(!is_kept(&mut stage), "both columns are hidden");
    stage.update(|it, _, cx| it.set_layout(Layout::default(), cx));
    stage.until("it is read again", is_kept);
    // The page goes from the screen.
    stage.toggle();
    let page = stage.page();
    let is_shown = stage.cx.read(|cx| page.read(cx).is_shown);
    assert!(!is_shown);
    let asked = stage.asked(PODS);
    for _ in 0..60 {
        stage.cx.executor().advance_clock(Duration::from_secs(1));
        stage.cx.run_until_parked();
    }
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(stage.asked(PODS), asked);
}

#[gpui::test]
fn without_a_metrics_server_each_is_a_dash_and_why(cx: &mut TestAppContext) {
    let mut stage = Stage::listed(options(), false, cx);
    let said = stage.uses("cart-7f9", Used::Cpu);
    assert_eq!((&*said.words, said.of), ("—", None));
    assert!(said.why.unwrap().contains("No metrics-server"));
    assert_eq!(stage.asked("metrics.k8s.io"), 0);
}

#[gpui::test]
fn who_wants_no_numbers_has_no_columns_of_them(cx: &mut TestAppContext) {
    let mut set = options();
    let metrics = Some(overterm_kube::settings::Metrics::Nothing);
    set.contexts.insert("fake-dev".into(), ContextSettings { metrics, ..Default::default() });
    let mut stage = Stage::listed(set, true, cx);
    assert!(!stage.heads().iter().any(|it| it == "CPU"));
    assert_eq!(stage.asked(PODS), 0);
}

#[gpui::test]
fn the_nodes_say_which_part_of_their_room_it_is(cx: &mut TestAppContext) {
    let mut stage = Stage::listed(options(), true, cx);
    measures(&stage.fake);
    super::glance::room(&stage.fake);
    stage.types(":nodes");
    stage.keys("enter");
    stage.until("the nodes", |it| it.names() == ["one"]);
    stage.until("their numbers", |it| it.uses("one", Used::Memory).words.contains('%'));
    assert_eq!(stage.uses("one", Used::Memory).words, "5120Mi (33%)");
    assert!(stage.asked(NODES) > 0);
    assert!(stage.heads().iter().any(|it| it == "CPU"));
}

#[gpui::test]
fn a_nodes_last_quarter_of_an_hour_is_beside_its_number(cx: &mut TestAppContext) {
    let mut stage = Stage::listed(options(), true, cx);
    measures(&stage.fake);
    super::glance::room(&stage.fake);
    let strip = |stage: &mut Stage, name: &str, used| {
        let id = RowId::new((name != "one").then_some("shop"), name);
        stage.update(|it, _, cx| it.strip_of(id.as_ref(), used, cx))
    };
    stage.until("it is read", |it| it.uses("cart-7f9", Used::Cpu).of.is_some());
    assert_eq!(strip(&mut stage, "cart-7f9", Used::Cpu), None, "a pod has none");
    stage.types(":nodes");
    stage.keys("enter");
    // The nodes' own list, not the pods' still: a strip is the ring's, there before the
    // nodes are listed, and so is the column of the pods' Memory.
    stage.until("a cell", |it| it.names() == ["one"] && strip(it, "one", Used::Memory).is_some());
    let memory = strip(&mut stage, "one", Used::Memory).unwrap();
    assert_eq!((memory.cells.len(), memory.filled()), (60, 1), "one that nobody saw isn't 0");
    assert!((memory.now().unwrap() - 1.0 / 3.0).abs() < 0.01, "{memory:?}");
    // It is as wide as both need, and nothing is asked for it.
    let asked = stage.asked(NODES);
    let id = ColumnId::Used(Used::Memory);
    let width = stage.update(|it, _, _| it.listing.columns.width(&id));
    assert_eq!((width, stage.asked(NODES)), (190.0, asked));
}

/// What the kubelet says of three claims' volumes: one of them has no size, and of a fourth
/// it says nothing.
fn holds(fake: &Fake) {
    fake.makes("/api/v1/namespaces/monitoring/services/prometheus:9090/proxy/api/v1/", |path| {
        let row = |part: &str, claim: &str, value: &str| {
            let labels = json!({ "namespace": "shop", "overterm_s": part,
                "persistentvolumeclaim": claim });
            json!({ "metric": labels, "value": [1, value] })
        };
        let rows = if path.contains("persistentvolumeclaim%29") {
            vec![
                row("used", "cart", "8589934592"),
                row("capacity", "cart", "10737418240"),
                row("used", "desk", "1073741824"),
                row("capacity", "desk", "10737418240"),
                row("used", "shared", "2147483648"),
                row("capacity", "shared", "9223372036853727232"),
            ]
        } else {
            vec![]
        };
        let data = json!({ "resultType": "vector", "result": rows });
        Reply::json(200, json!({ "status": "success", "data": data }).to_string())
    });
}

/// The claims of the shop, listed.
pub fn claims(stage: &mut Stage) {
    let mut api = served(true);
    let claims = resource("persistentvolumeclaims", "PersistentVolumeClaim", &["pvc"]);
    api.group("").versions[0].resources.push(claims);
    stage.fake.serves(api);
    stage.fake.list("/api/v1/persistentvolumeclaims", |it| {
        for name in ["cart", "desk", "shared", "spare"] {
            it.put("shop", name, "Bound");
        }
    });
    stage.toggle();
    stage.until("the kinds are there", |it| it.names().len() == 2);
    stage.types(":pvc");
    stage.keys("enter");
    stage.until("the claims", |it| it.names().len() == 4);
}

#[gpui::test]
fn the_claims_say_what_their_volumes_hold(cx: &mut TestAppContext) {
    let mut stage = Stage::with(with_prometheus(), cx);
    speaks(&stage.fake);
    holds(&stage.fake);
    claims(&mut stage);
    let of_pods = stage.asked(PODS);
    stage.until("it is read", |it| it.uses("cart", Used::Volume).of.is_some());
    assert_eq!(stage.uses("cart", Used::Volume).words, "8.0Gi of 10Gi · 80%");
    assert_eq!(stage.uses("shared", Used::Volume).words, "2.0Gi (no fixed size)");
    let said = stage.uses("spare", Used::Volume);
    assert_eq!((&*said.words, said.of), ("—", None), "never a 0");
    assert!(said.why.unwrap().contains("no kubelet_volume_stats for this claim"));
    assert!(stage.heads().iter().any(|it| it == "Used"));
    let sort = Sort { column: ColumnId::Used(Used::Volume), descending: true };
    stage.update(|it, _, cx| it.sort_by(Some(sort), cx));
    assert_eq!(stage.names(), ["cart", "desk", "shared", "spare"]);
    stage.passes(40);
    assert_eq!(stage.asked(PODS), of_pods, "of the pods nothing is asked for them");
    // Hidden, it isn't read again.
    let hidden = vec!["prometheus.volume".to_owned()];
    stage.update(|it, _, cx| it.sort_by(None, cx));
    stage.update(|it, _, cx| it.set_layout(Layout { hidden, ..it.layout.clone() }, cx));
    let asked = stage.asked(ASKED);
    stage.passes(180);
    assert_eq!(stage.asked(ASKED), asked);
}

#[gpui::test]
fn without_a_prometheus_the_claims_have_no_such_column(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    speaks(&stage.fake);
    claims(&mut stage);
    assert!(!stage.heads().iter().any(|it| it == "Used"));
    stage.keys("down");
    stage.keys("enter");
    stage.passes(5);
    assert_eq!(stage.asked(ASKED), 0);
}

#[gpui::test]
fn the_wide_list_says_which_part_of_what_they_ask_for(cx: &mut TestAppContext) {
    let mut stage = Stage::listed(with_prometheus(), true, cx);
    stage.until("it is read", |it| it.uses("cart-7f9", Used::Cpu).of.is_some());
    assert_eq!(stage.asked(ASKED), 0, "not before a column of it shows");
    stage.wide();
    stage.until("the parts", |it| it.uses("cart-7f9", Used::CpuOfRequests).of.is_some());
    assert_eq!(stage.uses("cart-7f9", Used::CpuOfRequests).words, "50%");
    assert_eq!(stage.uses("desk-2b1", Used::CpuOfLimits).words, "100%");
    let said = stage.uses("cart-7f9", Used::MemoryOfLimits);
    assert_eq!(&*said.words, "—");
    assert!(said.why.unwrap().contains("Not every container of this pod has a memory limit"));
    let sort = Sort { column: ColumnId::Used(Used::CpuOfLimits), descending: false };
    stage.update(|it, _, cx| it.sort_by(Some(sort), cx));
    assert_eq!(stage.names(), ["desk-2b1", "cart-7f9"], "the one that has none is last");
    // Of all namespaces they aren't read, and it says so.
    stage.update(|it, _, cx| it.show_namespaces(overterm_kube_rows::scope::Scope::all(), cx));
    stage.until("a number", |it| {
        let said = it.uses("cart-7f9", Used::CpuOfRequests);
        said.why.is_some_and(|it| it.contains("a namespace at a time"))
    });
}
