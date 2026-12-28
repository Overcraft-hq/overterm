//! A PartiQL SELECT's items as rows edited (Swift's `DynamoEdits`): each
//! found again by its table's key; a cell set or removed by an UPDATE whose
//! condition is the key and, for a scalar, the value as it was read; a new
//! item an INSERT, a deleted one a DELETE — all in one ExecuteTransaction,
//! 100 statements at most. Binary has no PartiQL literal: read only. Pure.

use std::collections::{BTreeMap, BTreeSet};

use overterm_database::console::{dynamo, search};
use overterm_database::dialect::{CellValue, TableName};
use overterm_database::editing::{
    EditRefusal, EditStatement, EditableResult, KeyKind, PendingEdits, TableKey,
};
use overterm_database::result::QueryResult;
use overterm_database::users::trimmed;
use serde_json::{Map, Value};

/// The statements one ExecuteTransaction takes.
pub const TRANSACTION_LIMIT: usize = 100;

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

/// `FROM "orders"."byStatus"` — an index, not the table.
pub fn reads_index(statement: &str) -> bool {
    let chars: Vec<char> = statement.chars().collect();
    let skip_blank = |mut at: usize| {
        while at < chars.len() && chars[at].is_whitespace() {
            at += 1;
        }
        at
    };
    for start in 0..chars.len() {
        if start + 4 > chars.len()
            || !chars[start..start + 4].iter().collect::<String>().eq_ignore_ascii_case("FROM")
            || (start > 0 && (chars[start - 1].is_alphanumeric() || chars[start - 1] == '_'))
        {
            continue;
        }
        let mut at = start + 4;
        let blank = skip_blank(at);
        if blank == at {
            continue;
        }
        at = blank;
        // The table: quoted, `""` inside, else a bare name.
        if chars.get(at) == Some(&'"') {
            let mut end = at + 1;
            let mut inside = 0;
            loop {
                match chars.get(end) {
                    None => break,
                    Some('"') if chars.get(end + 1) == Some(&'"') => {
                        end += 2;
                        inside += 1;
                    }
                    Some('"') => break,
                    Some(_) => {
                        end += 1;
                        inside += 1;
                    }
                }
            }
            if inside == 0 || chars.get(end) != Some(&'"') {
                continue;
            }
            at = end + 1;
        } else {
            let begun = at;
            while at < chars.len() && (is_name(chars[at]) || chars[at] == '-') {
                at += 1;
            }
            if at == begun {
                continue;
            }
        }
        at = skip_blank(at);
        if chars.get(at) != Some(&'.') {
            continue;
        }
        at = skip_blank(at + 1);
        if chars.get(at).is_some_and(|it| *it == '"' || is_name(*it)) {
            return true;
        }
    }
    false
}

/// A SELECT's items against the table's description: its key shown, not
/// binary.
pub fn editable(
    table: &str,
    description: &Map<String, Value>,
    result: &QueryResult,
) -> Result<EditableResult, EditRefusal> {
    let keys = dynamo::key_names(description);
    if keys.is_empty() {
        return Err(EditRefusal::NoKey(table.into()));
    }
    let mut definitions: BTreeMap<String, String> = BTreeMap::new();
    for definition in
        description.get("AttributeDefinitions").and_then(Value::as_array).into_iter().flatten()
    {
        let (Some(name), Some(kind)) = (
            definition.get("AttributeName").and_then(Value::as_str),
            definition.get("AttributeType").and_then(Value::as_str),
        ) else {
            continue;
        };
        definitions.entry(name.into()).or_insert_with(|| kind.into());
    }
    let mut indexes = Vec::new();
    let mut missing = Vec::new();
    for key in &keys {
        match result.columns.iter().position(|it| it == key) {
            Some(at) => indexes.push(at),
            None => missing.push(key.clone()),
        }
    }
    if !missing.is_empty() {
        return Err(EditRefusal::KeyNotShown(missing));
    }
    if keys.iter().any(|it| definitions.get(it).map(String::as_str) == Some("B")) {
        return Err(EditRefusal::Said(format!(
            "{table}'s key is binary, which PartiQL can't write."
        )));
    }
    let mut types = result.types.clone();
    while types.len() < result.columns.len() {
        types.push(String::new());
    }
    for (key, at) in keys.iter().zip(&indexes) {
        if let Some(kind) = definitions.get(key) {
            types[*at] = kind.clone();
        }
    }
    let binary: BTreeSet<String> = (0..result.columns.len())
        .filter(|it| ["B", "BS"].contains(&types[*it].as_str()))
        .map(|it| result.columns[it].clone())
        .collect();
    let said = if keys.len() == 2 {
        format!("partition key {} and sort key {}", keys[0], keys[1])
    } else {
        format!("partition key {}", keys[0])
    };
    let mut key = TableKey::new(
        TableName { schema: None, name: table.into() },
        KeyKind::Identity(said),
        keys,
    );
    key.read_only_columns = binary;
    Ok(EditableResult {
        key,
        columns: result.columns.clone(),
        key_indexes: indexes,
        removes_fields: true,
        types,
    })
}

