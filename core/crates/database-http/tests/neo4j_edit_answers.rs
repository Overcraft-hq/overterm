//! Neo4j's nodes edited, against what Swift's `Neo4jEdits` answered
//! (`Tests/Answers/database/edit-neo4j`, `DatabaseNeo4jEditingAnswerTests`).

use std::collections::{BTreeMap, BTreeSet};

use overterm_database::dialect::{CellValue, TableName};
use overterm_database::editing::{EditableResult, KeyKind, PendingEdits, TableKey};
use overterm_database_http::neo4j_edit;
use serde_json::{Map, Value, json};

fn text(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("{value}"))
}

fn cell(value: &Value) -> CellValue {
    match value {
        Value::Null => CellValue::Null,
        Value::Object(it) if it.get("absent") == Some(&Value::Bool(true)) => CellValue::Absent,
        other => CellValue::Text(other.as_str().unwrap_or_default().to_string()),
    }
}

/// `["set", row, column, value]`, `["delete", row]`, `["add", {column: value}]`.
fn plan(operations: &Value) -> PendingEdits {
    let mut edits = PendingEdits::default();
    for operation in operations.as_array().unwrap() {
        let at = |index: usize| operation[index].as_u64().unwrap() as usize;
        match text(&operation[0]) {
            "set" => edits.set(at(1), at(2), cell(&operation[3]), None),
            "delete" => edits.delete(&[at(1)]),
            _ => {
                let values: BTreeMap<usize, CellValue> = operation[1]
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(key, value)| (key.parse().unwrap(), cell(value)))
                    .collect();
                edits.add(values);
            }
        }
    }
    edits
}

const COLUMNS: [&str; 7] = ["elementId(n)", "age", "name", "tags", "born", "score", "ok"];

fn rows() -> Vec<Vec<Option<String>>> {
    let row = |cells: &[Option<&str>]| cells.iter().map(|it| it.map(str::to_string)).collect();
    vec![
        row(&[
            Some("4:abc:1"),
            Some("41"),
            Some("Ann"),
            Some("[\"a\",\"b\"]"),
            Some("1984-01-02"),
            Some("1.5"),
            Some("true"),
        ]),
        row(&[Some("4:abc:2"), None, Some("Bo'b\\"), Some("[]"), None, Some("2"), Some("false")]),
        row(&[Some("4:abc:3"), Some("7")]),
    ]
}

fn types() -> BTreeMap<String, Vec<String>> {
    [
        ("age", "Long"),
        ("name", "String"),
        ("tags", "StringArray"),
        ("born", "Date"),
        ("score", "Double"),
        ("ok", "Boolean"),
    ]
    .into_iter()
    .map(|(name, kind)| (name.to_string(), vec![kind.to_string()]))
    .collect()
}

fn editable(database: &str) -> EditableResult {
    let mut key = TableKey::new(
        TableName { schema: Some(database.into()), name: "Per son".into() },
        KeyKind::Identity("elementId".into()),
        vec!["elementId(n)".into()],
    );
    key.read_only_columns = BTreeSet::from(["elementId(n)".to_string(), "born".to_string()]);
    EditableResult {
        key,
        columns: COLUMNS.iter().map(|it| (*it).to_string()).collect(),
        key_indexes: vec![0],
        removes_fields: false,
        types: Vec::new(),
    }
}

#[test]
fn nodes() {
    overterm_answers::load("database", "edit-neo4j").check(|input| {
        if let Some(statement) = input.get("node-query") {
            return neo4j_edit::node_query(text(statement)).map_or(Value::Null, |it| {
                json!({"variable": it.variable, "label": it.label, "database": it.database})
            });
        }
        if let Some(variable) = input.get("key-column") {
            return json!(neo4j_edit::key_column(text(variable)));
        }
        if let Some(data) = input.get("flatten") {
            let limit = input["limit"].as_u64().unwrap() as usize;
            return neo4j_edit::flatten(text(data).as_bytes(), text(&input["variable"]), limit)
                .map_or(Value::Null, |it| {
                    json!({"columns": it.columns, "types": it.types, "rows": it.rows, "truncated": it.truncated})
                });
        }
        if let Some(rows) = input.get("types") {
            let rows: Vec<Map<String, Value>> =
                rows.as_array().unwrap().iter().map(|it| it.as_object().cloned().unwrap()).collect();
            return json!(neo4j_edit::types(&rows, text(&input["label"])));
        }
        if let Some(types) = input.get("writable") {
            let types: Option<Vec<String>> = types
                .as_array()
                .map(|it| it.iter().map(|kind| text(kind).to_string()).collect());
            return json!(neo4j_edit::writable(types.as_ref()));
        }
        if let Some(data) = input.get("transaction") {
            let answer = neo4j_edit::transaction_answer(text(data).as_bytes());
            return json!({"id": answer.id, "counts": answer.counts, "error": answer.error});
        }
        if let Some(value) = input.get("string") {
            return json!(neo4j_edit::string(text(value)));
        }
        if let Some(value) = input.get("literal") {
            return match neo4j_edit::literal(text(value), text(&input["type"]), "p") {
                Ok(it) => json!(it),
                Err(refusal) => json!({"refused": refusal.message()}),
            };
        }
        let operations = &input["plan"];
        let used = input["use"].as_str();
        let result = editable(used.unwrap_or("neo4j"));
        match neo4j_edit::statements(&plan(operations), &rows(), &result, &types(), used) {
            Ok(statements) => Value::Array(
                statements
                    .iter()
                    .map(|it| {
                        json!({"sql": it.sql, "note": it.note, "expected": it.expected_rows, "count": it.count_sql})
                    })
                    .collect(),
            ),
            Err(refusal) => json!({"refused": refusal.message()}),
        }
    });
}
