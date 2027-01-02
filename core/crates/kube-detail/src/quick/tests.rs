use overterm_kube_rows::kind::Kind;
use serde_json::json;

use super::*;

const NOW: Now = Now { since: Duration::from_secs(1), clock: 0 };

fn pod(status: &Value) -> Value {
    json!({ "kind": "Pod", "metadata": { "name": "web", "namespace": "shop" }, "status": status })
}

fn quick(kind: Kind, title: &str) -> Quick {
    Quick::new(Place::new(kind, title, Some("shop"), "web"), Duration::ZERO)
}

/// Answers what is asked by `says` until nothing is, and says what was asked.
fn answer(quick: &mut Quick, now: Now, says: impl Fn(&str) -> (u16, String)) -> Vec<String> {
    let mut asked = Vec::new();
    while let Some(Step::Ask { request, ask, streams }) = quick.next(now) {
        assert!(!streams);
        let (code, body) = says(&ask.path);
        let body = body.as_bytes();
        quick.heard(request, Heard::Answer { code, retry_after: None, body }, now);
        asked.push(ask.path);
    }
    asked
}

fn words(lines: &[Line]) -> Vec<&str> {
    lines.iter().map(|it| &*it.words).collect()
}

#[test]
fn a_pod_that_falls_over_says_why_and_the_log_before() {
    let status = json!({ "containerStatuses": [
        { "name": "side", "ready": true, "state": { "running": {} } },
        { "name": "web", "ready": false, "restartCount": 4,
            "state": { "waiting": { "reason": "CrashLoopBackOff", "message": "back-off\n 5m" } },
            "lastState": { "terminated": { "reason": "OOMKilled", "exitCode": 137 } } }] });
    let mut quick = quick(Kind::pods(), "Pod");
    let asked = answer(&mut quick, NOW, |path| match path {
        it if it.contains("/log?") => {
            let line = |at| format!("2026-01-01T00:00:{at:02}Z line {at}\n");
            (200, (0..20).map(line).collect::<String>() + "2026-01-01T00:00:30Z ERROR no\n")
        }
        it if it.contains("/events?") => {
            let event = json!({ "type": "Warning", "reason": "BackOff", "message": "again" });
            (200, json!({ "items": vec![event; 9] }).to_string())
        }
        _ => (200, pod(&status).to_string()),
    });
    assert_eq!(asked.len(), 3);
    let log = asked.iter().find(|it| it.contains("/log?")).unwrap();
    for part in ["container=web", "previous=true", "tailLines=15", "limitBytes="] {
        assert!(log.contains(part) && !log.contains("follow"), "{log}");
    }
    let Part::There(reasons) = &quick.reasons else { panic!("{quick:?}") };
    assert_eq!(
        words(reasons),
        [
            "web: waiting — CrashLoopBackOff: back-off 5m",
            "web: restarted 4×, last OOMKilled, exit 137 (SIGKILL: the container went over its \
             memory limit)",
        ]
    );
    assert_eq!(quick.log_title.as_deref(), Some("web, before its last restart"));
    let Part::There(lines) = &quick.log else { panic!("{quick:?}") };
    assert_eq!((lines.len(), lines[14].is_bad, lines[13].is_bad), (15, true, false));
    assert!(matches!(&quick.events, Part::There(it) if it.len() == 5));
}

#[test]
fn who_goes_past_asks_nothing() {
    let now = |millis| Now { since: Duration::from_millis(millis), clock: 0 };
    let place = Place::new(Kind::pods(), "Pod", Some("shop"), "web");
    let mut quick = Quick::new(place, PAUSE);
    assert!(quick.next(now(1_000)).is_none());
    assert_eq!(quick.wakes(), Some(Duration::from_millis(1_150)));
    assert!(quick.next(now(1_149)).is_none());
    assert!(quick.next(now(1_150)).is_some());
}

#[test]
fn only_the_events_of_another_kind_are_read() {
    for (kind, title) in [("secrets", "Secret"), ("configmaps", "ConfigMap")] {
        let mut quick = quick(Kind::new("", "v1", kind, true), title);
        let asked = answer(&mut quick, NOW, |_| (403, json!({ "message": "no" }).to_string()));
        assert!(asked.len() == 1 && asked[0].contains("/events?"), "{asked:?}");
        assert_eq!((&quick.reasons, &quick.log), (&Part::None, &Part::None));
        assert_eq!(quick.events, Part::Said("no".into()));
        assert_eq!(quick.wakes(), None);
    }
}

#[test]
fn a_pod_without_a_log_says_so() {
    let none = whose_log(&pod(&json!({}))).unwrap_err();
    assert_eq!(none, "No log yet: no container has started.");
    let waits = json!({ "containerStatuses": [
        { "name": "web", "state": { "waiting": { "reason": "ErrImagePull" } } }] });
    let why = whose_log(&pod(&waits)).unwrap_err();
    assert_eq!(why, "No log yet: web is waiting (ErrImagePull).");
    let runs = json!({ "containerStatuses": [
        { "name": "side", "restartCount": 1, "ready": true, "state": { "running": {} } },
        { "name": "web", "state": { "terminated": { "exitCode": 3 } } }] });
    assert_eq!(whose_log(&pod(&runs)), Ok(("web".into(), false)), "the one in trouble first");
}

#[test]
fn a_deployment_that_is_stuck_says_why() {
    let status = json!({ "conditions": [
        { "type": "Available", "status": "True" },
        { "type": "Progressing", "status": "False", "reason": "ProgressDeadlineExceeded",
            "message": "timed out" },
        { "type": "ReplicaFailure", "status": "True", "message": "x".repeat(900) }] });
    let all = reasons(&json!({ "status": status }));
    assert_eq!(all[0].words, "Progressing false (ProgressDeadlineExceeded): timed out");
    assert!(all.len() == 2 && all[1].words.chars().count() == LONG + 2);
    assert!(reasons(&json!({ "status": { "containerStatuses": 7 } })).is_empty());
}
