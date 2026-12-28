use overterm_kube_rows::kind::Kind;
use serde_json::json;

use super::*;

fn now(ms: u64) -> Now {
    Now { since: Duration::from_millis(ms), clock: 1_000 }
}

fn place(group: &str, resource: &str, title: &str) -> Place {
    Place::new(Kind::new(group, "v1", resource, true), title, Some("shop"), "web")
}

fn shown(place: Place, tab: Tab) -> Detail {
    let mut detail = Detail::new(place, None, 20);
    detail.look(tab, true);
    detail
}

/// Everything it asks for now, each with its path.
fn asks(detail: &mut Detail, ms: u64) -> Vec<(Request, String)> {
    let step = |step| match step {
        Step::Ask { request, ask, .. } => Some((request, ask.path)),
        Step::Close(_) => None,
    };
    std::iter::from_fn(|| detail.next(now(ms))).filter_map(step).collect()
}

fn answers(detail: &mut Detail, request: Request, code: u16, body: &Value, ms: u64) {
    let body = body.to_string();
    let answer = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
    detail.heard(request, answer, now(ms));
}

fn deployment(version: &str, replicas: u8) -> Value {
    json!({ "kind": "Deployment", "apiVersion": "apps/v1",
        "metadata": { "name": "web", "namespace": "shop", "uid": "u", "resourceVersion": version,
            "annotations": { "kubectl.kubernetes.io/last-applied-configuration": "hunter22" } },
        "spec": { "replicas": replicas, "selector": { "matchLabels": { "app": "web" } } } })
}

const DEPLOYMENT: &str = "/apis/apps/v1/namespaces/shop/deployments/web";

#[test]
fn an_object_is_read_once_and_followed_while_it_shows() {
    let mut detail = shown(place("apps", "deployments", "Deployment"), Tab::Yaml);
    let first = asks(&mut detail, 0);
    assert_eq!(first.iter().map(|it| &*it.1).collect::<Vec<_>>(), [DEPLOYMENT]);
    answers(&mut detail, first[0].0, 200, &deployment("5", 1), 1);
    assert_eq!((detail.state(), detail.news.object), (&State::There, 1));
    assert!(!format!("{:?}", detail.object()).contains("hunter22"));
    let watch = asks(&mut detail, 2);
    assert_eq!(watch.len(), 1);
    assert!(watch[0].1.contains("fieldSelector=metadata.name%3Dweb&resourceVersion=5"));
    let line =
        |kind: &str, object: Value| format!("{}\n", json!({ "type": kind, "object": object }));
    let changes = line("MODIFIED", deployment("6", 3)) + &line("BOOKMARK", json!({}));
    let (a, b) = changes.split_at(40);
    detail.heard(watch[0].0, Heard::Bytes(a.as_bytes()), now(3));
    assert_eq!(detail.news.object, 1);
    detail.heard(watch[0].0, Heard::Bytes(b.as_bytes()), now(4));
    assert_eq!(detail.object().unwrap().json()["spec"]["replicas"], 3);

    // Another tab needs no watch.
    detail.look(Tab::Files, true);
    assert_eq!(detail.next(now(5)), Some(Step::Close(watch[0].0)));
    assert!(asks(&mut detail, 90_000).is_empty() && detail.wakes().is_none());
    detail.look(Tab::Yaml, true);
    let watch = asks(&mut detail, 90_001);
    assert!(watch[0].1.contains("resourceVersion=6"));
    detail.heard(watch[0].0, Heard::Ended, now(100_000));
    assert!(asks(&mut detail, 100_001).is_empty());
    let again = asks(&mut detail, 101_000);
    assert_eq!(again[0].1, DEPLOYMENT);
    answers(&mut detail, again[0].0, 404, &json!({}), 101_001);
    assert_eq!((detail.state(), detail.object().is_some()), (&State::Gone, true));
    assert!(asks(&mut detail, 200_000).is_empty());
}

/// What changed is marked on the charts, and the object says what they are held against.
#[test]
fn for_the_charts_it_is_followed_with_what_changed() {
    let mut detail = shown(place("apps", "deployments", "Deployment"), Tab::Metrics);
    let first = asks(&mut detail, 0);
    answers(&mut detail, first[0].0, 200, &deployment("5", 1), 1);
    let then = asks(&mut detail, 2);
    let has = |what: &str| then.iter().any(|it| it.1.contains(what));
    assert!(has("fieldSelector=metadata.name%3Dweb&resourceVersion=5"), "{then:?}");
    assert!(has("/replicasets?"), "{then:?}");

    let mut detail = shown(place("", "pods", "Pod"), Tab::Metrics);
    let first = asks(&mut detail, 0);
    let pod = json!({ "kind": "Pod", "metadata": { "name": "web", "namespace": "shop",
        "resourceVersion": "3" }, "spec": { "containers": [{ "name": "app" }] } });
    let object = first.iter().find(|it| it.1.ends_with("/pods/web")).unwrap();
    answers(&mut detail, object.0, 200, &pod, 1);
    let mut then = asks(&mut detail, 2);
    then.extend(first);
    let has = |what: &str| then.iter().any(|it| it.1.contains(what));
    assert!(has("/events?") && has("/pods?") && !has("/log?"), "{then:?}");
}

