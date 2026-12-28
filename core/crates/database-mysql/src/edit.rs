//! MySQL's and MariaDB's rows edited (Swift's `MySQLDriver:
//! DatabaseTableEditing` and `MySQLOps`): the statements that find a table's
//! key and its columns' kinds, and their answers read. Pure: the driver asks,
//! these read. MySQL's UPDATE counts only the rows it changed, so each
//! statement carries a count of the rows its key finds (`EditStatement`).

use std::collections::BTreeSet;

use overterm_database::dialect::TableName;
use overterm_database::editing::{KeyKind, TableKey};
use overterm_database::monitoring::ResultRow;
use overterm_database::result::QueryResult;

/// `DATABASE()` when the table names no schema.
pub const CURRENT_SCHEMA: &str = "DATABASE()";

/// The table's unique indexes, the primary key first; `schema` and `table`
/// are literals (or `DATABASE()`).
pub fn key_sql(schema: &str, table: &str) -> String {
    format!(
        "SELECT TABLE_SCHEMA AS `schema`, TABLE_NAME AS name, INDEX_NAME AS `index`, COLUMN_NAME AS `column`, NULLABLE AS nullable,
  SUB_PART AS sub_part
FROM information_schema.STATISTICS WHERE TABLE_SCHEMA = {schema} AND TABLE_NAME = {table} AND NON_UNIQUE = 0
ORDER BY INDEX_NAME = 'PRIMARY' DESC, INDEX_NAME, SEQ_IN_INDEX"
    )
}

/// Each column's type and extra (generated or not).
pub fn column_kinds_sql(schema: &str, table: &str) -> String {
    format!(
        "SELECT COLUMN_NAME AS name, DATA_TYPE AS type, EXTRA AS extra FROM information_schema.COLUMNS WHERE TABLE_SCHEMA = {schema} AND TABLE_NAME = {table}"
    )
}

/// The primary key, else the first unique index over whole NOT NULL columns.
pub fn key(result: &QueryResult) -> Option<TableKey> {
    struct Index {
        schema: String,
        table: String,
        columns: Vec<String>,
        usable: bool,
    }
    let mut indexes: Vec<(String, Index)> = Vec::new();
    for row in ResultRow::rows(result) {
        let Some(index) = row.get("index") else { continue };
        let at = match indexes.iter().position(|(name, _)| name == index) {
            Some(at) => at,
            None => {
                indexes.push((
                    index.to_string(),
                    Index {
                        schema: row.get("schema").unwrap_or_default().to_string(),
                        table: row.get("name").unwrap_or_default().to_string(),
                        columns: Vec::new(),
                        usable: true,
                    },
                ));
                indexes.len() - 1
            }
        };
        let found = &mut indexes[at].1;
        // A functional part (no column), a prefix, or NULL allowed: no key.
        match row.get("column") {
            Some(column)
                if row.get("sub_part").is_none()
                    && row.get("nullable").map(str::to_uppercase).as_deref() != Some("YES") =>
            {
                found.columns.push(column.to_string());
            }
            _ => found.usable = false,
        }
    }
    let (name, index) = indexes.into_iter().find(|(_, it)| it.usable && !it.columns.is_empty())?;
    let kind = if name == "PRIMARY" { KeyKind::Primary } else { KeyKind::Unique(name) };
    Some(TableKey::new(
        TableName { schema: Some(index.schema), name: index.table },
        kind,
        index.columns,
    ))
}

/// Types whose grid text isn't their value.
const BINARY: [&str; 14] = [
    "blob",
    "tinyblob",
    "mediumblob",
    "longblob",
    "binary",
    "varbinary",
    "geometry",
    "point",
    "linestring",
    "polygon",
    "multipoint",
    "multilinestring",
    "multipolygon",
    "geometrycollection",
];

/// Generated columns can't be written; a binary one's text isn't its value.
pub fn read_only_columns(result: &QueryResult) -> BTreeSet<String> {
    ResultRow::rows(result)
        .into_iter()
        .filter_map(|row| {
            let name = row.get("name")?;
            let extra = row.get("extra").unwrap_or_default().to_uppercase();
            let generated = extra.contains("VIRTUAL GENERATED")
                || extra.contains("STORED GENERATED")
                || extra.contains("PERSISTENT GENERATED");
            let kind = row.get("type").unwrap_or_default().to_lowercase();
            (generated || BINARY.contains(&kind.as_str())).then(|| name.to_string())
        })
        .collect()
}
