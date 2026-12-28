//! SQLite's rows edited (Swift's `SQLiteDriver: DatabaseTableEditing` and
//! `SQLiteOps.key`): the statements that find a table's key — by primary
//! key, a unique NOT NULL key, else the rowid — and their answers read. Pure:
//! the driver asks, these read.

use std::collections::BTreeSet;

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::editing::{KeyKind, TableKey};
use overterm_database::monitoring::ResultRow;
use overterm_database::result::QueryResult;

fn dialect() -> Dialect {
    Dialect::new(Engine::Sqlite)
}

/// The schema a table without one is in.
pub const MAIN: &str = "main";

/// Whether the name is a table, and its `CREATE` statement — read for
/// `WITHOUT ROWID`. A row at most.
pub fn kind_sql(schema: &str, table: &str) -> String {
    format!(
        "SELECT type, sql FROM {}.sqlite_master WHERE name = {} COLLATE NOCASE",
        dialect().identifier(schema),
        dialect().literal(table)
    )
}

/// A `CREATE TABLE … WITHOUT ROWID`: no rowid to find a row by.
pub fn without_rowid(create: &str) -> bool {
    let upper = create.to_uppercase();
    let mut rest = upper.as_str();
    while let Some(at) = rest.find("WITHOUT") {
        let after = &rest[at + "WITHOUT".len()..];
        let trimmed = after.trim_start_matches(|c: char| c.is_whitespace());
        if trimmed.len() < after.len() && trimmed.starts_with("ROWID") {
            return true;
        }
        rest = after;
    }
    false
}

/// `table_xinfo`: cid, name, type, notnull, dflt_value, pk, hidden.
pub fn table_info_sql(schema: &str, table: &str) -> String {
    format!("PRAGMA {}.table_xinfo({})", dialect().identifier(schema), dialect().literal(table))
}

pub fn index_list_sql(schema: &str, table: &str) -> String {
    format!("PRAGMA {}.index_list({})", dialect().identifier(schema), dialect().literal(table))
}

pub fn index_info_sql(schema: &str, index: &str) -> String {
    format!("PRAGMA {}.index_info({})", dialect().identifier(schema), dialect().literal(index))
}

/// The unique indexes a key may be: whole (not partial), not the primary
/// key's own.
pub fn unique_indexes(list: &QueryResult) -> Vec<String> {
    ResultRow::rows(list)
        .into_iter()
        .filter(|it| it.bool("unique") && !it.bool("partial") && it.get("origin") != Some("pk"))
        .filter_map(|it| it.get("name").map(str::to_string))
        .collect()
}

/// An index's columns, from `index_info`.
pub fn index_columns(info: &QueryResult) -> Vec<String> {
    ResultRow::rows(info).into_iter().filter_map(|it| it.get("name").map(str::to_string)).collect()
}

/// From `table_xinfo` and the unique indexes (name, columns): the primary
/// key, else a unique key over NOT NULL columns, else the rowid (a WITHOUT
/// ROWID table always has a key).
pub fn key(
    table: TableName,
    info: &QueryResult,
    unique_indexes: &[(String, Vec<String>)],
    without_rowid: bool,
) -> Option<TableKey> {
    let mut read_only = BTreeSet::new();
    let mut not_null = BTreeSet::new();
    let mut primary: Vec<(i64, String)> = Vec::new();
    for row in ResultRow::rows(info) {
        let Some(name) = row.get("name") else { continue };
        // hidden 2 and 3: generated columns; a BLOB is shown as its size, not its bytes.
        if row.int("hidden").unwrap_or(0) >= 2
            || row.get("type").unwrap_or_default().to_uppercase().contains("BLOB")
        {
            read_only.insert(name.to_string());
        }
        if row.bool("notnull") {
            not_null.insert(name.to_string());
        }
        if let Some(pk) = row.int("pk").filter(|it| *it > 0) {
            primary.push((pk, name.to_string()));
        }
    }
    let with = |kind: KeyKind, columns: Vec<String>| {
        let mut key = TableKey::new(table.clone(), kind, columns);
        key.read_only_columns = read_only.clone();
        key
    };
    if !primary.is_empty() {
        primary.sort_by_key(|it| it.0);
        return Some(with(KeyKind::Primary, primary.into_iter().map(|it| it.1).collect()));
    }
    if let Some((name, columns)) = unique_indexes
        .iter()
        .find(|(_, columns)| !columns.is_empty() && columns.iter().all(|it| not_null.contains(it)))
    {
        return Some(with(KeyKind::Unique(name.clone()), columns.clone()));
    }
    (!without_rowid).then(|| with(KeyKind::Rowid, vec!["rowid".into()]))
}
