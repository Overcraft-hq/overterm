//! PostgreSQL's rows edited (Swift's `PostgresDriver: DatabaseTableEditing`
//! and `PostgresOps.key`): the statements that find a table's key and its
//! generated columns, and their answers read. Pure: the driver asks, these
//! read. Redshift declares primary keys but never enforces them, so its rows
//! aren't edited.

use std::collections::BTreeSet;

use overterm_database::connection::Kind;
use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::editing::{KeyKind, TableKey};
use overterm_database::monitoring::ResultRow;
use overterm_database::result::QueryResult;

/// Whether a kind's rows are edited: Redshift's "key" may find two rows.
pub fn edits_rows(kind: Kind) -> bool {
    kind == Kind::Postgres
}

/// The table as `to_regclass` takes it: its qualified name, as a literal.
pub fn regclass(table: &TableName) -> String {
    let dialect = Dialect::new(Engine::Postgres);
    dialect.literal(&dialect.qualified(table))
}

/// A table's unique indexes over plain columns, the primary key first.
pub fn key_sql(regclass: &str) -> String {
    format!(
        "SELECT n.nspname AS schema, c.relname AS name, i.indexrelid::regclass::text AS index, i.indisprimary AS is_primary,
  a.attname AS column, a.attnotnull AS not_null
FROM pg_class c JOIN pg_namespace n ON n.oid = c.relnamespace
JOIN pg_index i ON i.indrelid = c.oid
CROSS JOIN LATERAL unnest(i.indkey) WITH ORDINALITY AS k(attnum, ord)
JOIN pg_attribute a ON a.attrelid = c.oid AND a.attnum = k.attnum
WHERE c.oid = to_regclass({regclass}) AND i.indisunique AND i.indisvalid AND i.indpred IS NULL AND i.indexprs IS NULL
ORDER BY i.indisprimary DESC, i.indexrelid, k.ord"
    )
}

/// Generated columns, which can't be written (12+; an older server has none
/// and refuses the column — its answer is then ignored).
pub fn generated_sql(regclass: &str) -> String {
    format!(
        "SELECT attname FROM pg_attribute WHERE attrelid = to_regclass({regclass}) AND attnum > 0 AND NOT attisdropped AND attgenerated <> ''"
    )
}

/// The first unique index whose columns can't be NULL — the primary key when
/// there is one (its rows come first).
pub fn key(result: &QueryResult) -> Option<TableKey> {
    struct Index {
        schema: String,
        table: String,
        primary: bool,
        columns: Vec<String>,
        not_null: bool,
    }
    let mut indexes: Vec<(String, Index)> = Vec::new();
    for row in ResultRow::rows(result) {
        let (Some(index), Some(column)) = (row.get("index"), row.get("column")) else {
            continue;
        };
        let at = match indexes.iter().position(|(name, _)| name == index) {
            Some(at) => at,
            None => {
                indexes.push((
                    index.to_string(),
                    Index {
                        schema: row.get("schema").unwrap_or_default().to_string(),
                        table: row.get("name").unwrap_or_default().to_string(),
                        primary: row.bool("is_primary"),
                        columns: Vec::new(),
                        not_null: true,
                    },
                ));
                indexes.len() - 1
            }
        };
        let found = &mut indexes[at].1;
        found.columns.push(column.to_string());
        if !row.bool("not_null") {
            found.not_null = false;
        }
    }
    let (name, index) = indexes.into_iter().find(|(_, it)| it.primary || it.not_null)?;
    Some(TableKey::new(
        TableName { schema: Some(index.schema), name: index.table },
        if index.primary { KeyKind::Primary } else { KeyKind::Unique(name) },
        index.columns,
    ))
}

/// The generated columns' names, from `generated_sql`'s answer.
pub fn generated(result: &QueryResult) -> BTreeSet<String> {
    result.rows.iter().filter_map(|row| row.first().cloned().flatten()).collect()
}
