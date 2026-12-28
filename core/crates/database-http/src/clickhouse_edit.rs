//! ClickHouse's rows edited (Swift's `ClickHouseDriver: DatabaseTableEditing`
//! and `ClickHouseOps`): only in a plain MergeTree table, found by its primary
//! key — which ClickHouse doesn't keep unique, so each UPDATE and DELETE
//! counts its key's rows first. Changes are mutations (`ALTER TABLE …
//! UPDATE`, a lightweight DELETE), run one at a time, never in a transaction.
//! Pure: the driver asks, these read and write the statements.

use std::collections::{BTreeMap, BTreeSet};

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::editing::{
    EditRefusal, EditStatement, EditableResult, KeyKind, PendingEdits, TableKey, key_values,
};
use overterm_database::monitoring::ResultRow;
use overterm_database::result::QueryResult;

use crate::clickhouse_monitor::MARKER;

fn dialect() -> Dialect {
    Dialect::new(Engine::Clickhouse)
}

pub const MUTATION_NOTE: &str = "ClickHouse: each change is a mutation (ALTER TABLE … UPDATE, a lightweight DELETE) that rewrites the parts it touches. Its primary key isn't unique, so each counts the key's rows first and runs only when that is one; they run one at a time, each waited for — not in a transaction: one that fails stops the rest, and those before it stay.";

/// Engines whose rows a mutation finds by their key as a person expects: the
/// plain MergeTree. Replacing, Collapsing, Summing… merge rows on their own
/// terms.
pub const EDITABLE_ENGINES: [&str; 3] = ["MergeTree", "ReplicatedMergeTree", "SharedMergeTree"];

/// The table's engine and keys — a row at most. `table.schema` none: the
/// current database. Marked as the page's own read.
pub fn table_sql(table: &TableName) -> String {
    format!(
        "{MARKER}SELECT database, name, engine, primary_key, sorting_key, partition_key FROM system.tables WHERE database = {} AND name = {}",
        database(table),
        dialect().literal(&table.name)
    )
}

/// The table's columns: types, defaults, and which keys hold them.
pub fn columns_sql(table: &TableName) -> String {
    format!(
        "{MARKER}SELECT name, type, default_kind, is_in_sorting_key, is_in_partition_key FROM system.columns WHERE database = {} AND table = {} ORDER BY position",
        database(table),
        dialect().literal(&table.name)
    )
}

fn database(table: &TableName) -> String {
    table.schema.as_deref().map_or_else(|| "currentDatabase()".into(), |it| dialect().literal(it))
}

/// A key's columns as plain names: `id, ts` → ["id", "ts"]; `None` for an
/// expression (`toDate(ts)`), which no cell holds.
pub fn plain_columns(expression: &str) -> Option<Vec<String>> {
    let mut names = Vec::new();
    for part in expression.split(',') {
        // Swift's `split` drops empty parts.
        if part.is_empty() {
            continue;
        }
        let part = part.trim_matches(is_blank);
        let mut name = part.to_string();
        if name.starts_with('`') && name.ends_with('`') && name.chars().count() >= 2 {
            name = name[1..name.len() - 1].replace("\\`", "`");
        }
        if name.is_empty() || name.contains('(') || name.contains(' ') {
            return None;
        }
        names.push(name);
    }
    (!names.is_empty()).then_some(names)
}

/// Types whose grid text isn't a literal ClickHouse reads back as the value.
pub fn is_unwritable<'a>(kind: &'a str) -> bool {
    // Swift's `dropFirst(n).dropLast()`: the last character goes, whatever it is.
    let unwrap = |text: &'a str, prefix: &str| -> &'a str {
        text.strip_prefix(prefix)
            .map_or(text, |it| it.char_indices().last().map_or("", |(at, _)| &it[..at]))
    };
    let inner = unwrap(unwrap(kind, "LowCardinality("), "Nullable(");
    [
        "Array(",
        "Map(",
        "Tuple(",
        "Nested(",
        "Object(",
        "JSON",
        "AggregateFunction(",
        "SimpleAggregateFunction(",
        "Variant(",
        "Dynamic",
    ]
    .iter()
    .any(|it| inner.starts_with(it))
}