#[test]
fn a_secret_is_never_asked_for() {
    for tab in [Tab::Overview, Tab::Yaml, Tab::Events, Tab::History, Tab::Logs] {
        let mut detail = shown(place("", "secrets", "Secret"), tab);
        for ms in [0, 100_000] {
            detail.refresh();
            for (_, path) in asks(&mut detail, ms) {
                assert!(path.starts_with("/api/v1/namespaces/shop/events?"), "{path}");
            }
        }
        assert_eq!(detail.state(), &State::Withheld);
    }
}

#[test]
fn hidden_it_asks_for_nothing() {
    let mut detail = shown(place("", "pods", "Pod"), Tab::Logs);
    let first = asks(&mut detail, 0);
    let pod = json!({ "kind": "Pod", "metadata": { "name": "web", "namespace": "shop" },
        "spec": { "containers": [{ "name": "app" }] } });
    answers(&mut detail, first[0].0, 200, &pod, 1);
    let log = asks(&mut detail, 2);
    assert!(log.len() == 1 && log[0].1.contains("/log?container=app&follow=true"), "{log:?}");
    detail.look(Tab::Logs, false);
    assert_eq!(detail.next(now(3)), Some(Step::Close(log[0].0)));
    assert_eq!((detail.next(now(90_000)), detail.wakes()), (None, None));
}

#[test]
fn events_are_asked_for_again_and_those_there_are_stay() {
    let mut detail = shown(place("", "configmaps", "ConfigMap"), Tab::Events);
    let first = asks(&mut detail, 0);
    assert!(first[0].1.ends_with("/configmaps/web") && first.len() == 1);
    answers(&mut detail, first[0].0, 403, &json!({ "message": "not yours" }), 1);
    assert_eq!(detail.state(), &State::Failed("not yours".into()));
    let ask = asks(&mut detail, 2);
    assert!(ask.len() == 1 && ask[0].1.contains("/events?"));
    let list = json!({ "items": [{ "metadata": { "uid": "1" }, "reason": "Pulled" }] });
    answers(&mut detail, ask[0].0, 200, &list, 3);
    assert_eq!(detail.wakes(), Some(Duration::from_millis(30_002)));
    assert!(asks(&mut detail, 20_000).is_empty());
    let ask = asks(&mut detail, 30_002);
    answers(&mut detail, ask[0].0, 500, &json!({ "message": "etcd" }), 30_003);
    let events = detail.events();
    assert_eq!((events.all.len(), events.problem.as_deref()), (1, Some("etcd")));
}

#[test]
fn a_tree_is_read_by_a_few_lists_at_once() {
    let mut detail = shown(place("apps", "deployments", "Deployment"), Tab::Overview);
    let first = asks(&mut detail, 0);
    answers(&mut detail, first[0].0, 200, &deployment("5", 1), 1);
    let mut lists = asks(&mut detail, 2);
    assert_eq!(lists.len(), 1 + LISTS);
    let mut seen = 0;
    while let Some((request, path)) = lists.pop() {
        if path.contains("watch=1") {
            continue;
        }
        seen += 1;
        assert!(path.contains("limit=") && path.contains("/namespaces/shop/"), "{path}");
        answers(&mut detail, request, 200, &json!({ "items": [] }), 3);
        lists.extend(asks(&mut detail, 4));
    }
    assert_eq!(seen, 5, "ReplicaSets, pods, accounts, Services, Ingresses");
    let tree = detail.tree().unwrap();
    assert_eq!(tree.root.name, "web");
    assert_eq!(
        tree.notes,
        ["The ServiceAccounts in shop couldn't be read: the answer is no such list."]
    );
}

#[test]
fn a_history_waits_for_the_names_of_what_it_owns() {
    let mut detail = shown(place("apps", "deployments", "Deployment"), Tab::History);
    let first = asks(&mut detail, 0);
    answers(&mut detail, first[0].0, 200, &deployment("5", 1), 1);
    let asked = asks(&mut detail, 2);
    assert_eq!(asked.len(), 2, "{asked:?}");
    for (request, _) in asked {
        answers(&mut detail, request, 200, &json!({ "items": [] }), 3);
    }
    assert!(detail.history().is_none());
    let warnings = asks(&mut detail, 4);
    assert!(warnings.len() == 2 && warnings.iter().all(|it| it.1.contains("type%3DWarning")));
    for (request, _) in warnings {
        answers(&mut detail, request, 403, &json!({ "message": "no" }), 5);
    }
    assert_eq!(detail.history().unwrap().notes.len(), 2);
}
