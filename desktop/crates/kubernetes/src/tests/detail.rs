//! One object beside the list: what is asked for it, and only while it is looked at.

use overterm_kube::inside::Inside;
use overterm_kube_detail::detail::Logs;
use overterm_kube_detail::object::Link;
use overterm_kube_detail::tab::Tab;
use overterm_kube_fake::Reply;
use serde_json::{Value, json};

use super::*;
use crate::detail::logs::Least;

const POD: &str = "/api/v1/namespaces/shop/pods/cart-7f9";
const CART: &str = "/apis/apps/v1/namespaces/shop/deployments/cart";
const LAST_APPLIED: &str = "kubectl.kubernetes.io/last-applied-configuration";

fn says(fake: &Fake, path: &str, body: &Value) {
    fake.says(path, Some(Reply::json(200, body.to_string())));
}

/// What the shop's server says of one Deployment and its pod, as objects.
pub fn speaks(fake: &Fake) {
    let container = |name: &str, more: Value| {
        let mut it = json!({ "name": name, "image": "git.acme.example/cart:1.4" });
        it.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        it
    };
    let env = json!({ "env": [{ "name": "DB_PASSWORD", "value": "hunter22" }, { "name": "LOG", "value": "info" }],
        "resources": { "requests": { "cpu": "100m", "memory": "128Mi" }, "limits": { "memory": "256Mi" } } });
    let spec = json!({ "nodeName": "one", "serviceAccountName": "cart",
        "initContainers": [container("migrate", json!({}))],
        "containers": [container("app", env.clone()), container("proxy", json!({}))] });
    let running = |name: &str, restarts: i64| {
        json!({ "name": name, "ready": true, "restartCount": restarts,
            "state": { "running": { "startedAt": "2026-11-03T10:00:00Z" } },
            "lastState": if restarts > 0 {
                json!({ "terminated": { "reason": "OOMKilled", "exitCode": 137 } })
            } else { json!({}) } })
    };
    let pod = json!({ "kind": "Pod", "apiVersion": "v1",
        "metadata": { "name": "cart-7f9", "namespace": "shop", "uid": "p", "resourceVersion": "5",
            "creationTimestamp": "2026-11-03T10:00:00Z", "labels": { "app": "cart" },
            "annotations": { LAST_APPLIED: "ghp_fake" },
            "ownerReferences": [{ "apiVersion": "apps/v1", "kind": "ReplicaSet", "name": "cart-7",
                "uid": "r7", "controller": true }] },
        "spec": spec,
        "status": { "phase": "Running", "podIP": "10.0.0.7", "qosClass": "Burstable",
            "conditions": [{ "type": "Ready", "status": "True" }],
            "containerStatuses": [running("app", 2), running("proxy", 0)] } });
    let cart = json!({ "kind": "Deployment", "apiVersion": "apps/v1",
        "metadata": { "name": "cart", "namespace": "shop", "uid": "d", "resourceVersion": "5",
            "generation": 7, "creationTimestamp": "2026-10-01T10:00:00Z",
            "annotations": { LAST_APPLIED: "ghp_fake" } },
        "spec": { "replicas": 3, "selector": { "matchLabels": { "app": "cart" } },
            "strategy": { "type": "RollingUpdate" },
            "template": { "metadata": { "labels": { "app": "cart" } }, "spec": spec } },
        "status": { "observedGeneration": 7, "replicas": 3, "updatedReplicas": 1,
            "readyReplicas": 2, "availableReplicas": 2 } });
    let set = |number: i64, image: &str, at: &str| {
        let mut spec = spec.clone();
        spec["containers"][0]["image"] = json!(image);
        json!({ "metadata": { "name": format!("cart-{number}"), "namespace": "shop",
                "uid": format!("r{number}"), "creationTimestamp": at,
                "ownerReferences": [{ "uid": "d", "kind": "Deployment", "name": "cart",
                    "apiVersion": "apps/v1", "controller": true }],
                "annotations": { "deployment.kubernetes.io/revision": number.to_string() } },
            "spec": { "replicas": if number == 7 { 3 } else { 0 },
                "template": { "metadata": { "labels": { "app": "cart" } }, "spec": spec } },
            "status": { "replicas": if number == 7 { 3 } else { 0 }, "readyReplicas": 2 } })
    };
    let sets = json!({ "kind": "ReplicaSetList", "items": [
        set(6, "git.acme.example/cart:1.3", "2026-11-01T10:00:00Z"),
        set(7, "git.acme.example/cart:1.4", "2026-11-03T10:00:00Z")] });
    let event = |uid: &str, kind: &str, reason: &str, words: &str| {
        json!({ "metadata": { "uid": uid, "name": uid, "namespace": "shop" }, "type": kind,
            "reason": reason, "message": words, "count": 3,
            "involvedObject": { "kind": "Pod", "name": "cart-7f9", "namespace": "shop" },
            "firstTimestamp": "2026-11-03T10:00:00Z", "lastTimestamp": "2026-11-03T10:05:00Z",
            "source": { "component": "kubelet" } })
    };
    let events = json!({ "kind": "EventList", "items": [
        event("a", "Normal", "Pulled", "Container image already present on machine"),
        event("b", "Warning", "Unhealthy", "Readiness probe failed: HTTP probe failed with statuscode: 503")] });
    says(fake, "/api/v1/namespaces/shop/events", &events);
    says(fake, "/apis/apps/v1/namespaces/shop/replicasets", &sets);
    says(fake, CART, &cart);
    says(fake, POD, &pod);
    let log = "2026-11-03T10:00:01.100Z starts\n\
        2026-11-03T10:00:02.200Z {\"level\":\"info\",\"msg\":\"listens\",\"port\":8080}\n\
        2026-11-03T10:00:03.300Z {\"level\":\"warn\",\"msg\":\"slow query\",\"ms\":912}\n\
        2026-11-03T10:00:04.400Z ERROR no answer from till\n";
    fake.says(&format!("{POD}/log"), Some(Reply::json(200, log)));
}

