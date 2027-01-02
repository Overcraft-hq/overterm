//! A search's hits as rows edited (Swift's `SearchEdits`): each found again
//! by its `_index` and `_id` (its `_routing` where it has one), on the version
//! it was read at when the search asked for it (`seq_no_primary_term`:
//! `if_seq_no`, `if_primary_term`). A cell is a top-level field of `_source`
//! — `_update` with `doc`, or a script where a field is removed —, a new hit
//! `POST /<index>/_doc` (`_create` with an `_id`), a deleted one `DELETE`.
//! Each a request as Dev Tools writes it, and that is what runs. Pure.

use overterm_database::console::search::{self, Request};
use overterm_database::dialect::{CellValue, TableName};
use overterm_database::editing::{
    EditRefusal, EditStatement, EditableResult, KeyKind, PendingEdits, TableKey,
};
use overterm_database::result::QueryResult;
use overterm_database::users::trimmed;
use serde_json::{Map, Value, json};

/// The columns a hit's search gives besides its fields.
pub const META_COLUMNS: [&str; 6] =
    ["_index", "_id", "_score", "_seq_no", "_primary_term", "_routing"];

/// Whether a search's hits are edited, and how they are found again.
pub fn editable(request: &Request, result: &QueryResult) -> Result<EditableResult, EditRefusal> {
    if request.endpoint().as_deref() != Some("_search")
        || !["GET", "POST"].contains(&request.method.as_str())
    {
        return Err(EditRefusal::Said(
            "Documents are edited in a _search's hits — not another API's answer.".into(),
        ));
    }
    if result.columns.len() < 2 || result.columns[0] != "_index" || result.columns[1] != "_id" {
        return Err(EditRefusal::Said(
            "These rows aren't hits: an aggregation's, or the fields of a query.".into(),
        ));
    }
    if let Some(body) = &request.body
        && let Ok(Value::Object(object)) = serde_json::from_str::<Value>(body)
        && let Some(source) = object.get("_source")
        && source != &Value::Bool(true)
    {
        return Err(EditRefusal::Said(
            "A _source filter shows part of each document: leave it out to edit them.".into(),
        ));
    }
    // A new hit goes to the one index the search names, unless its own
    // _index cell says another.
    let indices = request.indices();
    let target = match indices.as_slice() {
        [only] if !only.contains('*') => only.clone(),
        _ => String::new(),
    };
    let mut key = TableKey::new(
        TableName { schema: None, name: target },
        KeyKind::Identity("_index and _id".into()),
        vec!["_index".into(), "_id".into()],
    );
    key.read_only_columns = ["_score", "_seq_no", "_primary_term", "_routing"]
        .iter()
        .map(|it| it.to_string())
        .collect();
    Ok(EditableResult {
        key,
        columns: result.columns.clone(),
        key_indexes: vec![0, 1],
        removes_fields: true,
        types: result.types.clone(),
    })
}

