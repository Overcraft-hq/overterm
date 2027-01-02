//! BigQuery's rows edited (Swift's `BigQueryDriver: DatabaseTableEditing` and
//! `BigQueryOps`): a table's declared primary key — BigQuery enforces none —
//! and each literal cast to its column's type, since BigQuery converts no
//! text on its own. A Save is one script, in a transaction, each statement
//! checked by `@@row_count`. Pure: the driver asks, these read and write.

use std::collections::{BTreeMap, BTreeSet};

use overterm_database::dialect::{CellValue, Dialect, Engine, TableName};
use overterm_database::editing::{
    EditRefusal, EditStatement, EditableResult, KeyKind, PendingEdits, TableKey, key_values,
};
use overterm_database::monitoring::ResultRow;
use overterm_database::result::QueryResult;

fn dialect() -> Dialect {
    Dialect::new(Engine::Bigquery)
}

pub const SAVE_NOTE: &str = "BigQuery: one script, in a transaction — each statement must change exactly one row (@@row_count), else none is kept. The key is declared, not enforced. Rows still in the streaming buffer can't be updated or deleted.";

/// Said when the table names no dataset and the connection has none.
pub const NO_DATASET: &str =
    "Name the table's dataset (dataset.table) — the connection has no default dataset.";

/// `` `project`.`dataset`.INFORMATION_SCHEMA ``.
pub fn information_schema(project: &str, dataset: &str) -> String {
    format!(
        "{}.{}.INFORMATION_SCHEMA",
        dialect().identifier(project),
        dialect().identifier(dataset)
    )
}

/// The table's type — a row at most; none: no such table. `table` a literal.
pub fn table_type_sql(schema: &str, table: &str) -> String {
    format!("SELECT table_type FROM {schema}.TABLES WHERE table_name = {table}")
}

/// The declared primary key's columns, in order.
pub fn key_sql(schema: &str, table: &str) -> String {
    format!(
        "SELECT k.column_name, k.ordinal_position FROM {schema}.TABLE_CONSTRAINTS c
JOIN {schema}.KEY_COLUMN_USAGE k ON k.constraint_name = c.constraint_name AND k.table_name = c.table_name
WHERE c.table_name = {table} AND c.constraint_type = 'PRIMARY KEY' ORDER BY k.ordinal_position"
    )
}

/// Each column's type, in order.
pub fn columns_sql(schema: &str, table: &str) -> String {
    format!(
        "SELECT column_name, data_type FROM {schema}.COLUMNS WHERE table_name = {table} ORDER BY ordinal_position"
    )
}

/// Types whose grid text isn't a literal a CAST reads back: nested ones
/// (shown as JSON), BYTES (shown base64), GEOGRAPHY (WKT needs its function).
pub fn is_unwritable(kind: &str) -> bool {
    let upper = kind.to_uppercase();
    ["STRUCT", "ARRAY", "JSON", "BYTES", "GEOGRAPHY", "RANGE"]
        .iter()
        .any(|it| upper.starts_with(it))
}

/// `dataset.table` as written, a backticked `` `dataset.table` `` cut in two,
/// else the connection's dataset; `None`: no dataset to name.
pub fn table(table: &TableName, default_dataset: &str) -> Option<TableName> {
    if table.schema.is_none() && table.name.contains('.') {
        let parts: Vec<&str> = table.name.split('.').filter(|it| !it.is_empty()).collect();
        if parts.len() < 2 {
            return None;
        }
        return Some(TableName {
            schema: Some(parts[parts.len() - 2].to_string()),
            name: parts[parts.len() - 1].to_string(),
        });
    }
    let dataset = table
        .schema
        .clone()
        .or_else(|| (!default_dataset.is_empty()).then(|| default_dataset.to_string()))?;
    Some(TableName { schema: Some(dataset), name: table.name.clone() })
}

/// Each column's type, and the columns in order.
pub fn types(columns: &QueryResult) -> (BTreeMap<String, String>, Vec<String>) {
    let mut types = BTreeMap::new();
    let mut order = Vec::new();
    for row in ResultRow::rows(columns) {
        let Some(name) = row.get("column_name") else { continue };
        types.insert(name.to_string(), row.get("data_type").unwrap_or_default().to_string());
        order.push(name.to_string());
    }
    (types, order)
}

/// A base table's declared key, or why its rows aren't edited.
pub fn key(
    table: &TableName,
    table_type: &str,
    constraints: &QueryResult,
    columns: &QueryResult,
) -> Result<TableKey, EditRefusal> {
    if table_type != "BASE TABLE" {
        return Err(EditRefusal::Said(format!(
            "{} is a {}: rows are edited in a table.",
            table.name,
            table_type.to_lowercase()
        )));
    }
    let key_columns: Vec<String> = ResultRow::rows(constraints)
        .into_iter()
        .filter_map(|it| it.get("column_name").map(str::to_string))
        .collect();
    if key_columns.is_empty() {
        return Err(EditRefusal::Said(format!(
            "{} declares no primary key, and BigQuery enforces none: rows are edited only where one is declared (ALTER TABLE … ADD PRIMARY KEY (…) NOT ENFORCED).",
            table.name
        )));
    }
    let read_only: BTreeSet<String> = ResultRow::rows(columns)
        .into_iter()
        .filter_map(|row| {
            let name = row.get("column_name")?;
            is_unwritable(row.get("data_type")?).then(|| name.to_string())
        })
        .collect();
    let mut key = TableKey::new(table.clone(), KeyKind::Primary, key_columns);
    key.read_only_columns = read_only;
    key.label = Some("key not enforced".into());
    key.note = Some(
        "BigQuery declares the key, doesn't enforce it: each change is checked to touch one row."
            .into(),
    );
    Ok(key)
}

