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

#[test]
fn a_cron_jobs_runs_are_read_anew_when_it_says_that_one_ended() {
    let cron = |version: &str| {
        json!({ "apiVersion": "batch/v1", "kind": "CronJob",
            "metadata": { "name": "web", "namespace": "shop", "uid": "c",
                "resourceVersion": version },
            "spec": { "schedule": "0 4 * * *", "failedJobsHistoryLimit": 2 } })
    };
    let job = |name: &str, day: u8, owner: &str, end: &str| {
        json!({ "metadata": { "name": name, "namespace": "shop",
                "creationTimestamp": format!("2026-01-0{day}T04:00:00Z"),
                "ownerReferences": [{ "uid": owner }] },
            "status": { "startTime": format!("2026-01-0{day}T04:00:01Z"),
                "conditions": [{ "type": end, "status": "True", "reason": "BackoffLimitExceeded",
                    "lastTransitionTime": format!("2026-01-0{day}T04:01:01Z") }] } })
    };
    let mut detail = shown(place("batch", "cronjobs", "CronJob"), Tab::Runs);
    let first = asks(&mut detail, 0);
    assert_eq!(first.len(), 1, "{first:?}");
    answers(&mut detail, first[0].0, 200, &cron("1"), 1);
    let then = asks(&mut detail, 2);
    let (list, watch) = (&then[1], &then[0]);
    assert!(list.1.starts_with("/apis/batch/v1/namespaces/shop/jobs?"), "{then:?}");
    let jobs = [
        job("web-1", 1, "c", "Complete"),
        job("other", 3, "x", "Failed"),
        job("web-2", 2, "c", "Failed"),
    ];
    answers(&mut detail, list.0, 200, &json!({ "metadata": {}, "items": jobs }), 3);
    let runs = detail.runs().unwrap();
    assert_eq!(runs.all.iter().map(|it| &*it.name).collect::<Vec<_>>(), ["web-2", "web-1"]);
    assert_eq!((runs.kept, runs.all[0].took(0)), ([3, 2], Some(60_000)));
    let finding = runs.finding.as_ref().unwrap();
    assert_eq!(finding.sentence, "its last run, job/web-2, failed: BackoffLimitExceeded");
    assert!(matches!(detail.next_run(0), Some(Next::At { is_assumed: true, .. })));
    assert!(asks(&mut detail, 90_000).is_empty());

    let line = format!("{}\n", json!({ "type": "MODIFIED", "object": cron("2") }));
    detail.heard(watch.0, Heard::Bytes(line.as_bytes()), now(90_001));
    let again = asks(&mut detail, 90_002);
    assert_eq!(again.len(), 1);
    assert_eq!(detail.runs().unwrap().all.len(), 2, "those there are stay");
    // A list that was cut may miss the newest.
    let cut = json!({ "metadata": { "continue": "x" }, "items": [jobs[2]] });
    answers(&mut detail, again[0].0, 200, &cut, 90_003);
    let runs = detail.runs().unwrap();
    assert_eq!((runs.notes.len(), &runs.finding), (1, &None));
}

#[test]
fn who_may_reach_it_is_asked_once_and_told_anew_when_it_changes() {
    let pod = |version: &str, app: &str| {
        json!({ "kind": "Pod", "metadata": { "name": "web", "namespace": "shop",
            "resourceVersion": version, "labels": { "app": app } } })
    };
    let mut detail = shown(place("", "pods", "Pod"), Tab::Network);
    let first = asks(&mut detail, 0);
    assert_eq!(first.len(), 1, "{first:?}");
    answers(&mut detail, first[0].0, 200, &pod("1", "web"), 1);
    let then = asks(&mut detail, 2);
    assert_eq!(then.len(), 4, "its watch and the three: {then:?}");
    for (request, path) in &then {
        let policy = json!({ "metadata": { "name": "deny" },
            "spec": { "podSelector": { "matchLabels": { "app": "web" } } } });
        let (code, body) = match &**path {
            it if it.contains("networkpolicies") => (200, json!({ "items": [policy] })),
            it if it.contains("/pods?limit") => (403, json!({ "message": "no" })),
            it if it.ends_with("/namespaces/shop") => {
                (200, json!({ "metadata": { "name": "shop" } }))
            }
            _ => continue,
        };
        assert!(detail.reach().is_none());
        answers(&mut detail, *request, code, &body, 3);
    }
    let said = detail.reach().unwrap().unwrap().said();
    assert!(said.contains("Isolated for ingress by deny"), "{said}");
    assert!(said.contains("pods couldn't be listed"), "{said}");
    let watch = then.iter().find(|it| it.1.contains("watch=")).unwrap().0;
    let line = format!("{}\n", json!({ "type": "MODIFIED", "object": pod("2", "till") }));
    detail.heard(watch, Heard::Bytes(line.as_bytes()), now(4));
    assert!(!detail.reach().unwrap().unwrap().said().contains("Isolated"));
    assert!(asks(&mut detail, 90_000).is_empty());
}

