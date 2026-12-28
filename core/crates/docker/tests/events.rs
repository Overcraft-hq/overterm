//! A container's Events tab, what it keeps of the engine's events: against
//! Swift's answers (`Tests/Answers/docker`, written by
//! `DockerEventLogAnswerTests`), and the log's own rules (Swift's
//! `DockerGapsTests`).

use std::collections::BTreeMap;

use jiff::Timestamp;
use overterm_answers::{load, text};
use overterm_docker::events::{Entry, EventLog, summary};
use overterm_docker::models::{Event, EventActor};
use serde_json::{Value, json};

fn event_of(input: &Value) -> Event {
    let attributes = input["attributes"].as_object().map(|it| {
        it.iter()
            .map(|(key, value)| (key.clone(), value.as_str().unwrap_or("").to_owned()))
            .collect::<BTreeMap<_, _>>()
    });
    Event {
        kind: input["type"].as_str().unwrap_or("container").to_owned(),
        action: text(input, "action").to_owned(),
        actor: EventActor { id: input["id"].as_str().unwrap_or("").to_owned(), attributes },
        time: input["time"].as_i64(),
        time_nano: input["timeNano"].as_i64(),
    }
}

/// Swift keeps a time as a `Date`, seconds from 2001 in a double: a
/// nanosecond's time comes back a little off. Milliseconds on both sides.
fn to_milliseconds(mut answer: Value) -> Value {
    if let Some(time) = answer.get("time").and_then(Value::as_f64) {
        answer["time"] = json!((time * 1000.0).round() / 1000.0);
    }
    answer
}

#[test]
fn entries_and_summaries() {
    let now = Timestamp::from_second(1000).unwrap();
    load("docker", "event-entry").check_normalized(to_milliseconds, |input| {
        match Entry::of(&event_of(input), 0, now) {
            None => Value::Null,
            Some(entry) => json!({
                "container": entry.container,
                "name": entry.name,
                "project": entry.project,
                "service": entry.service,
                "verb": entry.verb,
                "summary": entry.summary,
                "time": entry.time.as_nanosecond() as f64 / 1e9,
                "failed": entry.failed(),
            }),
        }
    });
    load("docker", "event-summary").check(|input| json!(summary(&event_of(input))));
}

fn event(action: &str, id: &str, attributes: &[(&str, &str)], time: i64) -> Event {
    let attributes = attributes.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned()));
    Event {
        kind: "container".into(),
        action: action.into(),
        actor: EventActor { id: id.into(), attributes: Some(attributes.collect()) },
        time: Some(time),
        time_nano: None,
    }
}

#[test]
fn the_log_keeps_containers_events_newest_first_and_bounded() {
    let now = Timestamp::from_second(5000).unwrap();
    let mut log = EventLog::new();
    let compose = [
        ("name", "web"),
        ("com.docker.compose.project", "shop"),
        ("com.docker.compose.service", "web"),
        ("SECRET_LABEL", "x"),
    ];
    assert!(log.add(&event("start", "a", &compose, 100), now));
    let died = [("exitCode", "137"), ("com.docker.compose.project", "shop")];
    log.add(&event("die", "a", &died, 101), now);
    let unhealthy = [("com.docker.compose.project", "shop")];
    log.add(&event("health_status: unhealthy", "b", &unhealthy, 102), now);
    let mut pulled = event("pull", "nginx", &[], 103);
    pulled.kind = "image".into();
    assert!(!log.add(&pulled, now), "an image's isn't kept");
    assert_eq!(log.len(), 3, "containers' alone");
    let summaries: Vec<_> = log.of_container("a").into_iter().map(|it| it.summary).collect();
    assert_eq!(summaries, ["Died — exit 137", "Started"]);
    let verbs: Vec<_> = log.of_project("shop").into_iter().map(|it| it.verb).collect();
    assert_eq!(verbs, ["health_status", "die", "start"]);
    let first = log.entries().next().unwrap();
    assert_eq!(first.service.as_deref(), Some("web"));
    assert_eq!(first.time, Timestamp::from_second(100).unwrap());
    assert!(log.of_container("a")[0].failed());
    assert!(!log.of_container("a")[1].failed());
    for index in 0..EventLog::CAPACITY + 10 {
        log.add(&event("restart", &format!("c{index}"), &[], 200), now);
    }
    assert_eq!(log.len(), EventLog::CAPACITY, "bounded");
    assert!(log.of_container("a").is_empty(), "the oldest go first");
    assert!(log.entries().last().unwrap().id > EventLog::CAPACITY as u64, "ids go on counting");
    log.clear();
    assert!(log.is_empty());
}
