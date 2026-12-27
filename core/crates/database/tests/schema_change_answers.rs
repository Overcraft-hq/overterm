//! `overterm_database::sql_schema_change` against what Swift's
//! `SQLSchemaChange` answered (`Tests/Answers/database`,
//! `DatabaseSchemaChangeAnswerTests`).

use overterm_answers::{text, texts};
use overterm_database::connection::Kind;
use overterm_database::dialect::Engine;
use overterm_database::sql_schema_change::{self as change, SchemaChange, Target};
use serde_json::{Value, json};

fn engine(name: &str) -> Engine {
    Engine::ALL.into_iter().find(|it| it.name() == name).expect("an engine")
}

fn json(change: &SchemaChange) -> Value {
    let mut targets: Vec<(String, Value)> = change
        .targets
        .iter()
        .map(|target| {
            let value = match target {
                Target::Table { schema, name } => json!(["table", schema, name]),
                Target::Schema(schema) => json!(["schema", schema]),
            };
            (swift_described(&value), value)
        })
        .collect();
    targets.sort_by(|a, b| a.0.cmp(&b.0));
    json!({"everything": change.everything, "schemaList": change.schema_list, "targets": targets.into_iter().map(|it| it.1).collect::<Vec<_>>()})
}

/// How Swift's `"\(array)"` describes `["table", Optional, "x"]` — the order
/// its targets were sorted in.
fn swift_described(value: &Value) -> String {
    let parts: Vec<String> = value
        .as_array()
        .map(|it| {
            it.iter()
                .map(|part| match part {
                    Value::String(s) => format!("\"{s}\""),
                    _ => "<null>".into(),
                })
                .collect()
        })
        .unwrap_or_default();
    format!("[{}]", parts.join(", "))
}

#[test]
fn what_a_statement_changes() {
    let answers = overterm_answers::load("database", "sql-schema-changes");
    answers.check(|input| {
        let engine = engine(text(input, "engine"));
        if input.get("statements").is_some() {
            return json(&change::of_all(&texts(input, "statements"), engine));
        }
        json(&change::of(text(input, "statement"), engine))
    });
    answers.survives("statement", 64, |it| change::of(it, Engine::Postgres));
    overterm_answers::load("database", "sql-schema-change-engines").check(|input| {
        json!(Kind::from_raw(text(input, "kind")).and_then(change::engine).map(Engine::name))
    });
}