/// A plain MergeTree table's primary key, its columns plain names — or why
/// another table's rows aren't edited, as the edit bar says it.
pub fn key(table: &ResultRow, columns: &QueryResult) -> Result<TableKey, EditRefusal> {
    let name = table.get("name").unwrap_or_default();
    let engine = table.get("engine").unwrap_or_default();
    if !EDITABLE_ENGINES.contains(&engine) {
        let what = if engine.is_empty() { "table of no engine" } else { engine };
        return Err(EditRefusal::Said(format!(
            "{name} is a {what} table: rows are edited only in a plain MergeTree, whose mutations find them by its key."
        )));
    }
    let primary = match table.get("primary_key").unwrap_or_default() {
        "" => table.get("sorting_key").unwrap_or_default(),
        primary => primary,
    };
    if primary.is_empty() {
        return Err(EditRefusal::NoKey(name.to_string()));
    }
    let Some(key_columns) = plain_columns(primary) else {
        return Err(EditRefusal::Said(format!(
            "{name}'s primary key is an expression ({primary}): no column holds it, so a row couldn't be found again."
        )));
    };
    let mut read_only = BTreeSet::new();
    let mut fixed = BTreeSet::new();
    let mut types: BTreeMap<String, String> = BTreeMap::new();
    for row in ResultRow::rows(columns) {
        let Some(column) = row.get("name") else { continue };
        let kind = row.get("type").unwrap_or_default();
        types.insert(column.to_string(), kind.to_string());
        if ["MATERIALIZED", "ALIAS", "EPHEMERAL"]
            .contains(&row.get("default_kind").unwrap_or_default())
            || is_unwritable(kind)
        {
            read_only.insert(column.to_string());
        }
        if row.bool("is_in_sorting_key") || row.bool("is_in_partition_key") {
            fixed.insert(column.to_string());
        }
    }
    if let Some(column) = key_columns
        .iter()
        .find(|it| types.get(*it).is_some_and(|kind| kind.starts_with("Nullable(")))
    {
        return Err(EditRefusal::Said(format!(
            "{name}'s key column {column} may be NULL: a row couldn't be found again."
        )));
    }
    let mut key = TableKey::new(
        TableName { schema: table.get("database").map(str::to_string), name: name.to_string() },
        KeyKind::Primary,
        key_columns,
    );
    key.read_only_columns = read_only;
    key.fixed_columns = fixed;
    key.label = Some("mutations".into());
    key.note = Some(MUTATION_NOTE.into());
    Ok(key)
}

/// A Save's statements: deletes, updates, inserts, as SQL's are ordered — an
/// UPDATE as `ALTER TABLE … UPDATE`, never of a sorting or partition key's
/// column; a DELETE lightweight; each counted by its key first.
pub fn statements(
    edits: &PendingEdits,
    rows: &[Vec<Option<String>>],
    result: &EditableResult,
) -> Result<Vec<EditStatement>, EditRefusal> {
    let dialect = dialect();
    let table = dialect.qualified(&result.key.table);
    let where_key = |row: usize| -> Result<String, EditRefusal> {
        Ok(key_values(rows, row, result)?
            .into_iter()
            .map(|(column, _, value)| {
                format!("{} = {}", dialect.identifier(column), dialect.literal(value))
            })
            .collect::<Vec<_>>()
            .join(" AND "))
    };
    let counted = |sql: String, condition: &str| {
        EditStatement::new(sql, Some(format!("SELECT count() FROM {table} WHERE {condition}")))
    };
    let mut out = Vec::new();
    for row in edits.deleted() {
        let condition = where_key(*row)?;
        out.push(counted(format!("DELETE FROM {table} WHERE {condition}"), &condition));
    }
    for (row, cells) in edits.updates() {
        if cells.is_empty() {
            continue;
        }
        let condition = where_key(*row)?;
        let mut sets = Vec::new();
        for (column, value) in cells {
            let name = result.columns.get(*column).map_or("?", String::as_str);
            if !result.is_editable(*column) {
                return Err(EditRefusal::UnknownColumn(name.to_string()));
            }
            if !result.is_updatable(*column) {
                return Err(EditRefusal::Said(format!(
                    "“{name}” is in the table's sorting or partition key: a row's can't be changed — delete the row and add it again."
                )));
            }
            sets.push(format!("{} = {}", dialect.identifier(name), dialect.value(value)));
        }
        out.push(counted(
            format!("ALTER TABLE {table} UPDATE {} WHERE {condition}", sets.join(", ")),
            &condition,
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
        let literals = columns.iter().map(|it| dialect.value(&values[it])).collect::<Vec<_>>();
        out.push(EditStatement::new(
            format!("INSERT INTO {table} ({}) VALUES ({})", names.join(", "), literals.join(", ")),
            None,
        ));
    }
    Ok(out)
}

/// Why a Save stopped at a count: the statements before it stay applied.
pub fn stopped(index: usize, found: i64, sql: &str) -> String {
    format!(
        "Statement {}'s key finds {found} rows, not 1 — the row has changed or gone since it was read, or the key isn't unique. {}\n{sql}",
        index + 1,
        if index == 0 {
            "Nothing was changed.".to_string()
        } else {
            format!(
                "The {index} before it were applied (ClickHouse has no transaction); none after it ran."
            )
        }
    )
}

/// Why a Save stopped at a statement the server refused.
pub fn failed(index: usize, error: &str, sql: &str) -> String {
    format!(
        "Statement {} failed: {error} — {}\n{sql}",
        index + 1,
        if index == 0 {
            "nothing was changed.".to_string()
        } else {
            format!(
                "the {index} before it were applied (ClickHouse has no transaction); none after it ran."
            )
        }
    )
}

/// Swift's `CharacterSet.whitespaces`: the tab and the space separators —
/// not a line's end.
fn is_blank(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}
