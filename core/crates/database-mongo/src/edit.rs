//! A find's documents edited (Swift's `MongoEdits`): each found again by its
//! `_id`, a cell a top-level field — `$set` to a value or null, `$unset` to
//! remove it —, a new document `insertOne`, a deleted one `deleteOne`. Each
//! statement is written as the console reads it, and that is what runs. Pure.

use overterm_database::bson::{self, Decimal128, Document, ObjectId, Value};
use overterm_database::console::mongo::{self as shell, Action, Command, Parser, SystemFresh};
use overterm_database::dialect::{CellValue, TableName};
use overterm_database::editing::{
    EditRefusal, EditStatement, EditableResult, KeyKind, PendingEdits, TableKey,
};
use overterm_database::result::QueryResult;

fn said(message: impl Into<String>) -> EditRefusal {
    EditRefusal::Said(message.into())
}

/// The documents a command found as an editable result, or why not.
pub fn editable(
    command: &Command,
    database: &str,
    result: &QueryResult,
) -> Result<EditableResult, EditRefusal> {
    let collection = match (&command.action, command.name(), &command.collection) {
        (Action::Cursor, "find", Some(collection)) => collection.clone(),
        _ => {
            return Err(said(
                "Documents are edited in a find() on one collection — not an aggregate or a command's answer.",
            ));
        }
    };
    if let Some(Value::Document(projection)) = command.body.get("projection") {
        let plain = projection.fields.iter().all(|(_, value)| {
            matches!(value, Value::Bool(_) | Value::Int32(_) | Value::Int64(_) | Value::Double(_))
        });
        if !plain {
            return Err(said(
                "A projection that computes fields isn't the documents' own: leave it out to edit them.",
            ));
        }
    }
    let Some(at) = result.columns.iter().position(|it| it == "_id") else {
        return Err(EditRefusal::KeyNotShown(vec!["_id".into()]));
    };
    if result.types.get(at).map(String::as_str) == Some("mixed") {
        return Err(said(
            "The _id values are of several types: a cell can't say which each one is.",
        ));
    }
    let key = TableKey::new(
        TableName { schema: Some(database.to_string()), name: collection },
        KeyKind::Identity("_id".into()),
        vec!["_id".into()],
    );
    Ok(EditableResult {
        key,
        columns: result.columns.clone(),
        key_indexes: vec![at],
        removes_fields: true,
        types: result.types.clone(),
    })
}

fn document(fields: Vec<(&str, Value)>) -> Value {
    Value::Document(Document::new(
        fields.into_iter().map(|(key, value)| (key.to_string(), value)).collect(),
    ))
}

/// A Save's statements: deletes, updates, inserts, each in the console's words.
pub fn statements(
    edits: &PendingEdits,
    rows: &[Vec<Option<String>>],
    result: &EditableResult,
) -> Result<Vec<EditStatement>, EditRefusal> {
    let database = result.key.table.schema.clone().unwrap_or_else(|| "test".into());
    let collection = format!(
        "db.getSiblingDB({}).getCollection({})",
        bson::quoted(&database),
        bson::quoted(&result.key.table.name)
    );
    let id_column = result.key_indexes.first().copied().unwrap_or(0);
    let kind = |column: usize| result.types.get(column).map_or("", String::as_str);
    let id = |row: usize| -> Result<Value, EditRefusal> {
        let text = rows
            .get(row)
            .and_then(|it| it.get(id_column))
            .cloned()
            .flatten()
            .ok_or(EditRefusal::TruncatedKey)?;
        value(&text, kind(id_column))
    };
    let field = |column: usize| -> Result<String, EditRefusal> {
        let name = result.columns.get(column).cloned().unwrap_or_default();
        if name.contains('.') || name.starts_with('$') {
            return Err(said(format!(
                "“{name}” has a dot or starts with $: MongoDB's $set would read it as a path or an operator."
            )));
        }
        Ok(name)
    };
    let statement = |sql: String| EditStatement::new(sql, None);
    let mut out = Vec::new();
    for row in edits.deleted() {
        let filter = document(vec![("_id", id(*row)?)]);
        out.push(statement(format!("{collection}.deleteOne({})", bson::shell(&filter))));
    }
    for (row, cells) in edits.updates() {
        if cells.is_empty() {
            continue;
        }
        let mut set = Document::default();
        let mut unset = Document::default();
        for (column, cell) in cells {
            if *column == id_column {
                return Err(said(
                    "_id can't be changed — duplicate the document with a new _id, then delete this one.",
                ));
            }
            let name = field(*column)?;
            match cell {
                CellValue::Absent => unset.set(&name, Some(Value::String(String::new()))),
                CellValue::Null => set.set(&name, Some(Value::Null)),
                CellValue::Text(text) => set.set(&name, Some(value(text, kind(*column))?)),
            }
        }
        let mut update = Document::default();
        if !set.is_empty() {
            update.set("$set", Some(Value::Document(set)));
        }
        if !unset.is_empty() {
            update.set("$unset", Some(Value::Document(unset)));
        }
        let filter = document(vec![("_id", id(*row)?)]);
        out.push(statement(format!(
            "{collection}.updateOne({}, {})",
            bson::shell(&filter),
            bson::shell(&Value::Document(update))
        )));
    }
    for values in edits.inserted() {
        let mut inserted = Document::default();
        for (column, cell) in values {
            let name = field(*column)?;
            match cell {
                CellValue::Absent => continue,
                CellValue::Null => inserted.set(&name, Some(Value::Null)),
                CellValue::Text(text) => inserted.set(&name, Some(value(text, kind(*column))?)),
            }
        }
        // _id first, as the server keeps it.
        if let Some(at) = inserted.fields.iter().position(|it| it.0 == "_id") {
            let id = inserted.fields.remove(at);
            inserted.fields.insert(0, id);
        }
        out.push(statement(format!(
            "{collection}.insertOne({})",
            bson::shell(&Value::Document(inserted))
        )));
    }
    Ok(out)
}