/// A path segment, every character but the unreserved escaped: an id may
/// hold `/`, `?` or `%` and stays one segment.
pub fn segment(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// JSON on one line, keys sorted, as `JSONSerialization` writes it.
pub fn json_text(value: &Value) -> String {
    search::compact(&value.to_string()).unwrap_or_else(|_| "null".into())
}

fn request(method: &str, path: &str, query: &[String], body: Option<Value>) -> EditStatement {
    let line = if query.is_empty() {
        format!("{method} {path}")
    } else {
        format!("{method} {path}?{}", query.join("&"))
    };
    let sql = match body {
        Some(body) => format!("{line}\n{}", json_text(&body)),
        None => line,
    };
    let mut statement = EditStatement::new(sql, None);
    statement.terminator = "\n".into();
    statement
}

/// The requests a Save runs: deletes, updates, then new documents.
pub fn statements(
    edits: &PendingEdits,
    rows: &[Vec<Option<String>>],
    result: &EditableResult,
) -> Result<Vec<EditStatement>, EditRefusal> {
    let column = |name: &str| result.columns.iter().position(|it| it == name);
    let cell = |row: usize, name: &str| -> Option<String> {
        column(name).and_then(|at| rows.get(row)?.get(at)?.clone())
    };
    let type_of = |at: usize| result.types.get(at).map_or("", String::as_str);
    // The query that finds a read hit again, on the version it was read at.
    let found = |row: usize| -> Result<(String, Vec<String>), EditRefusal> {
        let (Some(index), Some(_)) = (cell(row, "_index"), cell(row, "_id")) else {
            return Err(EditRefusal::TruncatedKey);
        };
        let mut query = Vec::new();
        if let (Some(seq), Some(term)) = (cell(row, "_seq_no"), cell(row, "_primary_term")) {
            query.push(format!("if_seq_no={seq}"));
            query.push(format!("if_primary_term={term}"));
        }
        if let Some(routing) = cell(row, "_routing") {
            query.push(format!("routing={}", segment(&routing)));
        }
        query.push("refresh=wait_for".into());
        Ok((format!("/{}", segment(&index)), query))
    };
    let field = |at: usize| -> Result<Option<String>, EditRefusal> {
        let name = result.columns.get(at).cloned().unwrap_or_default();
        if META_COLUMNS.contains(&name.as_str()) {
            return Ok(None);
        }
        if name.contains('.') {
            return Err(EditRefusal::Said(format!(
                "“{name}” has a dot: a field of an object, not one of the document's own."
            )));
        }
        Ok(Some(name))
    };
    let mut out = Vec::new();
    for row in edits.deleted() {
        let (path, query) = found(*row)?;
        let id = segment(&cell(*row, "_id").unwrap_or_default());
        out.push(request("DELETE", &format!("{path}/_doc/{id}"), &query, None));
    }
    for (row, cells) in edits.updates() {
        if cells.is_empty() {
            continue;
        }
        let mut set = Map::new();
        let mut removed: Vec<Value> = Vec::new();
        for (at, value) in cells {
            let Some(name) = field(*at)? else {
                return Err(EditRefusal::Said(format!(
                    "{} can't be changed — a document's _index and _id are its own: duplicate it with new ones, then delete it.",
                    result.columns.get(*at).cloned().unwrap_or_default()
                )));
            };
            match value {
                CellValue::Absent => removed.push(Value::String(name)),
                CellValue::Null => {
                    set.insert(name, Value::Null);
                }
                CellValue::Text(text) => {
                    set.insert(name, self::value(text, type_of(*at))?);
                }
            }
        }
        let (path, query) = found(*row)?;
        let body = if removed.is_empty() {
            json!({"doc": set})
        } else {
            json!({"script": {
                "lang": "painless",
                "source": "ctx._source.putAll(params.set); for (String f : params.unset) { ctx._source.remove(f) }",
                "params": {"set": set, "unset": removed},
            }})
        };
        let id = segment(&cell(*row, "_id").unwrap_or_default());
        out.push(request("POST", &format!("{path}/_update/{id}"), &query, Some(body)));
    }
    for values in edits.inserted() {
        let mut document = Map::new();
        let mut index = result.key.table.name.clone();
        let mut id: Option<String> = None;
        for (at, cell) in values {
            let name = result.columns.get(*at).map_or("", String::as_str);
            match (name, cell) {
                (_, CellValue::Absent) => continue,
                ("_index", CellValue::Text(text)) => index = text.clone(),
                ("_id", CellValue::Text(text)) => id = Some(text.clone()),
                ("_index" | "_id", CellValue::Null) => continue,
                (_, cell) => {
                    let Some(field) = field(*at)? else { continue };
                    let value = match cell {
                        CellValue::Text(text) => self::value(text, type_of(*at))?,
                        _ => Value::Null,
                    };
                    document.insert(field, value);
                }
            }
        }
        if index.is_empty() {
            return Err(EditRefusal::Said(
                "A new document needs its _index: the search names more than one index — set the new row's _index.".into(),
            ));
        }
        let refresh = ["refresh=wait_for".to_string()];
        let document = Some(Value::Object(document));
        match id.filter(|it| !it.is_empty()) {
            Some(id) => out.push(request(
                "PUT",
                &format!("/{}/_create/{}", segment(&index), segment(&id)),
                &refresh,
                document,
            )),
            None => {
                out.push(request("POST", &format!("/{}/_doc", segment(&index)), &refresh, document))
            }
        }
    }
    Ok(out)
}

/// A cell's text as its field's JSON type: a string as itself, a number, a
/// boolean, an object or an array as JSON; a field of several types (or none
/// yet) as JSON when it reads as JSON, else as text.
pub fn value(text: &str, kind: &str) -> Result<Value, EditRefusal> {
    let parsed = serde_json::from_str::<Value>(trimmed(text)).ok();
    match (kind, parsed) {
        ("string", _) => return Ok(Value::String(text.into())),
        ("number", Some(number @ Value::Number(_)))
        | ("boolean", Some(number @ Value::Bool(_)))
        | ("object", Some(number @ Value::Object(_)))
        | ("array", Some(number @ Value::Array(_))) => return Ok(number),
        ("number" | "boolean" | "object" | "array", _) => {}
        (_, Some(parsed)) if !parsed.is_null() => return Ok(parsed),
        _ => return Ok(Value::String(text.into())),
    }
    Err(EditRefusal::Said(format!(
        "“{text}” isn't a{} {kind} — write it as JSON.",
        if kind == "array" || kind == "object" { "n" } else { "" }
    )))
}
