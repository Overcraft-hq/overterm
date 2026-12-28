//! A find's documents edited, against what Swift's `MongoEdits` answered
//! (`Tests/Answers/database/edit-mongo-*`, `DatabaseMongoEditingAnswerTests`).

use std::collections::BTreeMap;

use overterm_database::console::mongo::{self as shell, SystemFresh};
use overterm_database::dialect::{CellValue, TableName};
use overterm_database::editing::{
    EditRefusal, EditableResult, KeyKind, PendingEdits, TableKey, shape,
};
use overterm_database::result::QueryResult;
use overterm_database_mongo::edit;
use serde_json::{Value, json};

fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|it| it.as_str().unwrap().to_string()).collect()
}

fn cell(value: &Value) -> CellValue {
    match value {
        Value::String(text) => CellValue::Text(text.clone()),
        Value::Object(_) => CellValue::Absent,
        _ => CellValue::Null,
    }
}

fn index(value: &Value) -> usize {
    value.as_u64().unwrap() as usize
}

fn edits(plan: &Value) -> PendingEdits {
    let mut edits = PendingEdits::default();
    for update in plan["updates"].as_array().into_iter().flatten() {
        edits.set(index(&update[0]), index(&update[1]), cell(&update[2]), None);
    }
    let deleted: Vec<usize> = plan["deleted"].as_array().into_iter().flatten().map(index).collect();
    edits.delete(&deleted);
    for row in plan["inserted"].as_array().into_iter().flatten() {
        let values: BTreeMap<usize, CellValue> =
            row.as_array().unwrap().iter().map(|pair| (index(&pair[0]), cell(&pair[1]))).collect();
        edits.add(values);
    }
    edits
}

fn refused(why: &EditRefusal) -> Value {
    json!({"refused": why.message()})
}

#[test]
fn editable() {
    overterm_answers::load("database", "edit-mongo-editable").check(|input| {
        let Ok(command) = shell::read(input["statement"].as_str().unwrap(), &mut SystemFresh)
        else {
            return json!({"unread": true});
        };
        let result = QueryResult {
            columns: strings(&input["columns"]),
            types: strings(&input["types"]),
            ..QueryResult::default()
        };
        let database = command.database.clone().unwrap_or_else(|| "test".into());
        match edit::editable(&command, &database, &result) {
            Ok(found) => json!({
                "key": shape::key(Some(&found.key)), "columns": found.columns,
                "key-indexes": found.key_indexes, "removes-fields": found.removes_fields,
                "types": found.types,
            }),
            Err(why) => refused(&why),
        }
    });
}

#[test]
fn statements() {
    let rows: Vec<Vec<Option<String>>> = [
        [
            Some("65f1a2b3c4d5e6f708192a3b"),
            Some("Ann"),
            Some("10"),
            Some("2026-01-31T09:30:00.000Z"),
            Some("true"),
            Some("{ \"a\": 1 }"),
        ],
        [Some("65f1a2b3c4d5e6f708192a3c"), None, Some("20"), None, Some("false"), Some("[1, 2]")],
        [None, Some("No id"), Some("30"), None, None, None],
    ]
    .iter()
    .map(|row| row.iter().map(|it| it.map(str::to_string)).collect())
    .collect();
    let one_row = vec![vec![Some("1".to_string()), Some("y".to_string())]];
    overterm_answers::load("database", "edit-mongo-statements").check(|input| {
        let columns = strings(&input["columns"]);
        let key = TableKey::new(
            TableName {
                schema: input["database"].as_str().map(str::to_string),
                name: "orders".into(),
            },
            KeyKind::Identity("_id".into()),
            vec!["_id".into()],
        );
        let result = EditableResult {
            key,
            key_indexes: vec![0],
            removes_fields: true,
            types: strings(&input["types"]),
            columns: columns.clone(),
        };
        let rows = if columns.len() == 2 { &one_row } else { &rows };
        shape::statements(&edit::statements(&edits(&input["plan"]), rows, &result))
    });
}

#[test]
fn values() {
    overterm_answers::load("database", "edit-mongo-values").check(|input| {
        match edit::value(input["value"].as_str().unwrap(), input["type"].as_str().unwrap()) {
            Ok(value) => json!({"shell": value.shell()}),
            Err(why) => refused(&why),
        }
    });
}
