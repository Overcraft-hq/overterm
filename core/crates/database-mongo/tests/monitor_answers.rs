//! MongoDB's and DocumentDB's Server page, against what Swift's `MongoOps`
//! answered (`Tests/Answers/database`, `DatabaseMongoMonitoringAnswerTests`).
//! Documents come as the mongo shell writes them, read by the console's
//! parser as Swift's `MongoShellParser` reads them.

use overterm_answers::text;
use overterm_database::bson::{Document, Value};
use overterm_database::console::mongo::{Parser, SystemFresh};
use overterm_database::monitoring::{Sizes, shape};
use overterm_database_mongo::monitor;
use serde_json::json;

fn value(text: &str) -> Option<Value> {
    Parser::new(text, &mut SystemFresh).value().ok()
}

fn document(text: &str) -> Document {
    match value(text) {
        Some(Value::Document(document)) => document,
        _ => Document::default(),
    }
}

fn documents(text: &str) -> Vec<Document> {
    match value(text) {
        Some(Value::Array(items)) => items
            .into_iter()
            .filter_map(|it| match it {
                Value::Document(document) => Some(document),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    }
}

#[test]
fn overview() {
    overterm_answers::load("database", "monitoring-mongo-overview").check(|input| {
        shape::overview(&monitor::overview(
            &document(text(input, "status")),
            &document(text(input, "hello")),
            input["documentdb"].as_bool().unwrap(),
        ))
    });
}

#[test]
fn activity_locks_and_stops() {
    overterm_answers::load("database", "monitoring-mongo-activity").check(|input| {
        let found = monitor::activity(&documents(text(input, "operations")), input["own"].as_i64());
        json!(found.iter().map(shape::session).collect::<Vec<_>>())
    });
    overterm_answers::load("database", "monitoring-mongo-locks").check(|input| {
        json!(
            monitor::locks(&documents(input.as_str().unwrap()))
                .iter()
                .map(shape::lock)
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "monitoring-mongo-stops").check(|input| {
        json!(
            monitor::session_stops(&shape::session_from(input))
                .iter()
                .map(shape::stop)
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn slow_queries() {
    overterm_answers::load("database", "monitoring-mongo-profiled").check(|input| {
        json!(
            monitor::profiled(&documents(input.as_str().unwrap()))
                .iter()
                .map(shape::slow)
                .collect::<Vec<_>>()
        )
    });
    overterm_answers::load("database", "monitoring-mongo-query-stats").check(|input| {
        json!(
            monitor::query_stats(&documents(input.as_str().unwrap()))
                .iter()
                .map(shape::slow)
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn sizes_and_operation_ids() {
    overterm_answers::load("database", "monitoring-mongo-databases").check(|input| {
        shape::sizes(&Sizes {
            databases: monitor::databases(&document(input.as_str().unwrap())),
            ..Sizes::default()
        })
    });
    overterm_answers::load("database", "monitoring-mongo-collections").check(|input| {
        let list: Vec<&str> =
            input.as_array().unwrap().iter().map(|it| it.as_str().unwrap()).collect();
        let pairs: Vec<(String, Document)> =
            list.chunks(2).map(|pair| (pair[0].to_string(), document(pair[1]))).collect();
        let (tables, indexes) = monitor::collections(&pairs, "shop");
        shape::sizes(&Sizes { tables, indexes, ..Sizes::default() })
    });
    overterm_answers::load("database", "monitoring-mongo-operation-ids")
        .check(|input| json!(monitor::operation_id(input.as_str().unwrap()).shell()));
}
