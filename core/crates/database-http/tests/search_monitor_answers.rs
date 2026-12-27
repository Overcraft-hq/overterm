//! Elasticsearch's and OpenSearch's Server page, against what Swift's
//! `SearchOps` answered (`Tests/Answers/database`,
//! `DatabaseSearchMonitoringAnswerTests`).

use overterm_answers::text;
use overterm_database::monitoring::shape;
use overterm_database_http::search_monitor as page;
use serde_json::{Map, Value, json};

fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or(Value::Null)
}

fn object(text: &str) -> Map<String, Value> {
    parsed(text).as_object().cloned().unwrap_or_default()
}

#[test]
fn words() {
    overterm_answers::load("database", "monitoring-search-task-ids")
        .check(|input| json!(page::is_task_id(input.as_str().unwrap())));
    overterm_answers::load("database", "monitoring-search-insights-off").check(|input| {
        let value = parsed(input.as_str().unwrap());
        json!(page::insights_off(Some(&value).filter(|it| !it.is_null())))
    });
    overterm_answers::load("database", "monitoring-search-cancel-failures")
        .check(|input| json!(page::cancel_failure(input.as_str().unwrap().as_bytes())));
    overterm_answers::load("database", "monitoring-search-hot-threads")
        .check(|input| json!(page::hot_threads(input.as_str().unwrap())));
    overterm_answers::load("database", "monitoring-search-slowlog-gaps").check(|input| {
        let opensearch = input["kind"] == "opensearch";
        let title = if opensearch { "OpenSearch" } else { "Elasticsearch" };
        shape::gap(&page::slowlog_gap(&object(text(input, "settings")), title, opensearch))
    });
}

#[test]
fn overview() {
    overterm_answers::load("database", "monitoring-search-overview").check(|input| {
        shape::overview(&page::overview(
            "Elasticsearch 8.15.0",
            &object(text(input, "health")),
            &object(text(input, "nodes")),
        ))
    });
}

#[test]
fn tasks_queries_sizes_and_stops() {
    overterm_answers::load("database", "monitoring-search-tasks").check(|input| {
        json!(
            page::tasks(&parsed(input.as_str().unwrap()))
                .iter()
                .map(shape::session)
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "monitoring-search-top-queries").check(|input| {
        json!(
            page::top_queries(input.as_str().unwrap().as_bytes())
                .iter()
                .map(shape::slow)
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "monitoring-search-sizes").check(|input| {
        let rows: Vec<Map<String, Value>> = parsed(input.as_str().unwrap())
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|it| it.as_object().cloned())
            .collect();
        shape::sizes(&page::sizes(&rows))
    });
    overterm_answers::load("database", "monitoring-search-stops").check(|input| {
        json!(
            page::session_stops(&shape::session_from(input))
                .iter()
                .map(shape::stop)
                .collect::<Vec<_>>()
        )
    });
}