/// The statements a Save runs, deletes, updates, then inserts; refused past
/// the transaction's limit.
pub fn statements(
    edits: &PendingEdits,
    rows: &[Vec<Option<String>>],
    result: &EditableResult,
) -> Result<Vec<EditStatement>, EditRefusal> {
    let table = dynamo::quote(&result.key.table.name);
    let kind = |at: usize| result.types.get(at).map_or("", String::as_str);
    let name = |at: usize| dynamo::quote(result.columns.get(at).map_or("", String::as_str));
    let original =
        |row: usize, at: usize| rows.get(row).and_then(|it| it.get(at)).cloned().flatten();
    let where_key = |row: usize| -> Result<String, EditRefusal> {
        let parts: Result<Vec<String>, EditRefusal> = result
            .key_indexes
            .iter()
            .map(|at| {
                let text = original(row, *at).ok_or(EditRefusal::TruncatedKey)?;
                Ok(format!("{} = {}", name(*at), literal(&text, kind(*at))?))
            })
            .collect();
        Ok(parts?.join(" AND "))
    };
    let mut out = Vec::new();
    for row in edits.deleted() {
        // PartiQL checks no condition of an item that isn't there: one
        // already gone is deleted again, a no-op — the end the same.
        out.push(EditStatement::new(
            format!("DELETE FROM {table} WHERE {}", where_key(*row)?),
            None,
        ));
    }
    for (row, cells) in edits.updates() {
        if cells.is_empty() {
            continue;
        }
        let mut clauses = Vec::new();
        let mut unchanged = Vec::new();
        for (at, value) in cells {
            if result.key_indexes.contains(at) {
                return Err(EditRefusal::Said(
                    "A key can't be changed — duplicate the item with a new key, then delete this one.".into(),
                ));
            }
            match value {
                CellValue::Absent => clauses.push(format!("REMOVE {}", name(*at))),
                CellValue::Null => clauses.push(format!("SET {} = NULL", name(*at))),
                CellValue::Text(text) => {
                    clauses.push(format!("SET {} = {}", name(*at), literal(text, kind(*at))?))
                }
            }
            // Still what was read — a scalar compared; a map, list or set isn't.
            if let Some(was) = original(*row, *at)
                && ["S", "N", "BOOL"].contains(&kind(*at))
            {
                unchanged.push(format!("{} = {}", name(*at), literal(&was, kind(*at))?));
            }
        }
        let mut condition = vec![where_key(*row)?];
        condition.extend(unchanged);
        out.push(EditStatement::new(
            format!("UPDATE {table} {} WHERE {}", clauses.join(" "), condition.join(" AND ")),
            None,
        ));
    }
    for values in edits.inserted() {
        let mut fields = Vec::new();
        for (at, value) in values {
            let column = literal_string(result.columns.get(*at).map_or("", String::as_str));
            match value {
                CellValue::Absent => continue,
                CellValue::Null => fields.push(format!("{column}: NULL")),
                CellValue::Text(text) => {
                    fields.push(format!("{column}: {}", literal(text, kind(*at))?))
                }
            }
        }
        let missing: Vec<&str> = result
            .key_indexes
            .iter()
            .filter(|at| matches!(values.get(at), None | Some(CellValue::Absent | CellValue::Null)))
            .map(|at| result.columns[*at].as_str())
            .collect();
        if !missing.is_empty() {
            return Err(EditRefusal::Said(format!(
                "A new item needs its {}.",
                missing.join(" and ")
            )));
        }
        out.push(EditStatement::new(
            format!("INSERT INTO {table} VALUE {{{}}}", fields.join(", ")),
            None,
        ));
    }
    if out.len() > TRANSACTION_LIMIT {
        return Err(EditRefusal::Said(format!(
            "DynamoDB's transaction takes {TRANSACTION_LIMIT} statements at most — this Save has {}.",
            out.len()
        )));
    }
    Ok(out)
}

