//! InfluxDB's Server page, against what Swift's `InfluxOps` answered
//! (`Tests/Answers/database`, `DatabaseInfluxMonitoringAnswerTests`).

use overterm_answers::text;
use overterm_database::console::influx::{self, Series};
use overterm_database::monitoring::shape;
use overterm_database_http::influx_monitor as page;
use serde_json::{Map, Value, json};

fn series(text: &str) -> Vec<Series> {
    influx::influxql(text.as_bytes()).ok().and_then(|mut it| it.pop()).unwrap_or_default()
}

#[test]
fn durations() {
    overterm_answers::load("database", "monitoring-influx-durations").check(|input| {
        page::go_duration(input.as_str().unwrap()).map_or(Value::Null, shape::number)
    });
}

#[test]
fn version_1() {
    overterm_answers::load("database", "monitoring-influx-overview1").check(|input| {
        shape::overview(&page::overview1(
            &series(text(input, "diagnostics")),
            &series(text(input, "stats")),
        ))
    });
    overterm_answers::load("database", "monitoring-influx-shards")
        .check(|input| shape::sizes(&page::shard_sizes(&series(input.as_str().unwrap()))));
    overterm_answers::load("database", "monitoring-influx-queries").check(|input| {
        json!(
            page::queries(&series(input.as_str().unwrap()))
                .iter()
                .map(shape::session)
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "monitoring-influx-stops").check(|input| {
        json!(
            page::session_stops(&shape::session_from(input))
                .iter()
                .map(shape::stop)
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn version_2() {
    let answers = overterm_answers::load("database", "monitoring-influx-metrics");
    answers.check(|input| {
        json!(page::metrics(input.as_str().unwrap())
            .iter()
            .map(|it| json!({
                "name": it.name,
                "labels": it.labels.iter().map(|(key, value)| json!([key, value])).collect::<Vec<_>>(),
                "value": shape::number(it.value),
            }))
            .collect::<Vec<_>>())
    });
    overterm_answers::load("database", "monitoring-influx-overview2").check(|input| {
        let health: Value = serde_json::from_str(text(input, "health")).unwrap();
        shape::overview(&page::overview2(
            health.as_object().unwrap(),
            &page::metrics(text(input, "metrics")),
        ))
    });
    overterm_answers::load("database", "monitoring-influx-buckets").check(|input| {
        let buckets: Vec<Map<String, Value>> =
            serde_json::from_str::<Value>(text(input, "buckets"))
                .unwrap()
                .as_array()
                .unwrap()
                .iter()
                .filter_map(|it| it.as_object().cloned())
                .collect();
        let samples = input["metrics"].as_str().map(page::metrics);
        shape::sizes(&page::bucket_sizes(&buckets, samples.as_deref()))
    });
}