/// Swift's `CharacterSet.whitespaces`.
fn is_blank(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// A cell's text as a value of its column's type — a string as itself, a
/// date as its ISO time, a number as the column's kind of number —; any
/// other type, or a column of several, as the shell writes a value
/// (`{ "a": 1 }`, `ObjectId("…")`, `42`), else the text.
pub fn value(text: &str, kind: &str) -> Result<Value, EditRefusal> {
    let trimmed = text.trim_matches(is_blank);
    let typed = match kind {
        "string" => return Ok(Value::String(text.to_string())),
        "symbol" => return Ok(Value::Symbol(text.to_string())),
        "objectId" => ObjectId::from_hex(trimmed).map(Value::ObjectId),
        "date" => shell::date(trimmed).map(Value::Date),
        "int" => trimmed.parse::<i32>().ok().map(Value::Int32),
        "long" => trimmed.parse::<i64>().ok().map(Value::Int64),
        "double" => trimmed.parse::<f64>().ok().map(Value::Double),
        "decimal" => Decimal128::parse(trimmed).map(Value::Decimal128),
        "bool" => match trimmed {
            "true" => Some(Value::Bool(true)),
            "false" => Some(Value::Bool(false)),
            _ => None,
        },
        "uuid" => shell::uuid(trimmed).map(|it| Value::Binary(4, it.to_vec())),
        _ => None,
    };
    if let Some(typed) = typed {
        return Ok(typed);
    }
    // An `ObjectId()` or `new Date()` typed is made now, as the console makes it.
    let mut fresh = SystemFresh;
    let mut parser = Parser::new(text, &mut fresh);
    if let Ok(parsed) = parser.value()
        && parser.at_end()
    {
        return Ok(parsed);
    }
    if ["", "mixed", "null", "undefined"].contains(&kind) {
        return Ok(Value::String(text.to_string()));
    }
    Err(said(format!(
        "“{text}” isn't a {kind} — write it as the shell writes one: {}.",
        example(kind)
    )))
}

fn example(kind: &str) -> &'static str {
    match kind {
        "objectId" => "ObjectId(\"65f1…\") or its 24 hex digits",
        "date" => "2026-01-31T09:30:00Z",
        "int" | "long" => "42",
        "double" => "4.5",
        "bool" => "true or false",
        "object" => "{ \"a\": 1 }",
        "array" => "[1, \"two\"]",
        _ => "its shell form, or \"text\" in quotes",
    }
}

/// What a Save's confirmation says: in one transaction on a replica set or
/// mongos, one by one on a standalone server.
pub fn save_note(transactional: bool) -> &'static str {
    if transactional {
        "In one transaction: if any statement fails, or doesn't find its document, none is kept."
    } else {
        "One by one — a standalone server has no transactions: a failure stops the rest, and those before it are kept."
    }
}

/// Whether a server's writes go in a transaction: a replica set's (and
/// mongos', and DocumentDB's); a standalone server has none.
pub fn transactional(hello: Option<&Document>) -> bool {
    let Some(hello) = hello else { return false };
    matches!(hello.get("setName"), Some(Value::String(_)))
        || matches!(hello.get("msg"), Some(Value::String(it)) if it == "isdbgrid")
}

/// A write's answer: it must have found exactly its document.
pub fn check(reply: &Document, statement: &EditStatement) -> Result<(), String> {
    if let Some(Value::Array(errors)) = reply.get("writeErrors")
        && let Some(Value::Document(error)) = errors.first()
    {
        let message = match error.get("errmsg") {
            Some(Value::String(it)) => it.as_str(),
            _ => "The write failed.",
        };
        let name = match error.get("codeName") {
            Some(Value::String(it)) => Some(it.as_str()),
            _ => None,
        };
        return Err(crate::words(message, error.get("code").and_then(Value::int), name));
    }
    let n = reply.get("n").and_then(Value::int).unwrap_or(0);
    if n != statement.expected_rows as i64 {
        return Err(format!(
            "{} found {n} document{}, not {} — it may have been changed or deleted since it was read.",
            statement.sql,
            if n == 1 { "" } else { "s" },
            statement.expected_rows
        ));
    }
    Ok(())
}
