//! DynamoDB's Server page read from its descriptions, against what Swift's
//! `DynamoOps` answered (`Tests/Answers/database`,
//! `DatabaseDynamoMonitoringAnswerTests`).

use overterm_answers::text;
use overterm_database::monitoring::{Sizes, shape};
use overterm_database_http::dynamo_monitor;
use serde_json::{Map, Value};

fn object(value: &Value) -> Option<Map<String, Value>> {
    let parsed: Value = serde_json::from_str(value.as_str()?).ok()?;
    parsed.as_object().cloned()
}

#[test]
fn overview() {
    overterm_answers::load("database", "monitoring-dynamo-overview").check(|input| {
        shape::overview(&dynamo_monitor::overview(
            text(input, "region"),
            text(input, "endpoint"),
            input["aws"].as_bool().unwrap(),
            input["tables"].as_u64().unwrap() as usize,
            object(&input["limits"]).as_ref(),
        ))
    });
}

#[test]
fn tables() {
    let answers = overterm_answers::load("database", "monitoring-dynamo-tables");
    answers.check(|input| {
        let (entry, indexes) = dynamo_monitor::table(
            &object(&input["description"]).unwrap_or_default(),
            object(&input["ttl"]).as_ref(),
            object(&input["backups"]).as_ref(),
        );
        shape::sizes(&Sizes { tables: vec![entry], indexes, ..Sizes::default() })
    });
    answers.survives("description", 64, |it| {
        let parsed: Value = serde_json::from_str(it).unwrap_or(Value::Null);
        dynamo_monitor::table(&parsed.as_object().cloned().unwrap_or_default(), None, None)
    });
}