/// `'it''s'` — PartiQL's string.
pub fn literal_string(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}

/// `^-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?$`
fn is_number(text: &str) -> bool {
    let bytes = text.as_bytes();
    let mut at = 0;
    let digits = |at: &mut usize| {
        let start = *at;
        while *at < bytes.len() && bytes[*at].is_ascii_digit() {
            *at += 1;
        }
        *at - start
    };
    if bytes.get(at) == Some(&b'-') {
        at += 1;
    }
    match bytes.get(at) {
        Some(b'0') => at += 1,
        Some(b'1'..=b'9') => {
            digits(&mut at);
        }
        _ => return false,
    }
    if bytes.get(at) == Some(&b'.') {
        at += 1;
        if digits(&mut at) == 0 {
            return false;
        }
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        at += 1;
        if matches!(bytes.get(at), Some(b'+' | b'-')) {
            at += 1;
        }
        if digits(&mut at) == 0 {
            return false;
        }
    }
    at == bytes.len()
}

fn number_text(number: &serde_json::Number) -> String {
    search::cell(Some(&Value::Number(number.clone()))).unwrap_or_default()
}

/// A cell's text as a PartiQL value of its attribute's type.
pub fn literal(text: &str, kind: &str) -> Result<String, EditRefusal> {
    let trimmed = trimmed(text);
    let said = |words: String| Err(EditRefusal::Said(words));
    match kind {
        "S" => Ok(literal_string(text)),
        "N" => {
            if is_number(trimmed) {
                Ok(trimmed.into())
            } else {
                said(format!("“{text}” isn't a number."))
            }
        }
        "BOOL" => {
            if trimmed == "true" || trimmed == "false" {
                Ok(trimmed.into())
            } else {
                said(format!("“{text}” isn't true or false."))
            }
        }
        "SS" | "NS" => {
            let Ok(Value::Array(array)) = serde_json::from_str::<Value>(trimmed) else {
                return said("A set is a JSON array that isn't empty: [\"a\", \"b\"].".into());
            };
            if array.is_empty() {
                return said("A set is a JSON array that isn't empty: [\"a\", \"b\"].".into());
            }
            let strings = kind == "SS";
            let items: Result<Vec<String>, EditRefusal> = array
                .iter()
                .map(|item| match item {
                    Value::String(text) if strings => Ok(literal_string(text)),
                    Value::Number(number) if !strings => Ok(number_text(number)),
                    _ => Err(EditRefusal::Said(format!(
                        "A {} set holds only {}.",
                        if strings { "string" } else { "number" },
                        if strings { "strings" } else { "numbers" }
                    ))),
                })
                .collect();
            Ok(format!("<<{}>>", items?.join(", ")))
        }
        "M" | "L" => match serde_json::from_str::<Value>(trimmed) {
            Ok(parsed @ Value::Object(_)) if kind == "M" => partiql(&parsed),
            Ok(parsed @ Value::Array(_)) if kind == "L" => partiql(&parsed),
            _ => said(format!(
                "“{text}” isn't a{} — write it as JSON.",
                if kind == "M" { " map" } else { " list" }
            )),
        },
        // A new attribute, or one of several types: JSON when it reads as
        // JSON, else text.
        _ => match serde_json::from_str::<Value>(trimmed) {
            Ok(parsed) if !parsed.is_null() => partiql(&parsed),
            _ => Ok(literal_string(text)),
        },
    }
}

/// JSON as PartiQL: strings quoted, maps `{'k': v}`, lists `[v]`.
pub fn partiql(value: &Value) -> Result<String, EditRefusal> {
    Ok(match value {
        Value::Null => "NULL".into(),
        Value::String(text) => literal_string(text),
        Value::Bool(flag) => if *flag { "true" } else { "false" }.into(),
        Value::Number(number) => number_text(number),
        Value::Array(items) => {
            let items: Result<Vec<String>, EditRefusal> = items.iter().map(partiql).collect();
            format!("[{}]", items?.join(", "))
        }
        Value::Object(object) => {
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort();
            let parts: Result<Vec<String>, EditRefusal> = keys
                .into_iter()
                .map(|key| Ok(format!("{}: {}", literal_string(key), partiql(&object[key])?)))
                .collect();
            format!("{{{}}}", parts?.join(", "))
        }
    })
}
