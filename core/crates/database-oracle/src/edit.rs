//! Oracle's rows edited (Swift's `OracleDriver: DatabaseTableEditing` and
//! `OracleOps`): the primary key, else an enabled unique key over NOT NULL
//! columns, else — a heap table's — its ROWID; SQL's statements in Oracle's
//! quoting; the session's formats set to the grid's while a Save runs, then
//! put back. Pure: the driver asks, these read and write.

use std::collections::BTreeSet;

use overterm_database::dialect::{Dialect, Engine, TableName};
use overterm_database::driver::literal;
use overterm_database::editing::{
    self, EditRefusal, EditStatement, EditableResult, KeyKind, PendingEdits, TableKey,
};
use overterm_database::monitoring::ResultRow;
use overterm_database::result::QueryResult;

/// Oracle's own rule, said where NULL and '' are told apart elsewhere.
pub const EMPTY_IS_NULL: &str = "Oracle keeps an empty string as NULL.";

pub const ROWID_NOTE: &str = "No primary or unique NOT NULL key: rows are found by their ROWID — select it too (SELECT ROWID, t.* FROM … t). A row's ROWID holds until the table is moved, shrunk or rebuilt.";

/// What a Save's confirmation says of how its statements run together.
pub fn save_note() -> String {
    format!("{} {EMPTY_IS_NULL}", editing::SAVE_NOTE)
}

pub const CURRENT_SCHEMA_SQL: &str = "SELECT SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA') FROM dual";

/// A name as written, then as Oracle reads it unquoted.
pub fn candidates(table: &TableName, current_schema: &str) -> Vec<TableName> {
    let schema = table.schema.clone().unwrap_or_else(|| current_schema.to_string());
    let exact = TableName { schema: Some(schema.clone()), name: table.name.clone() };
    let upper = TableName { schema: Some(schema.to_uppercase()), name: table.name.to_uppercase() };
    if exact == upper { vec![exact] } else { vec![exact, upper] }
}

/// Whether the table is there, and whether it is index-organized (a heap
/// table's `iot_type` is NULL). `owner` and `table` are literals.
pub fn table_sql(owner: &str, table: &str) -> String {
    format!("SELECT iot_type FROM all_tables WHERE owner = {owner} AND table_name = {table}")
}

pub fn key_sql(owner: &str, table: &str) -> String {
    format!(
        "SELECT c.constraint_name AS \"index\", c.constraint_type AS kind, cc.column_name AS \"column\", tc.nullable
FROM all_constraints c
JOIN all_cons_columns cc ON cc.owner = c.owner AND cc.constraint_name = c.constraint_name
JOIN all_tab_columns tc ON tc.owner = c.owner AND tc.table_name = c.table_name AND tc.column_name = cc.column_name
WHERE c.owner = {owner} AND c.table_name = {table} AND c.constraint_type IN ('P', 'U') AND c.status = 'ENABLED'
ORDER BY CASE c.constraint_type WHEN 'P' THEN 0 ELSE 1 END, c.constraint_name, cc.position"
    )
}

pub fn columns_sql(owner: &str, table: &str) -> String {
    format!(
        "SELECT c.column_name AS name, c.data_type AS type, c.data_type_owner AS type_owner, c.virtual_column AS virtual,
  (SELECT i.generation_type FROM all_tab_identity_cols i
    WHERE i.owner = c.owner AND i.table_name = c.table_name AND i.column_name = c.column_name) AS generation
FROM all_tab_cols c WHERE c.owner = {owner} AND c.table_name = {table} AND c.hidden_column = 'NO'"
    )
}

/// Types whose grid text isn't their value, or that a literal can't set.
pub const UNWRITABLE: [&str; 11] = [
    "CLOB", "NCLOB", "BLOB", "BFILE", "LONG", "JSON", "VECTOR", "XMLTYPE", "ROWID", "UROWID",
    "ANYDATA",
];

