//! Neo4j's Server page, against what Swift's `Neo4jOps` answered
//! (`Tests/Answers/database`, `DatabaseNeo4jMonitoringAnswerTests`).

use overterm_database::monitoring::shape;
use overterm_database_http::neo4j_monitor as page;
use serde_json::{Map, Value, json};

#[test]
fn transactions() {
    let answers = overterm_answers::load("database", "monitoring-neo4j-transactions");
    answers.check(|input| {
        let records = page::records(input.as_str().unwrap().as_bytes());
        let transactions = page::transactions(&records, "ot");
        json!({
            "records": records.len(),
            "sessions": transactions.iter().map(|it| shape::session(&it.session())).collect::<Vec<_>>(),
            "locks": page::waits(&transactions).iter().map(shape::lock).collect::<Vec<_>>(),
            "running": page::running(&transactions).iter().map(shape::slow).collect::<Vec<_>>(),
        })
    });
    overterm_answers::load("database", "monitoring-neo4j-durations").check(|input| {
        let value = match input {
            Value::Object(object) => object["number"].clone(),
            other => other.clone(),
        };
        page::duration(&value).map_or(Value::Null, shape::number)
    });
    overterm_answers::load("database", "monitoring-neo4j-stops").check(|input| {
        json!(
            page::session_stops(&shape::session_from(input))
                .iter()
                .map(shape::stop)
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn store_size() {
    overterm_answers::load("database", "monitoring-neo4j-store").check(|input| {
        let rows: Vec<Map<String, Value>> = serde_json::from_str::<Value>(input.as_str().unwrap())
            .unwrap()
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|it| it.as_object().cloned())
            .collect();
        json!(page::store_size(&rows, "neo4j"))
    });
}
