//! The Overview against a made-up server: what it follows, only while it shows, and what a
//! press on it opens.

use overterm_kube::settings::Metrics;
use overterm_kube_detail::tab::Tab;
use overterm_kube_fake::Reply;
use overterm_kube_fake::lists::refusal;
use overterm_kube_fake::table::{definitions, table};
use overterm_kube_prometheus::span::Range;
use serde_json::{Value, json};

use super::detail::speaks;
use super::metrics::{measures, node, queried, scaler, served, with_prometheus};
use super::*;
use crate::glance::Glance;

const HERE: &str = "/api/v1/namespaces/shop";
const MEASURED: &str = "/apis/metrics.k8s.io/v1beta1/nodes";

fn rows(names: &[&str], cells: &[Value]) -> Value {
    let mut rows = table(definitions(names), cells);
    // The watch that comes after goes on from here.
    rows["metadata"]["resourceVersion"] = json!("1");
    rows
}

/// Pods by their phase, a Deployment of an application, and events, of which one is old.
pub fn busy(fake: &Fake) {
    fake.serves(served(true));
    speaks(fake);
    // Of what it says of one pod's events this is another list.
    fake.says(&format!("{HERE}/events"), None);
    scaler(fake);
    measures(fake);
    queried(fake);
    node(fake);
    fake.makes("/api/v1/nodes?limit=", |path| {
        // Asked for rows, and as objects for what they have.
        if path.contains("includeObject") {
            let ready = [json!(["one", "Ready"])];
            return Reply::json(200, rows(&["Name", "Status"], &ready).to_string());
        }
        let has = json!({ "cpu": "3920m", "memory": "15Gi" });
        let one = json!({ "metadata": { "name": "one" },
            "status": { "allocatable": has, "capacity": has } });
        Reply::json(200, json!({ "kind": "NodeList", "items": [one] }).to_string())
    });
    fake.makes(&format!("{HERE}/pods?limit="), |path| {
        let all = [
            ("Running", json!(["cart-7f9", "1/1", "Running", 0])),
            ("Running", json!(["desk-2b1", "0/1", "CrashLoopBackOff", "14 (2m ago)"])),
            ("Pending", json!(["till-0", "0/1", "Pending", 0])),
        ];
        let phase = path.split_once("status.phase%3D");
        let phase = phase.map(|it| it.1.split('&').next().unwrap().to_owned());
        let of = |it: &&(&str, Value)| phase.as_ref().is_none_or(|phase| it.0 == phase);
        let cells: Vec<_> = all.iter().filter(of).map(|it| it.1.clone()).collect();
        Reply::json(200, rows(&["Name", "Ready", "Status", "Restarts"], &cells).to_string())
    });
    fake.makes("/apis/apps/v1/namespaces/shop/deployments?limit=", |_| {
        let mut all = rows(&["Name", "Ready"], &[json!(["cart", "2/3"]), json!(["plain", "1/1"])]);
        for (at, name) in ["cart", "plain"].iter().enumerate() {
            let mut object = json!({ "kind": "PartialObjectMetadata",
                "metadata": { "name": name, "namespace": "shop" } });
            if at == 0 {
                object["metadata"]["labels"] =
                    json!({ "app.kubernetes.io/name": "cart", "app.kubernetes.io/part-of": "shop" });
            }
            all["rows"][at]["object"] = object;
        }
        Reply::json(200, all.to_string())
    });
    fake.makes(&format!("{HERE}/events?"), |_| {
        let names = ["Last Seen", "Type", "Reason", "Object", "Message"];
        let cells = [
            json!(["2m", "Warning", "BackOff", "pod/desk-2b1", "Back-off restarting app"]),
            json!(["90m", "Warning", "Failed", "pod/till-0", "long ago"]),
        ];
        Reply::json(200, rows(&names, &cells).to_string())
    });
}

impl Stage {
    fn glancing(options: Options, cx: &mut TestAppContext) -> Self {
        let mut stage = Self::with(options, cx);
        busy(&stage.fake);
        stage.toggle();
        stage.until("its pods are there", |it| !it.names().is_empty());
        stage.types("1");
        stage.until("all of it", |it| it.glance(|it| it.is_whole) == Some(true));
        stage
    }

    pub fn glance<R>(&mut self, read: impl FnOnce(&Glance) -> R) -> Option<R> {
        self.update(|it, _, cx| Some(read(it.looks.as_ref()?.glance.as_ref()?.read(cx))))
    }