pub fn key(
    table: &TableName,
    heap: bool,
    constraints: &QueryResult,
    columns: &QueryResult,
) -> Option<TableKey> {
    let mut read_only = BTreeSet::new();
    for row in ResultRow::rows(columns) {
        let Some(name) = row.get("name") else { continue };
        let kind = row.get("type").unwrap_or_default().to_uppercase();
        let object_type = !row.get("type_owner").unwrap_or_default().is_empty();
        let generated =
            row.get("virtual") == Some("YES") || row.get("generation") == Some("ALWAYS");
        let unwritable = UNWRITABLE.iter().any(|it| {
            kind == *it
                || kind.starts_with(&format!("{it} "))
                || kind.starts_with(&format!("{it}("))
        });
        if generated || object_type || unwritable {
            read_only.insert(name.to_string());
        }
    }
    struct Found {
        primary: bool,
        columns: Vec<String>,
        not_null: bool,
    }
    let mut found: Vec<(String, Found)> = Vec::new();
    for row in ResultRow::rows(constraints) {
        let (Some(index), Some(column)) = (row.get("index"), row.get("column")) else {
            continue;
        };
        let at = match found.iter().position(|(name, _)| name == index) {
            Some(at) => at,
            None => {
                found.push((
                    index.to_string(),
                    Found {
                        primary: row.get("kind") == Some("P"),
                        columns: Vec::new(),
                        not_null: true,
                    },
                ));
                found.len() - 1
            }
        };
        found[at].1.columns.push(column.to_string());
        if row.get("nullable") != Some("N") {
            found[at].1.not_null = false;
        }
    }
    if let Some((name, index)) = found.into_iter().find(|(_, it)| it.primary || it.not_null) {
        let kind = if index.primary { KeyKind::Primary } else { KeyKind::Unique(name) };
        let mut key = TableKey::new(table.clone(), kind, index.columns);
        key.read_only_columns = read_only;
        key.note = Some(EMPTY_IS_NULL.into());
        return Some(key);
    }
    if !heap {
        return None;
    }
    let mut key = TableKey::new(table.clone(), KeyKind::Rowid, vec!["rowid".into()]);
    key.read_only_columns = read_only;
    key.label = Some("by ROWID".into());
    key.note = Some(format!("{ROWID_NOTE} {EMPTY_IS_NULL}"));
    Some(key)
}

/// SQL's statements in Oracle's quoting; a new row with nothing set is
/// refused (no DEFAULT VALUES), a ROWID key said in the confirmation.
pub fn statements(
    edits: &PendingEdits,
    rows: &[Vec<Option<String>>],
    result: &EditableResult,
) -> Result<Vec<EditStatement>, EditRefusal> {
    if edits.inserted().iter().any(|values| !values.keys().any(|it| result.is_editable(*it))) {
        return Err(EditRefusal::Said(
            "A new row needs a value in one column at least: Oracle has no DEFAULT VALUES.".into(),
        ));
    }
    let mut statements = editing::statements(edits, rows, result, Dialect::new(Engine::Oracle))?;
    if result.key.kind == KeyKind::Rowid {
        for statement in &mut statements {
            if !statement.sql.starts_with("INSERT") {
                statement.note = Some(ROWID_NOTE.into());
            }
        }
    }
    Ok(statements)
}

/// The session's formats while a Save runs: the ones the grid shows dates,
/// timestamps and numbers in, so their text reads back as the same value
/// (Oracle reads a shorter date than its format).
pub const NLS_PARAMETERS: [&str; 4] = [
    "NLS_DATE_FORMAT",
    "NLS_TIMESTAMP_FORMAT",
    "NLS_TIMESTAMP_TZ_FORMAT",
    "NLS_NUMERIC_CHARACTERS",
];

pub fn nls_read_sql() -> String {
    format!(
        "SELECT parameter, value FROM nls_session_parameters WHERE parameter IN ({})",
        NLS_PARAMETERS.map(literal).join(", ")
    )
}

pub const NLS_SET_STATEMENTS: [&str; 4] = [
    "ALTER SESSION SET NLS_DATE_FORMAT = 'YYYY-MM-DD HH24:MI:SS'",
    "ALTER SESSION SET NLS_TIMESTAMP_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF'",
    "ALTER SESSION SET NLS_TIMESTAMP_TZ_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF TZR'",
    "ALTER SESSION SET NLS_NUMERIC_CHARACTERS = '.,'",
];

/// The session's own formats back, as they were read.
pub fn nls_restore_statements(saved: &[Vec<Option<String>>]) -> Vec<String> {
    saved
        .iter()
        .filter_map(|row| {
            let (Some(Some(name)), Some(Some(value))) = (row.first(), row.get(1)) else {
                return None;
            };
            NLS_PARAMETERS
                .contains(&name.as_str())
                .then(|| format!("ALTER SESSION SET {name} = {}", literal(value)))
        })
        .collect()
}
