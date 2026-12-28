use serde_json::json;

use super::*;

fn now(ms: u64) -> Now {
    Now { since: Duration::from_millis(ms), clock: 0 }
}

fn pod(state: Value) -> Value {
    json!({ "kind": "Pod", "metadata": { "name": "web-1", "namespace": "shop" },
        "spec": { "containers": [{ "name": "app" }, { "name": "side" }] },
        "status": { "phase": "Running", "containerStatuses": [
            { "name": "app", "restartCount": 1, "state": state }] } })
}

fn log() -> Log {
    let mut log = Log::new("shop", "web-1");
    log.pod(&pod(json!({ "running": {} })));
    log.show(true);
    assert!(matches!(log.next(now(0)), Some(Wants::CloseAll)));
    log
}

fn asked(wants: Option<Wants>) -> (Job, String) {
    match wants {
        Some(Wants::Ask(job, ask, _)) => (job, ask.path),
        other => panic!("{other:?}"),
    }
}

fn messages(feed: &Feed) -> Vec<&str> {
    feed.feed.lines().iter().map(|it| &*it.message).collect()
}

const LOG: &str = "/api/v1/namespaces/shop/pods/web-1/log?container=app";

#[test]
fn a_log_goes_on_from_its_last_second_and_says_nothing_twice() {
    let mut log = log();
    let (job, path) = asked(log.next(now(0)));
    assert_eq!(path, format!("{LOG}&follow=true&tailLines=500&timestamps=true"));
    log.heard(&job, Heard::Began, now(1));
    log.heard(&job, Heard::Bytes(b"2026-01-01T00:00:01.5Z one\n2026-01-01T00:00:0"), now(2));
    log.heard(&job, Heard::Bytes(b"1.7Z two\rsame line\n2026-01-01T00:00:03Z cut"), now(200));
    assert_eq!(messages(&log.feed), ["one", "two\rsame line"]);
    log.heard(&job, Heard::Broke("reset"), now(300));
    assert_eq!(log.reading(), Reading::Resuming);
    assert!(log.next(now(301)).is_none());
    assert_eq!(log.wakes(), Some(Duration::from_millis(600)));
    let (job, path) = asked(log.next(now(600)));
    assert_eq!(
        (&job, &*path),
        (
            &Job::Pod(Key { pod: "web-1".into(), container: "app".into() }),
            "/api/v1/namespaces/shop/pods/web-1"
        )
    );
    let body = pod(json!({ "running": {} })).to_string();
    log.heard(
        &job,
        Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() },
        now(601),
    );
    let (job, path) = asked(log.next(now(601)));
    let time = "sinceTime=2026-01-01T00%3A00%3A01Z";
    assert_eq!(path, format!("{LOG}&follow=true&{time}&tailLines=5000&timestamps=true"));
    let again = b"2026-01-01T00:00:01.5Z one\n2026-01-01T00:00:01.7Z two\rsame line\n\
        2026-01-01T00:00:03Z cut no more\n";
    log.heard(&job, Heard::Bytes(again), now(900));
    assert_eq!(messages(&log.feed), ["one", "two\rsame line", "cut no more"]);
}

#[test]
fn a_container_that_is_over_ends_its_log() {
    for (state, reading) in [
        (
            json!({ "waiting": { "reason": "CrashLoopBackOff" } }),
            Reading::Waiting("Waiting for the container to start again (CrashLoopBackOff)…".into()),
        ),
        (
            json!({ "terminated": { "reason": "Error", "exitCode": 1 } }),
            Reading::Waiting(
                "The container ended (Error, exit 1): waiting for it to start again…".into(),
            ),
        ),
    ] {
        let mut log = log();
        let (job, _) = asked(log.next(now(0)));
        log.heard(&job, Heard::Ended, now(10_000));
        let (job, _) = asked(log.next(now(11_000)));
        let body = pod(state).to_string();
        log.heard(
            &job,
            Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() },
            now(11_001),
        );
        assert_eq!(log.reading(), reading);
        assert!(log.wakes().is_some());
        let (job, _) = asked(log.next(now(20_000)));
        log.heard(&job, Heard::Answer { code: 404, retry_after: None, body: b"" }, now(20_001));
        assert_eq!(
            log.reading(),
            Reading::Ended(Some("The pod is gone: its log ends here.".into()))
        );
        assert_eq!(log.wakes(), None);
    }
}