impl Stage {
    fn spoken(cx: &mut TestAppContext) -> Self {
        let stage = Self::shown(cx);
        speaks(&stage.fake);
        stage
    }

    fn deployments(&mut self) {
        self.types(":");
        self.types("deploy");
        self.keys("enter");
        self.until("the deployments", |it| it.names() == ["cart"]);
    }

    pub fn opened(&mut self) -> Option<String> {
        self.update(|it, _, _| it.opened_detail().map(|it| it.place.name.clone()))
    }

    fn has_object(&mut self) -> bool {
        self.update(|it, _, _| {
            it.opened_detail().is_some_and(|it| it.kept.read(|it| it.object().is_some()))
        })
    }

    pub fn log(&mut self) -> String {
        self.update(|it, _, cx| it.log_text(cx))
    }

    fn waits(&mut self) {
        self.cx.executor().advance_clock(Duration::from_secs(120));
        self.cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(30));
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn a_row_opens_beside_the_list_and_only_what_shows_is_read(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.deployments();
    assert_eq!(stage.asked(CART), 0);
    stage.keys("down");
    assert_eq!(stage.opened(), None, "an arrow only chooses");
    stage.keys("enter");
    stage.until("it is read", Stage::has_object);
    assert_eq!(stage.opened().as_deref(), Some("cart"));
    assert_eq!(stage.asked("/events"), 0, "nobody looks at them");
    assert_eq!(stage.asked("/log"), 0);
    stage.until("its pods are listed", |it| {
        it.update(|it, _, _| it.opened_detail().unwrap().pods.is_some())
    });
    stage.until("by its labels", |it| it.asked("labelSelector=app%3Dcart") > 0);
    // Another tab lets the pods go.
    stage.types("v");
    assert!(stage.update(|it, _, _| it.opened_detail().unwrap().pods.is_none()));
    stage.until("the events", |it| it.asked("/events") > 0);
    stage.keys("escape");
    assert_eq!(stage.opened(), None);
    stage.until("only the list is followed", |it| it.fake.watches() == 2);
    let asked = stage.all_asked().len();
    stage.waits();
    let more: Vec<_> = stage.all_asked().split_off(asked);
    assert!(!more.iter().any(|it| it.contains("/events") || it.contains(CART)), "{more:?}");
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn a_page_that_goes_reads_no_detail(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.keys("down");
    stage.types("v");
    stage.until("the events", |it| it.asked("/events") > 0);
    stage.toggle();
    stage.until("nothing is open", |it| it.fake.watches() == 0);
    let asked = stage.all_asked().len();
    stage.waits();
    assert_eq!(stage.all_asked().len(), asked);
    stage.toggle();
    let events = stage.asked("/events");
    stage.until("it goes on", |it| it.asked("/events") > events);
    assert_eq!(stage.opened().as_deref(), Some("cart-7f9"));
}

#[gpui::test]
fn a_secret_is_listed_and_never_read(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.fake.list("/api/v1/secrets", |it| it.put("shop", "db", "Opaque"));
    stage.types(":");
    stage.types("secrets");
    stage.keys("enter");
    stage.until("it is listed", |it| it.names() == ["db"]);
    stage.keys("down enter");
    for _ in 0..8 {
        stage.types("}");
        stage.waits();
    }
    for sign in ["i", "h", "x"] {
        stage.types(sign);
        stage.waits();
    }
    let asked = stage.all_asked();
    let of_it: Vec<_> = asked.iter().filter(|it| it.contains("/secrets/")).collect();
    assert!(of_it.is_empty(), "{of_it:?}");
    let watched = asked.iter().filter(|it| it.contains("secrets"));
    assert!(watched.clone().all(|it| !it.contains("fieldSelector")), "only the list's");
    let line = stage.update(|it, _, _| it.detail_as_kubectl()).unwrap();
    assert_eq!(line, "kubectl --context fake-dev -n shop describe secrets db");
}

#[gpui::test]
fn what_is_shown_has_no_secret_in_it(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.deployments();
    stage.keys("down");
    stage.types("i");
    let yaml = |it: &mut Stage| {
        it.update(|it, _, _| it.opened_detail().and_then(|it| Some(it.yaml.as_ref()?.whole())))
    };
    stage.until("its YAML is drawn", |it| yaml(it).is_some());
    let yaml = yaml(&mut stage).unwrap();
    assert!(yaml.contains("name: DB_PASSWORD") && yaml.contains("value: info"), "{yaml}");
    assert!(!yaml.contains("hunter22") && !yaml.contains("ghp_fake"), "{yaml}");
    assert!(!yaml.contains("last-applied"), "{yaml}");
}

#[gpui::test]
fn it_is_shown_as_served_where_that_is_asked_for(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.deployments();
    stage.keys("down");
    stage.types("i");
    let served = |it: &mut Stage| {
        it.update(|it, _, _| {
            let served = it.opened_detail()?.served.as_ref()?;
            Some(served.came.as_ref()?.as_ref().ok()?.whole())
        })
    };
    stage.until("its YAML is drawn", |it| it.cx.debug_bounds("as served").is_some());
    let gets =
        |it: &Stage| it.all_asked().iter().filter(|it| it.ends_with("/deployments/cart")).count();
    let before = gets(&stage);
    stage.waits();
    assert_eq!((gets(&stage), served(&mut stage)), (before, None));
    stage.press("as served");
    stage.until("it is read", |it| served(it).is_some());
    let text = served(&mut stage).unwrap();
    assert!(text.contains("last-applied"), "{text}");
    assert!(!text.contains("hunter22") && !text.contains("ghp_fake"), "{text}");
    assert_eq!(gets(&stage), before + 1);
    // Another tab, and a page that goes, let go of it; so does a second press.
    stage.types("v");
    stage.types("i");
    assert_eq!(served(&mut stage), None);
    for goes in [true, false] {
        stage.press("as served");
        stage.until("it is read", |it| served(it).is_some());
        if goes {
            stage.toggle();
            stage.toggle();
        } else {
            stage.press("as served");
        }
        assert_eq!(served(&mut stage), None);
    }
}

#[gpui::test]
fn a_pod_opens_at_its_log(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.keys("down enter");
    stage.until("its log", |it| it.log().lines().count() == 4);
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Logs);
    let asked = stage.all_asked().into_iter().find(|it| it.contains("/log?")).unwrap();
    assert!(asked.contains("container=app&follow=true"), "{asked}");
    // What is let through is what is copied and saved.
    stage.update(|it, _, cx| it.show_least(Least::Warnings, cx));
    assert_eq!(stage.log().lines().count(), 2);
    stage.update(|it, _, cx| {
        it.show_least(Least::All, cx);
        it.log.filters.update(cx, |it, cx| it.set_text("PORT=80", cx));
    });
    assert!(stage.log().contains("listens") && stage.log().lines().count() == 1);
    stage.cx.run_until_parked();
    let drawn = stage.update(|it, _, _| it.opened_detail().unwrap().picked.texts());
    assert_eq!(drawn, ["listens  port=8080"]);
    let line = stage.update(|it, _, _| it.detail_as_kubectl()).unwrap();
    assert_eq!(line, "kubectl --context fake-dev -n shop logs cart-7f9 -c app --timestamps");
    // Another tab lets the log go.
    stage.types("i");
    let logs = stage.asked("/log?");
    stage.waits();
    assert_eq!(stage.asked("/log?"), logs);
}

#[gpui::test]
fn a_logs_errors_are_held_above_it(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.keys("down enter");
    stage.until("its log", |it| it.log().lines().count() == 4);
    stage.until("it is drawn", |it| it.cx.debug_bounds("log errors").is_some());
    stage.press("log errors");
    stage.press("error 0");
    let pins = |it: &mut Stage| it.update(|it, _, _| it.opened_detail().unwrap().pins.clone());
    let held = pins(&mut stage);
    assert_eq!((held.len(), held[0].lines.len(), held[0].marked), (1, 4, Some(3)));
    // Marking leaves every line there, and what is no expression holds none back.
    let words = |it: &mut Stage, words: &str| {
        it.update(|it, _, cx| it.log.filters.update(cx, |it, cx| it.set_text(words, cx)));
        it.log().lines().count()
    };
    assert_eq!(words(&mut stage, "till|slow"), 0);
    stage.press("log expression");
    assert_eq!((stage.log().lines().count(), words(&mut stage, "(")), (2, 4));
    stage.press("log marks");
    assert_eq!(words(&mut stage, "till"), 4);
    // What goes, goes; what is held stays, until somebody lets go of it.
    stage.update(|it, _, cx| it.clear_log(cx));
    stage.cx.run_until_parked();
    assert_eq!((stage.log(), pins(&mut stage).len()), (String::new(), 1));
    let shown = stage.update(|it, _, _| it.opened_detail().unwrap().picked.errors.len());
    assert_eq!(shown, 0);
}

#[gpui::test]
fn a_merged_log_leaves_out_what_a_person_says(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.deployments();
    stage.keys("down");
    stage.types("l");
    stage.until("a pod of it is read", |it| it.log().contains("starts"));
    let fills = |it: &mut Stage, at: usize, words: &str| {
        it.update(|it, _, cx| {
            let field = it.opened_detail().unwrap().form.as_ref().unwrap().fields[at].clone();
            field.update(cx, |it, cx| it.set_text(words, cx));
        });
    };
    let is_open = |it: &mut Stage| it.update(|it, _, _| it.opened_detail().unwrap().form.is_some());
    stage.press("include");
    fills(&mut stage, 3, "(");
    stage.keys("enter");
    assert!(is_open(&mut stage), "it is no expression");
    fills(&mut stage, 2, "APP");
    fills(&mut stage, 3, "till|slow");
    fills(&mut stage, 4, "ms=9");
    stage.keys("enter");
    assert!(!is_open(&mut stage));
    stage.until("only that", |it| it.log().contains("no answer from till"));
    let log = stage.log();
    assert!(!log.contains("starts") && !log.contains("slow") && !log.contains("proxy"), "{log}");
}

#[gpui::test]
fn it_says_what_is_wrong_with_it(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.deployments();
    stage.keys("down enter");
    stage.types("i");
    let findings = |it: &mut Stage| {
        it.update(|it, _, _| {
            let found = it.opened_detail()?.kept.read(|it| it.findings(clusters::wall()));
            Some(found.iter().map(|it| it.check.code()).collect::<Vec<_>>())
        })
    };
    stage.until("its object", |it| findings(it).is_some_and(|it| !it.is_empty()));
    // One for each thing that each of its two containers lacks.
    let found = findings(&mut stage).unwrap();
    assert!(found.starts_with(&["K101", "K101", "K102", "K102"]), "{found:?}");
}

#[gpui::test]
fn a_deployments_logs_are_its_pods(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.deployments();
    stage.keys("down");
    stage.types("l");
    stage.until("a pod of it is read", |it| it.log().contains("cart-7f9"));
    let is_merged = stage.update(|it, _, _| {
        let opened = it.opened_detail().unwrap();
        opened.kept.read(|it| matches!(it.logs(), Logs::Many(_)))
    });
    assert!(is_merged);
    let line = stage.update(|it, _, _| it.detail_as_kubectl()).unwrap();
    assert!(line.contains("-l app=cart --all-containers"), "{line}");
}

#[gpui::test]
fn a_link_is_followed_and_gone_back_from(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.deployments();
    stage.keys("down enter");
    stage.until("it is read", Stage::has_object);
    let link = |version: &str, kind: &str, name: &str| overterm_kube_detail::object::Link {
        version: version.into(),
        kind: kind.into(),
        namespace: Some("shop".into()),
        name: name.into(),
    };
    stage.update(|it, _, cx| it.follow_link(&link("v1", "Pod", "cart-7f9"), cx));
    assert_eq!(stage.opened().as_deref(), Some("cart-7f9"));
    stage.types("[");
    assert_eq!(stage.opened().as_deref(), Some("cart"));
    stage.types("]");
    assert_eq!(stage.opened().as_deref(), Some("cart-7f9"));
    stage.update(|it, _, cx| it.follow_link(&link("acme.example/v1", "Gadget", "x"), cx));
    assert_eq!(stage.says(), "fake-dev serves no Gadget (acme.example/v1).");
    assert_eq!(stage.opened().as_deref(), Some("cart-7f9"));
    // A context that is left takes its object with it.
    stage.update(|it, _, cx| it.pick_context("kind-shop", cx));
    assert_eq!(stage.opened(), None);
}

#[gpui::test]
fn a_tab_that_a_kind_doesnt_have_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.fake.list(NAMESPACES, |it| it.streams = Streams::Serves);
    stage.types(":");
    stage.types("namespaces");
    stage.keys("enter");
    stage.until("they are listed", |it| it.names().len() == 3);
    stage.types("i");
    assert_eq!(stage.says(), "Nothing is selected.");
    stage.keys("down");
    stage.types("l");
    assert_eq!(stage.says(), "A Namespace has no Logs here.");
    assert_eq!(stage.opened(), None);
}

