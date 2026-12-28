//! RabbitMQ's Server page read from the management API's answers, against
//! what Swift's `RabbitOps` answered (`Tests/Answers/database`,
//! `DatabaseRabbitMonitoringAnswerTests`).

use overterm_answers::text;
use overterm_database::monitoring::shape;
use overterm_database_http::rabbit_monitor;
use serde_json::{Map, Value, json};

fn objects(text: &str) -> Vec<Map<String, Value>> {
    let value: Value = serde_json::from_str(text).unwrap_or(Value::Null);
    value.as_array().into_iter().flatten().filter_map(|it| it.as_object().cloned()).collect()
}

#[test]
fn overview() {
    overterm_answers::load("database", "monitoring-rabbit-overview").check(|input| {
        let overview: Value = serde_json::from_str(text(input, "overview")).unwrap();
        let nodes = input["nodes"].as_str().map(objects);
        shape::overview(&rabbit_monitor::overview(overview.as_object().unwrap(), nodes.as_deref()))
    });
}

#[test]
fn activity_and_stops() {
    overterm_answers::load("database", "monitoring-rabbit-activity").check(|input| {
        let sessions = rabbit_monitor::activity(
            &objects(text(input, "connections")),
            &objects(text(input, "channels")),
            input["now"].as_f64().unwrap(),
        );
        json!(sessions.iter().map(shape::session).collect::<Vec<_>>())
    });
    overterm_answers::load("database", "monitoring-rabbit-stops").check(|input| {
        let stops = rabbit_monitor::session_stops(&shape::session_from(input));
        json!(stops.iter().map(shape::stop).collect::<Vec<_>>())
    });
}

#[test]
fn sizes() {
    let answers = overterm_answers::load("database", "monitoring-rabbit-sizes");
    answers.check(|input| shape::sizes(&rabbit_monitor::sizes(&objects(text(input, "queues")))));
    answers.survives("queues", 64, |it| rabbit_monitor::sizes(&objects(it)));
}