    fn press(&mut self, what: &'static str) {
        self.cx.run_until_parked();
        let place = self.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}"));
        self.cx.simulate_click(place.center(), gpui::Modifiers::default());
        self.cx.run_until_parked();
    }

    fn scrolls(&mut self, down: f32) {
        self.update(|it, _, cx| {
            let glance = it.looks.as_ref().unwrap().glance.clone().unwrap();
            glance.read(cx).scroll.set_offset(gpui::point(px(0.0), px(-down)));
            glance.update(cx, |_, cx| cx.notify());
        });
    }

    fn goes_by(&mut self, seconds: u64) {
        for _ in 0..seconds {
            self.cx.executor().advance_clock(Duration::from_secs(1));
            self.cx.run_until_parked();
        }
        std::thread::sleep(Duration::from_millis(30));
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn it_says_what_needs_attention(cx: &mut TestAppContext) {
    let mut stage = Stage::glancing(options(), cx);
    let it = stage.glance(|it| it.overview.clone()).unwrap();
    let counts: Vec<_> = it.counts.iter().map(|it| (it.title, &*it.line)).collect();
    assert_eq!(
        counts,
        [
            ("Pods", "1 running · 1 pending · 1 failing"),
            ("Deployments", "1 ready · 1 not ready"),
            ("Nodes", "ready"),
        ]
    );
    let troubles: Vec<_> = it.troubles.iter().map(|it| &*it.title).collect();
    assert_eq!(troubles, ["pod/desk-2b1", "deployment/cart"]);
    let warnings: Vec<_> = it.warnings.iter().map(|it| &*it.reason).collect();
    assert_eq!(warnings, ["BackOff"], "the other is older than an hour");
    assert_eq!((it.applications.len(), it.unlabelled), (1, 1));
    assert_eq!(stage.glance(|it| it.unread.clone()).unwrap(), []);
    // Nothing of a list is there to press, and its line in the sidebar is another's.
    assert!(stage.names().is_empty());
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn it_is_followed_only_while_it_shows(cx: &mut TestAppContext) {
    let mut stage = Stage::glancing(options(), cx);
    stage.until("its nodes are sampled", |it| it.asked(MEASURED) > 1);
    let of_events = |it: &Stage| it.asked("/events?");
    let events = of_events(&stage);
    stage.toggle();
    let sampled = stage.asked(MEASURED);
    stage.goes_by(60);
    assert_eq!((stage.asked(MEASURED), of_events(&stage)), (sampled, events));
    stage.toggle();
    stage.until("it goes on", |it| it.asked(MEASURED) > sampled);
    // A list in its place ends it for good.
    stage.types(":pods");
    stage.keys("enter");
    stage.until("the list", |it| it.names().len() == 3);
    assert!(stage.glance(|_| ()).is_none());
    let sampled = stage.asked(MEASURED);
    stage.goes_by(60);
    assert_eq!(stage.asked(MEASURED), sampled);
}

#[gpui::test]
fn what_is_pressed_opens(cx: &mut TestAppContext) {
    let mut stage = Stage::glancing(options(), cx);
    stage.press("trouble deployment/cart");
    let opened =
        |it: &mut Stage| it.update(|it, _, _| it.opened_detail().map(|it| it.place.name.clone()));
    assert_eq!(opened(&mut stage).as_deref(), Some("cart"));
    assert!(stage.update(|it, _, _| it.at_glance), "it stands beside it");
    stage.keys("escape");
    assert_eq!(opened(&mut stage), None);
    stage.until("its nodes", |it| it.glance(|it| it.hot().len()) == Some(1));
    // They stand further down than this window shows.
    stage.scrolls(300.0);
    stage.press("node one");
    assert_eq!(opened(&mut stage).as_deref(), Some("one"));
    assert!(stage.update(|it, _, _| it.tab == Tab::Metrics));
    stage.keys("escape");
    stage.scrolls(0.0);
    stage.press("failing pods");
    let looks = stage.update(|it, _, cx| {
        (it.at_glance, it.kind.clone(), it.filters.read(cx).text().to_string())
    });
    assert_eq!(looks, (false, "pods".into(), "is:failing".into()));
    stage.until("the one", |it| it.names() == ["desk-2b1"]);
}

#[gpui::test]
fn what_may_not_be_read_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    busy(&stage.fake);
    let refused = Reply::json(403, refusal(403, "Forbidden"));
    stage.fake.says("/api/v1/nodes?", Some(refused));
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    stage.types("1");
    stage.until("all but the nodes", |it| it.glance(|it| it.is_whole) == Some(true));
    let unread = stage.glance(|it| it.unread.clone()).unwrap();
    let [(what, why)] = &unread[..] else { panic!("{unread:?}") };
    assert!(what == "Nodes" && why.contains("Forbidden"), "{unread:?}");
    assert_eq!(stage.glance(|it| it.overview.nodes), Some(None));
}

#[gpui::test]
fn other_namespaces_are_another_overview(cx: &mut TestAppContext) {
    let mut stage = Stage::glancing(options(), cx);
    stage.update(|it, _, cx| it.show_namespaces(Scope::all(), cx));
    assert!(stage.glance(|it| it.scope.clone()) == Some(Scope::all()));
    stage.until("everybody's", |it| it.asked("/api/v1/events?limit=") > 0);
}

#[gpui::test]
fn its_charts_are_prometheus_where_there_is_one(cx: &mut TestAppContext) {
    let mut stage = Stage::glancing(options(), cx);
    stage.until("sampled", |it| it.glance(Glance::panels).unwrap().len() == 2);
    assert_eq!(stage.asked("proxy/api/v1"), 0, "nobody said that there is a Prometheus");

    let mut stage = Stage::glancing(with_prometheus(), cx);
    stage.update(|it, _, cx| {
        let glance = it.looks.as_ref().unwrap().glance.clone().unwrap();
        glance.update(cx, |it, cx| it.pick_range(Range::SixHours, cx));
    });
    stage.until("by namespace too", |it| it.glance(Glance::panels).unwrap().len() == 3);
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn without_metrics_the_rest_is_there(cx: &mut TestAppContext) {
    let mut options = options();
    let set = ContextSettings { metrics: Some(Metrics::Nothing), ..Default::default() };
    options.contexts.insert("fake-dev".into(), set);
    let mut stage = Stage::glancing(options, cx);
    stage.goes_by(30);
    assert_eq!(stage.asked(MEASURED), 0);
    let note = stage.glance(|it| it.note().map(ToOwned::to_owned)).unwrap();
    assert!(note.unwrap().starts_with("Metrics are off"));
}
