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