#[gpui::test]
fn an_object_that_is_named_offers_what_there_is_of_it(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    let link = |kind: &str, name: &str| Link {
        version: "v1".into(),
        kind: kind.into(),
        namespace: Some("shop".into()),
        name: name.into(),
    };
    let count = |it: &mut Stage, link| it.update(|it, _, cx| it.link_menu(&link, cx).len());
    assert_eq!(count(&mut stage, link("Pod", "cart-7f9")), 6, "its four tabs, a line, its name");
    assert_eq!(count(&mut stage, link("Till", "one")), 1, "nobody serves it: its name");
}

/// It is opened, so that the person sees what is told of it, and its events are read once.
#[gpui::test]
fn an_agent_is_asked_about_the_row_that_is_chosen(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    stage.types("a");
    assert_eq!(stage.says(), "Nothing is selected.");
    stage.keys("down");
    stage.types("a");
    let told = stage.told();
    assert_eq!(stage.opened().as_deref(), Some("cart-7f9"));
    let whole = told.prompt(&told.question, Default::default()).text;
    assert!(whole.starts_with("What is wrong with pod shop/cart-7f9 ("), "{whole}");
    assert!(whole.contains("in context fake-dev.") && whole.contains("Readiness probe failed"));
    assert!(whole.contains("kubectl --context fake-dev -n shop"), "{whole}");
    assert!(!whole.contains("hunter22") && !whole.contains("ghp_fake"), "{whole}");
    assert!(told.is_made && told.folder.is_none());
    assert_eq!(stage.says(), "");
    // Once: what comes later of it tells nobody.
    stage.waits();
    assert!(!stage.has_told());
    // And by the button beside its name.
    stage.press("Ask an Agent Why…");
    assert_eq!(stage.told().subject, told.subject);
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn picked_lines_go_to_an_agent(cx: &mut TestAppContext) {
    use overterm_window::commands::AskSelection;
    let mut stage = Stage::spoken(cx);
    stage.cx.dispatch_action(AskSelection);
    assert_eq!(stage.says(), "Nothing is selected.");
    stage.keys("down enter");
    stage.until("its log", |it| it.log().lines().count() == 4);
    stage.cx.run_until_parked();
    // With no line picked it is about the object, as `a` is.
    stage.cx.dispatch_action(AskSelection);
    assert!(stage.told().question.starts_with("What is wrong with pod shop/cart-7f9"));
    let pick = |stage: &mut Stage, at: usize, is_as_far| {
        stage.update(|it, _, cx| {
            let id = it.opened_detail().unwrap().picked.rows[at].id;
            it.pick_line(id, is_as_far, cx);
        });
    };
    pick(&mut stage, 2, false);
    pick(&mut stage, 1, true);
    let lines = stage.update(|it, _, _| it.picked_lines());
    let whole = stage.log();
    assert_eq!(lines, whole.lines().skip(1).take(2).collect::<Vec<_>>());
    stage.cx.dispatch_action(AskSelection);
    let told = stage.told();
    assert_eq!(told.subject, "2 log lines of cart-7f9");
    assert!(told.text.starts_with("2 lines of the log of pod/cart-7f9, container app in context"));
    assert!(told.text.contains(&lines.join("\n")) && told.is_made);
    // The only one pressed again is let go of.
    pick(&mut stage, 0, false);
    pick(&mut stage, 0, false);
    assert!(stage.update(|it, _, _| it.picked_lines()).is_empty());
}

#[gpui::test]
fn a_snapshot_goes_into_the_note_once_a_person_says_so(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    let snapshot = |stage: &mut Stage| {
        stage.update(|it, _, cx| {
            let id = it.row(0, |row, _| row.id().to_owned()).unwrap();
            let place = it.place_of_row(&id).unwrap();
            it.ask_for_snapshot(place, cx);
        });
        stage.until("it asks", |it| it.question_of().is_some());
    };
    snapshot(&mut stage);
    let title = stage.question_of().unwrap().title.to_string();
    assert!(title.contains("into today's note?"), "{title}");
    stage.keys("escape");
    assert!(stage.host.kept.borrow().is_empty());
    snapshot(&mut stage);
    stage.keys("enter");
    stage.cx.run_until_parked();
    let kept = stage.host.kept.borrow().clone();
    assert_eq!(kept.len(), 1);
    assert!(kept[0].text.contains("cart-7f9") && !stage.has_told(), "{:?}", kept[0]);
    // Asking why goes to an agent as ever.
    stage.types("a");
    stage.until("an agent is asked", |it| it.has_told());
}

/// Its history has every revision that it can get back, and `kubectl` does it in a tab.
#[gpui::test]
fn a_deployment_is_rolled_back_in_a_terminal(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    super::changing::allows(&stage.fake, true);
    stage.deployments();
    stage.keys("down");
    stage.types("h");
    stage.until("its history", |it| {
        it.update(|it, _, _| {
            it.opened_detail().is_some_and(|it| {
                it.kept.read(|it| it.history().is_some_and(|it| it.revisions.len() == 2))
            })
        })
    });
    stage.until("it is drawn", |it| it.cx.debug_bounds("roll back to 6").is_some());
    assert!(stage.cx.debug_bounds("roll back to 7").is_none(), "it is what runs");
    stage.press("roll back to 6");
    stage.until("it asks", |it| it.question_of().is_some());
    let asks = stage.question_of().unwrap();
    let at = "Roll back deployment shop/cart to revision 6?";
    assert_eq!((&*asks.title, &*asks.button), (at, "Roll Back in a Tab"));
    assert!(asks.lines[0].contains("git.acme.example/cart:1.3"), "{:?}", asks.lines);
    let line = "rollout undo deployment/cart --to-revision=6 --context fake-dev -n shop";
    assert!(asks.lines[1].ends_with(line), "{:?}", asks.lines);
    assert!(stage.host.typed.borrow().is_empty());
    stage.press("say yes");
    assert_eq!(stage.enters(1), ("fake-dev".to_owned(), line.to_owned()));

    // One that is paused isn't, and kubectl would say so too late.
    let paused = json!({ "kind": "Deployment", "metadata": { "name": "cart", "namespace": "shop",
        "uid": "d" }, "spec": { "paused": true } });
    says(&stage.fake, CART, &paused);
    stage.update(|it, window, cx| {
        let place = it.opened_detail().unwrap().place.clone();
        it.enter_these(Inside::RollBack(6), vec![place], window, cx);
    });
    stage.until("it is said", |it| it.says().contains("resume it first"));
    assert_eq!(stage.host.typed.borrow().len(), 1);
}

/// For a drawing: what was read already, and only while the page is on screen.
#[gpui::test]
fn the_tree_on_screen_is_handed_over(cx: &mut TestAppContext) {
    let mut stage = Stage::spoken(cx);
    let page = crate::Kubernetes(stage.page());
    let tree = |stage: &mut Stage| stage.cx.update(|_, cx| page.shown_tree(cx));
    assert!(tree(&mut stage).is_none());
    stage.deployments();
    stage.keys("down enter");
    stage.until("its tree", |it| tree(it).is_some_and(|it| !it.root.children.is_empty()));
    let there = tree(&mut stage).unwrap();
    assert_eq!((&*there.root.kind, &*there.root.name), ("Deployment", "cart"));
    let window = stage.window;
    window.update(&mut stage.cx, |it, window, cx| it.show_panel("kubernetes", window, cx)).unwrap();
    stage.cx.run_until_parked();
    assert!(tree(&mut stage).is_none());
}

const TRACE: &str = "4bf92f3577b34da6a3ce929d0e0e4736";

type Ran = Rc<RefCell<Vec<(String, overterm_kube_detail::loki::Plan)>>>;

impl Stage {
    /// With saved connections, what was run on them, and what Loki answers once.
    fn observes(cx: &mut TestAppContext) -> (Self, Ran, Answers) {
        use overterm_database::connection::{Connection, Kind};
        let named = ContextSettings { loki: Some("Shop Logs".into()), ..Default::default() };
        let mut options = options();
        options.contexts.insert("fake-dev".into(), named);
        let mut stage = Self::with(options, cx);
        stage.toggle();
        stage.until("its pods are there", |it| it.names() == ["cart-7f9", "desk-2b1"]);
        speaks(&stage.fake);
        let (ran, answers) = (Ran::default(), Answers::default());
        let (runs, gives) = (ran.clone(), answers.clone());
        let databases = crate::Databases {
            saved: Rc::new(|_| {
                let loki = Connection::new("l", "Shop Logs", Kind::Loki);
                vec![loki, Connection::new("t", "Traces", Kind::Tempo)]
            }),
            reads: Rc::new(move |id, plan, _| {
                runs.borrow_mut().push((id, plan));
                Task::ready(gives.borrow_mut().pop().unwrap_or_else(|| Ok(Vec::new())))
            }),
        };
        stage.clusters.update(&mut stage.cx, |it, _| it.databases = Some(databases));
        (stage, ran, answers)
    }

    fn loki_question(&mut self) -> Option<overterm_window::Confirmation> {
        self.window.read_with(&self.cx, |it, cx| it.confirmation(cx).cloned()).unwrap()
    }
}

type Answers = Rc<RefCell<Vec<Result<Vec<overterm_database::observability::LokiLine>, String>>>>;

#[gpui::test]
fn older_lines_come_from_loki_once_its_query_was_seen(cx: &mut TestAppContext) {
    use overterm_database::observability::LokiLine;
    let (mut stage, ran, answers) = Stage::observes(cx);
    stage.keys("down enter");
    stage.until("its log", |it| it.log().lines().count() == 4);
    stage.until("it is offered", |it| it.cx.debug_bounds("older in loki").is_some());
    let at = |stamp: &str| stamp.parse::<jiff::Timestamp>().unwrap().as_nanosecond() as i64;
    let line = |stamp: &str, line: &str| LokiLine {
        nanos: at(stamp),
        labels: [("pod".to_owned(), "cart-7f9".to_owned())].into(),
        line: line.into(),
        index: 0,
    };
    answers.borrow_mut().extend([
        Err("no route to it".into()),
        Ok(vec![
            line("2026-11-03T10:00:01.100Z", "starts"),
            line("2026-11-03T09:59:59Z", &format!("level=error pay traceID={TRACE}")),
            line("2026-11-03T09:59:00Z", "an older one"),
        ]),
    ]);
    stage.press("older in loki");
    let asks = stage.loki_question().unwrap();
    let words = asks.lines.join("\n");
    let query = r#"{namespace="shop", pod="cart-7f9", container="app"}"#;
    assert!(words.contains("“Shop Logs”, over the 6 hours before the oldest line"), "{words}");
    assert!(words.ends_with(query) && ran.borrow().is_empty(), "{words}");
    // A no runs nothing.
    stage.keys("escape");
    assert!(stage.loki_question().is_none() && ran.borrow().is_empty());

    stage.press("older in loki");
    assert!(stage.loki_question().is_some());
    stage.keys("enter");
    stage.until("it is read", |it| it.log().lines().count() == 6);
    {
        let ran = ran.borrow();
        let (id, plan) = &ran[0];
        assert_eq!((ran.len(), id.as_str(), plan.query.as_str()), (1, "l", query));
        assert_eq!(plan.end, at("2026-11-03T10:00:01.100Z"));
    }
    let log = stage.log();
    let first: Vec<_> = log.lines().take(3).collect();
    assert!(first[0].starts_with("2026-11-03T09:59:00Z loki an older one"), "{log}");
    assert!(first[1].contains(TRACE) && first[2].contains("starts"), "{log}");
    let said = |it: &mut Stage| it.update(|it, _, _| it.loki_said());
    assert_eq!(said(&mut stage), Some(("2 from Loki".into(), false)));
    // What goes wrong is said, and nothing of the log goes.
    stage.press("older in loki");
    stage.keys("enter");
    stage.until("it is said", |it| said(it).is_some_and(|it| it.1));
    assert_eq!(said(&mut stage).unwrap().0, "Loki: no route to it");
    assert_eq!(stage.log().lines().count(), 6);
    // Of another container's log it says nothing.
    stage.update(|it, _, cx| it.pick_container("proxy", false, cx));
    assert_eq!(said(&mut stage), None);

    stage.update(|it, _, cx| it.open_trace(TRACE, cx));
    stage.cx.run_until_parked();
    let typed = stage.host.typed.borrow_mut().pop();
    assert_eq!(typed, Some(Typed::Trace { connection: "t".into(), trace: TRACE.into() }));
}

#[gpui::test]
fn nothing_is_offered_of_a_loki_that_isnt_there(cx: &mut TestAppContext) {
    let (mut stage, ran, _) = Stage::observes(cx);
    let has_it = |it: &mut Stage| it.cx.debug_bounds("older in loki").is_some();
    stage.keys("down enter");
    stage.until("it is offered", has_it);
    // No context names one; then the Database page is off.
    for (is_named, has_databases) in [(false, true), (true, false)] {
        let mut now = options();
        let loki = is_named.then(|| "Shop Logs".to_owned());
        let named = ContextSettings { loki, ..Default::default() };
        now.contexts.insert("fake-dev".into(), named);
        now.has_databases = has_databases;
        stage.clusters.update(&mut stage.cx, |it, cx| it.set(now, cx));
        stage.until("it is not", |it| !has_it(it));
    }
    stage.update(|it, _, cx| it.open_trace(TRACE, cx));
    assert!(stage.says().contains("name a Tempo connection for fake-dev"));
    assert!(ran.borrow().is_empty());
}