/// A literal as its column takes it: `CAST('5' AS INT64)`; a STRING's as is.
pub fn value(cell: &CellValue, kind: &str) -> String {
    match cell {
        CellValue::Text(text) => cast(&dialect().literal(text), kind),
        _ => "NULL".into(),
    }
}

/// A literal cast to a type — the catalog's words only: letters, digits, (),
/// commas, spaces; anything else, or a STRING, left as it is.
pub fn cast(literal: &str, kind: &str) -> String {
    let bare = kind.trim_matches(is_blank);
    let mut chars = bare.chars();
    let words = chars.next().is_some_and(|it| it.is_ascii_alphabetic())
        && chars.all(|it| it.is_ascii_alphanumeric() || "_(), ".contains(it));
    if bare.is_empty() || bare.to_uppercase().starts_with("STRING") || !words {
        return literal.to_string();
    }
    format!("CAST({literal} AS {bare})")
}

/// A Save's statements, SQL's order — each literal cast to its column's type
/// (`EditableResult::types`); a new row sets a column at least.
pub fn statements(
    edits: &PendingEdits,
    rows: &[Vec<Option<String>>],
    result: &EditableResult,
) -> Result<Vec<EditStatement>, EditRefusal> {
    let dialect = dialect();
    let table = dialect.qualified(&result.key.table);
    let kind = |column: usize| result.types.get(column).map_or("", String::as_str);
    let where_key = |row: usize| -> Result<String, EditRefusal> {
        Ok(key_values(rows, row, result)?
            .into_iter()
            .map(|(column, at, value)| {
                format!(
                    "{} = {}",
                    dialect.identifier(column),
                    cast(&dialect.literal(value), kind(at))
                )
            })
            .collect::<Vec<_>>()
            .join(" AND "))
    };
    let mut out = Vec::new();
    for row in edits.deleted() {
        out.push(EditStatement::new(
            format!("DELETE FROM {table} WHERE {}", where_key(*row)?),
            None,
        ));
    }
    for (row, cells) in edits.updates() {
        if cells.is_empty() {
            continue;
        }
        let mut sets = Vec::new();
        for (column, cell) in cells {
            if !result.is_editable(*column) {
                return Err(EditRefusal::UnknownColumn(
                    result.columns.get(*column).cloned().unwrap_or_else(|| "?".into()),
                ));
            }
            sets.push(format!(
                "{} = {}",
                dialect.identifier(&result.columns[*column]),
                value(cell, kind(*column))
            ));
        }
        out.push(EditStatement::new(
            format!("UPDATE {table} SET {} WHERE {}", sets.join(", "), where_key(*row)?),
            None,
        ));
    }
    for values in edits.inserted() {
        let columns: Vec<usize> =
            values.keys().copied().filter(|it| result.is_editable(*it)).collect();
        if columns.is_empty() {
            return Err(EditRefusal::Said(
                "A new row needs a value in one column at least.".into(),
            ));
        }
        let names =
            columns.iter().map(|it| dialect.identifier(&result.columns[*it])).collect::<Vec<_>>();
        let literals = columns.iter().map(|it| value(&values[it], kind(*it))).collect::<Vec<_>>();
        out.push(EditStatement::new(
            format!("INSERT INTO {table} ({}) VALUES ({})", names.join(", "), literals.join(", ")),
            None,
        ));
    }
    Ok(out)
}

/// The statements in one transaction, each checked by `@@row_count`; any
/// error rolls all of it back and is raised again.
pub fn script(statements: &[EditStatement]) -> String {
    let mut lines = vec!["BEGIN".to_string(), "  BEGIN TRANSACTION;".to_string()];
    for (index, statement) in statements.iter().enumerate() {
        lines.push(format!("  {};", statement.sql));
        let message = dialect().literal(&format!(
            "Statement {} changed %d rows, not {} — the row has changed or gone since it was read, or the key isn't unique. Nothing was saved.",
            index + 1,
            statement.expected_rows
        ));
        lines.push(format!(
            "  IF @@row_count <> {} THEN RAISE USING MESSAGE = FORMAT({message}, @@row_count); END IF;",
            statement.expected_rows
        ));
    }
    lines.extend(
        [
            "  COMMIT TRANSACTION;",
            "EXCEPTION WHEN ERROR THEN",
            "  ROLLBACK TRANSACTION;",
            "  RAISE USING MESSAGE = @@error.message;",
            "END;",
        ]
        .map(String::from),
    );
    lines.join("\n")
}

/// Swift's `CharacterSet.whitespaces`: the tab and the space separators —
/// not a line's end.
fn is_blank(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}