/// Its events are read for that alone, and what an object keeps to itself is in none of it.
#[test]
fn an_agent_is_told_once_the_events_are_there() {
    let mut detail = shown(place("", "pods", "Pod"), Tab::Yaml);
    let first = asks(&mut detail, 0);
    let pod = json!({ "kind": "Pod", "metadata": { "name": "web", "namespace": "shop",
            "resourceVersion": "3" },
        "spec": { "containers": [{ "name": "app", "image": "acme/web:2",
            "env": [{ "name": "WORD", "value": "hunter22" }] }] },
        "status": { "phase": "Running", "containerStatuses": [{ "name": "app", "ready": false,
            "restartCount": 9, "image": "acme/web:2", "state": { "waiting": {
                "reason": "CrashLoopBackOff", "message": "back-off 5m0s" } } }] } });
    answers(&mut detail, first[0].0, 200, &pod, 1);
    let then = asks(&mut detail, 2);
    assert!(!then.iter().any(|it| it.1.contains("/events?")), "nobody asked: {then:?}");
    assert_eq!(detail.brief("context dev", 1_000), None);
    detail.ask();
    assert_eq!(detail.brief("context dev", 1_000), None, "they are still to come");
    let then = asks(&mut detail, 3);
    let events = then.iter().find(|it| it.1.contains("/events?")).expect("they are asked for");
    let event = json!({ "metadata": { "uid": "a", "name": "a", "namespace": "shop" },
        "type": "Warning", "reason": "BackOff", "message": "restarting\nfailed container",
        "count": 4, "involvedObject": { "kind": "Pod", "name": "web", "namespace": "shop" } });
    answers(&mut detail, events.0, 200, &json!({ "kind": "EventList", "items": [event] }), 4);
    let brief = detail.brief("context dev", 1_000).unwrap().unwrap();
    assert!(brief.question.starts_with("What is wrong with pod shop/web (BackOff)"), "{brief:?}");
    assert!(brief.question.contains("Only read in the cluster"), "{brief:?}");
    assert!(brief.text.starts_with("Kubernetes pod shop/web, in context dev.\n"), "{brief:?}");
    assert!(brief.text.contains("What is wrong:\n- "), "{}", brief.text);
    let of = |title: &str| brief.parts.iter().find(|it| it.title == title).unwrap();
    assert!(of("Its events").text.contains("- Warning BackOff"), "{brief:?}");
    assert!(of("Its events").text.contains("restarting failed container"), "{brief:?}");
    assert!(!format!("{brief:?}").contains("hunter22"), "{brief:?}");
    assert_eq!(detail.brief("context dev", 1_000), None, "it is told once");
}

#[test]
fn what_nothing_is_wrong_with_isnt_asked_about() {
    let told = |place: Place| {
        let mut detail = shown(place, Tab::Overview);
        detail.ask();
        // Its events are asked for by its uid, which comes with it.
        for ms in [0, 1] {
            for (request, path) in asks(&mut detail, ms) {
                let body = match path.contains("/events?") {
                    true => json!({ "kind": "EventList", "items": [] }),
                    false => json!({ "kind": "ServiceAccount", "apiVersion": "v1",
                        "metadata": { "name": "web", "namespace": "shop" } }),
                };
                answers(&mut detail, request, 200, &body, 1);
            }
        }
        detail.brief("context dev", 1_000).unwrap().unwrap_err()
    };
    let why = told(place("", "serviceaccounts", "ServiceAccount"));
    assert!(why.starts_with("Nothing is wrong with serviceaccount shop/web"), "{why}");
    assert_eq!(told(place("", "secrets", "Secret")), crate::brief::NEVER);
    assert_eq!(told(place("", "configmaps", "ConfigMap")), crate::brief::NEVER);
}
