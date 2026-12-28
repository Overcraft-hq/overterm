//! The edits and results the document kinds' shared answers write
//! (`DatabaseSearchEditingAnswerTests`, `DatabaseDynamoEditingAnswerTests`).
#![allow(dead_code)]

use std::collections::BTreeMap;

use overterm_database::dialect::CellValue;
use overterm_database::editing::{EditRefusal, EditableResult, PendingEdits, shape};
use serde_json::{Value, json};

pub fn cell(value: &Value) -> CellValue {
    match value {
        Value::String(text) => CellValue::Text(text.clone()),
        Value::Null => CellValue::Null,
        _ => CellValue::Absent,
    }
}

pub fn rows(value: &Value) -> Vec<Vec<Option<String>>> {
    value
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            row.as_array().unwrap().iter().map(|it| it.as_str().map(str::to_string)).collect()
        })
        .collect()
}

pub fn strings(value: &Value) -> Vec<String> {
    value.as_array().unwrap().iter().map(|it| it.as_str().unwrap().to_string()).collect()
}

/// `["set", row, column, value]`, `["delete", row]`, `["add", {column: value}]`.
pub fn edits(operations: &Value, rows: &[Vec<Option<String>>]) -> PendingEdits {
    let mut edits = PendingEdits::default();
    for operation in operations.as_array().unwrap() {
        let at = |i: usize| operation[i].as_u64().unwrap() as usize;
        match operation[0].as_str().unwrap() {
            "set" => {
                let (row, column) = (at(1), at(2));
                let original = rows.get(row).and_then(|it| it.get(column)).cloned().flatten();
                edits.set(row, column, cell(&operation[3]), original.as_deref());
            }
            "delete" => edits.delete(&[at(1)]),
            _ => {
                let values: BTreeMap<usize, CellValue> = operation[1]
                    .as_object()
                    .unwrap()
                    .iter()
                    .map(|(column, value)| (column.parse().unwrap(), cell(value)))
                    .collect();
                edits.add(values);
            }
        }
    }
    edits
}

pub fn editable(found: &Result<EditableResult, EditRefusal>) -> Value {
    match found {
        Ok(result) => json!({
            "key": shape::key(Some(&result.key)), "columns": result.columns,
            "key-indexes": result.key_indexes, "removes-fields": result.removes_fields,
            "types": result.types,
        }),
        Err(why) => json!({"refused": why.message()}),
    }
}