#[test]
fn hidden_it_reads_nothing_and_shown_again_goes_on() {
    let mut log = log();
    let (job, _) = asked(log.next(now(0)));
    log.heard(&job, Heard::Bytes(b"2026-01-01T00:00:01Z one\n"), now(1));
    log.show(false);
    assert!(matches!(log.next(now(2)), Some(Wants::CloseAll)));
    assert!(log.next(now(9_000)).is_none() && log.wakes().is_none());
    // What was on its way is of no use.
    log.heard(&job, Heard::Bytes(b"2026-01-01T00:00:02Z two\n"), now(9_001));
    assert_eq!(messages(&log.feed), ["one"]);
    log.show(true);
    assert!(asked(log.next(now(9_002))).1.contains("sinceTime="));
}

#[test]
fn the_last_instances_log_is_read_once() {
    let mut log = log();
    log.pick("side", true);
    assert!(!log.is_previous, "it has none before this");
    log.pick("app", true);
    assert!(matches!(log.next(now(0)), Some(Wants::CloseAll)));
    let (job, path) = asked(log.next(now(0)));
    assert_eq!(path, format!("{LOG}&previous=true&tailLines=500&timestamps=true"));
    log.heard(&job, Heard::Bytes(b"2026-01-01T00:00:01Z last words"), now(1));
    log.heard(&job, Heard::Ended, now(2));
    assert_eq!((log.reading(), messages(&log.feed)), (Reading::Ended(None), vec!["last words"]));
}

#[test]
fn older_lines_are_put_before_the_first() {
    let mut log = log();
    let (job, _) = asked(log.next(now(0)));
    log.heard(&job, Heard::Bytes(b"2026-01-01T00:00:03Z x\n2026-01-01T00:00:04Z y\n"), now(1));
    log.older();
    log.older();
    let (job, path) = asked(log.next(now(2)));
    assert!(path.contains("tailLines=1000") && !path.contains("follow"));
    assert!(log.next(now(2)).is_none());
    let body = b"2026-01-01T00:00:01Z x\n2026-01-01T00:00:03Z x\n2026-01-01T00:00:04Z y\n";
    log.heard(&job, Heard::Answer { code: 200, retry_after: None, body }, now(3));
    assert_eq!(messages(&log.feed), ["x", "x", "y"]);
    assert!(log.is_start && !log.is_loading);
}

#[test]
fn many_pods_are_merged_and_no_more_than_so_many() {
    let mut merged = Merged::new("shop", 3);
    merged.pods(["web-1".into(), "web-2".into()]);
    assert!(merged.next(now(0)).is_none());
    merged.show(true);
    let (one, two) = (asked(merged.next(now(0))).0, asked(merged.next(now(0))).0);
    let body = pod(json!({ "running": {} })).to_string();
    for job in [&one, &two] {
        merged.heard(
            job,
            Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() },
            now(1),
        );
    }
    let jobs: Vec<_> = (0..3).map(|_| asked(merged.next(now(2))).0).collect();
    assert!(merged.next(now(2)).is_none());
    assert!(merged.summary().starts_with("3 containers of 2 pods followed · 1 more left out · at"));
    merged.heard(&jobs[0], Heard::Bytes(b"2026-01-01T00:00:02Z b\n"), now(3));
    merged.heard(&jobs[2], Heard::Bytes(b"2026-01-01T00:00:01Z a\n"), now(4));
    assert!(merged.next(now(200)).is_none());
    let lines: Vec<_> = merged
        .feed
        .feed
        .lines()
        .iter()
        .map(|it| (it.source.as_deref().unwrap(), &*it.message))
        .collect();
    assert_eq!(lines, [("web-2/app", "a"), ("web-1/app", "b")]);
    // One that is over makes room.
    merged.heard(&jobs[0], Heard::Answer { code: 403, retry_after: None, body: b"no" }, now(201));
    assert_eq!(
        asked(merged.next(now(202))).0,
        Job::Follow(Key { pod: "web-2".into(), container: "side".into() })
    );
    assert!(merged.summary().contains("1 ended"));
}
