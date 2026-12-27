//! `overterm_database::completion` and `redis` against what Swift's
//! `SQLCompletion` and Redis types answered (`Tests/Answers/database`,
//! `DatabaseCompletionAnswerTests`).

use overterm_answers::{text, texts};
use overterm_database::completion::{
    self, Candidate, CandidateKind, Catalog, CatalogColumn, CatalogTable,
};
use overterm_database::redis::{self, Value as Redis};
use overterm_database::sql;
use serde_json::{Value, json};

fn catalog(input: &Value) -> Catalog {
    let tables = input["tables"].as_object().map(|it| {
        it.iter()
            .map(|(schema, tables)| {
                let list = tables.as_array().map(|tables| {
                    tables
                        .iter()
                        .map(|table| CatalogTable {
                            schema: schema.clone(),
                            name: table["name"].as_str().unwrap_or_default().into(),
                            is_view: table["view"].as_bool().unwrap_or(false),
                            detail: None,
                        })
                        .collect()
                });
                (schema.clone(), list.unwrap_or_default())
            })
            .collect()
    });
    let columns = input["columns"].as_object().map(|it| {
        it.iter()
            .map(|(schema, columns)| {
                let list = columns.as_array().map(|columns| {
                    columns
                        .iter()
                        .map(|column| CatalogColumn {
                            table: column["table"].as_str().unwrap_or_default().into(),
                            name: column["name"].as_str().unwrap_or_default().into(),
                            kind: column["type"].as_str().unwrap_or_default().into(),
                            nullable: true,
                        })
                        .collect()
                });
                (schema.clone(), list.unwrap_or_default())
            })
            .collect()
    });
    Catalog {
        schemas: texts(input, "schemas"),
        default_schema: input["default-schema"].as_str().map(String::from),
        tables: tables.unwrap_or_default(),
        columns: columns.unwrap_or_default(),
    }
}

fn candidate(it: &Candidate) -> Value {
    json!([it.label, it.insert, it.kind.name(), it.detail])
}

#[test]
fn what_a_completion_offers() {
    overterm_answers::load("database", "completion").check(|input| {
        let catalog = catalog(&input["catalog"]);
        let statement = text(input, "statement");
        let context = sql::completion_context(text(input, "before"));
        let mut empty = catalog.clone();
        empty.columns.clear();
        let mut no_tables = catalog.clone();
        no_tables.tables.clear();
        json!({
            "candidates": completion::candidates(&context, statement, &catalog).iter().map(candidate).collect::<Vec<_>>(),
            "missing": completion::missing(&context, statement, &catalog),
            "missing-columns": completion::missing(&context, statement, &empty),
            "missing-tables": completion::missing(&context, statement, &no_tables),
        })
    });
}

#[test]
fn a_filter_of_candidates() {
    overterm_answers::load("database", "completion-filter").check(|input| {
        let candidates = texts(input, "labels")
            .into_iter()
            .map(|it| Candidate::new(it.clone(), it, CandidateKind::Table, ""))
            .collect();
        json!(
            completion::filter(candidates, text(input, "prefix"))
                .iter()
                .map(|it| it.label.clone())
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn a_redis_line() {
    let answers = overterm_answers::load("database", "redis-line");
    answers.check(|input| {
        let line = text(input, "line");
        let words = match redis::words(line) {
            Ok(words) => json!(words),
            Err(error) => json!({"error": error.to_string()}),
        };
        json!({
            "words": words,
            "verb": redis::verb(line),
            "only-reads": redis::only_reads(line),
            "danger": redis::danger(line),
            "subject": redis::subject(line),
        })
    });
    answers.survives("line", 64, |line| {
        (redis::words(line), redis::danger(line), redis::subject(line))
    });
}

#[test]
fn a_key_as_a_line_writes_it() {
    overterm_answers::load("database", "redis-quoted")
        .check(|input| json!(redis::quoted(text(input, "key"))));
}

#[test]
fn a_consoles_commands() {
    overterm_answers::load("database", "redis-statements").check(|input| {
        let text = text(input, "text");
        let length = text.encode_utf16().count();
        let range = |it: &std::ops::Range<usize>| json!([it.start, it.end - it.start]);
        json!({
            "statements": redis::statements(text).iter().map(range).collect::<Vec<_>>(),
            "at": (0..=length + 1).map(|caret| redis::statement_at(caret, text).as_ref().map_or(Value::Null, range)).collect::<Vec<_>>(),
        })
    });
}

fn bytes(input: &Value, field: &str) -> Vec<u8> {
    input[field]
        .as_array()
        .map(|it| it.iter().map(|byte| byte.as_u64().unwrap_or(0) as u8).collect())
        .unwrap_or_default()
}

fn to_json(value: &Redis) -> Value {
    match value {
        Redis::Simple(text) => json!({"simple": text}),
        Redis::Error(text) => json!({"error": text}),
        Redis::Integer(n) => json!({"integer": n}),
        Redis::Bulk(data) => json!({"bulk": data}),
        Redis::Array(items) => {
            json!({"array": items.as_ref().map(|it| it.iter().map(to_json).collect::<Vec<_>>())})
        }
    }
}

fn from_json(value: &Value) -> Redis {
    let Some((key, inner)) = value.as_object().and_then(|it| it.iter().next()) else {
        return Redis::Simple(String::new());
    };
    match key.as_str() {
        "simple" => Redis::Simple(inner.as_str().unwrap_or_default().into()),
        "error" => Redis::Error(inner.as_str().unwrap_or_default().into()),
        "integer" => Redis::Integer(inner.as_i64().unwrap_or(0)),
        "bulk" => Redis::Bulk(
            inner.as_array().map(|it| it.iter().map(|b| b.as_u64().unwrap_or(0) as u8).collect()),
        ),
        _ => Redis::Array(inner.as_array().map(|it| it.iter().map(from_json).collect())),
    }
}

#[test]
fn resp() {
    overterm_answers::load("database", "redis-resp").check(|input| {
        match redis::decode(&bytes(input, "bytes")) {
            Ok(Some((value, used))) => {
                json!({"value": to_json(&value), "used": used, "text": value.text()})
            }
            Ok(None) => Value::Null,
            Err(error) => json!({"error": error.to_string()}),
        }
    });
    overterm_answers::load("database", "redis-encode")
        .check(|input| json!(redis::encode(&texts(input, "arguments"))));
}

#[test]
fn a_replies_rows() {
    overterm_answers::load("database", "redis-result").check(|input| {
        let limit = input["limit"].as_u64().unwrap_or(1) as usize;
        match redis::result(&texts(input, "command"), &from_json(&input["reply"]), limit) {
            Ok(result) => json!({
                "columns": result.columns,
                "types": result.types,
                "rows": result.rows,
                "truncated": result.truncated,
                "message": result.message,
            }),
            Err(error) => json!({"error": error.to_string()}),
        }
    });
    overterm_answers::load("database", "redis-keyspace").check(|input| {
        json!(
            redis::keyspace(text(input, "info"))
                .iter()
                .map(|(db, keys)| json!([db, keys]))
                .collect::<Vec<_>>()
        )
    });
}

#[test]
fn redis_completion() {
    overterm_answers::load("database", "redis-completion").check(|input| {
        match redis::complete(text(input, "before"), &texts(input, "keys")) {
            Some(found) => json!({"typed": found.typed, "candidates": found.candidates.iter().map(candidate).collect::<Vec<_>>()}),
            None => Value::Null,
        }
    });
}
