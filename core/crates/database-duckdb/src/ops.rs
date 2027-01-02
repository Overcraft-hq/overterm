//! DuckDB's answers read, and the text Overterm gives it: Swift's `DuckDBOps`.
//! Pure, and built whether or not the library is linked.

use std::collections::BTreeSet;
use std::ops::Range;

use overterm_database::dialect::TableName;
use overterm_database::editing::{KeyKind, TableKey};
use overterm_database::result::QueryResult;

/// What every DuckDB here opens with: no extension fetched or loaded by itself
/// — a person's own `INSTALL`/`LOAD` still does — and a file opened read-only
/// at the engine when the connection is.
pub fn settings(read_only: bool) -> Vec<(&'static str, &'static str)> {
    let mut settings = vec![
        ("autoinstall_known_extensions", "false"),
        ("autoload_known_extensions", "false"),
        ("allow_community_extensions", "false"),
    ];
    if read_only {
        settings.push(("access_mode", "READ_ONLY"));
    }
    settings
}

/// The path that is no file: DuckDB's own word for a database in memory.
pub const MEMORY: &str = ":memory:";

const WRAPPER: &str = "SELECT CAST(COLUMNS(*) AS VARCHAR) FROM (\n";

/// One SELECT with every value cast to text, at most `limit` rows made: its
/// own text inside a subquery, a `;` at its end left out and a comment on its
/// last line kept off the closing parenthesis.
pub fn as_text(statement: &str, limit: usize) -> String {
    format!("{WRAPPER}{}\n) LIMIT {limit}", body(statement))
}

fn body(statement: &str) -> &str {
    let mut body = statement.trim();
    while let Some(rest) = body.strip_suffix(';') {
        body = rest.trim();
    }
    body
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}

/// A place in [`as_text`]'s text (UTF-16 units), in the statement it wraps;
/// `None` outside it.
pub fn unwrapped(place: Range<usize>, statement: &str) -> Option<Range<usize>> {
    let start = place.start.checked_sub(utf16(WRAPPER))?;
    let inner = body(statement);
    if start + place.len() > utf16(inner) {
        return None;
    }
    // The body is a slice of the statement: its offset there.
    let lead = utf16(&statement[..inner.as_ptr() as usize - statement.as_ptr() as usize]);
    Some(start + lead..start + lead + place.len())
}

pub fn trimmed(message: &str) -> String {
    message.trim().to_owned()
}

/// DuckDB's message — which names the program holding the file — and, when it
/// is the file's lock, what to do about it.
pub fn explain_open(message: &str) -> String {
    let text = trimmed(message);
    if text.to_lowercase().contains("different configuration") {
        return text
            + "\n\nThe file is open in Overterm already, read-only in one connection and writable in the other. Close that one, then connect again.";
    }
    if !(text.contains("Could not set lock") || text.contains("Conflicting lock")) {
        return text;
    }
    text + "\n\nDuckDB lets one program at a time open a file that can be written. Close it there, then connect again."
}

/// A type's name by its `duckdb_type` number (duckdb.h); "" for one this list
/// doesn't know.
pub fn type_name(id: i32) -> &'static str {
    match id {
        1 => "BOOLEAN",
        2 => "TINYINT",
        3 => "SMALLINT",
        4 => "INTEGER",
        5 => "BIGINT",
        6 => "UTINYINT",
        7 => "USMALLINT",
        8 => "UINTEGER",
        9 => "UBIGINT",
        10 => "FLOAT",
        11 => "DOUBLE",
        12 => "TIMESTAMP",
        13 => "DATE",
        14 => "TIME",
        15 => "INTERVAL",
        16 => "HUGEINT",
        17 => "VARCHAR",
        18 => "BLOB",
        19 => "DECIMAL",
        20 => "TIMESTAMP_S",
        21 => "TIMESTAMP_MS",
        22 => "TIMESTAMP_NS",
        23 => "ENUM",
        24 => "LIST",
        25 => "STRUCT",
        26 => "MAP",
        27 => "UUID",
        28 => "UNION",
        29 => "BIT",
        30 => "TIME WITH TIME ZONE",
        31 => "TIMESTAMP WITH TIME ZONE",
        32 => "UHUGEINT",
        33 => "ARRAY",
        35 => "BIGNUM",
        36 => "NULL",
        39 => "TIME_NS",
        40 => "GEOMETRY",
        41 => "VARIANT",
        42 => "TIMESTAMP_NS WITH TIME ZONE",
        _ => "",
    }
}

/// A column whose text isn't written back: a LIST, an ARRAY, a STRUCT, a MAP
/// or a UNION reads as `duckdb` prints it, not as a value to set.
pub fn is_nested(kind: &str) -> bool {
    let upper = kind.to_uppercase();
    upper.ends_with(']')
        || ["STRUCT", "MAP", "UNION", "LIST", "VARIANT"].iter().any(|it| upper.starts_with(it))
}

/// A result's value by its column's name.
fn cell<'a>(result: &'a QueryResult, row: &'a [Option<String>], name: &str) -> Option<&'a str> {
    let at = result.columns.iter().position(|it| it == name)?;
    row.get(at)?.as_deref()
}

/// From the table's columns (column_name, data_type, is_nullable) and its
/// keys' columns a row each (constraint_index, constraint_type,
/// constraint_name, column_name, position): the primary key, else the first
/// unique key whose columns can't be NULL; `None` without either.
pub fn key(table: TableName, columns: &QueryResult, constraints: &QueryResult) -> Option<TableKey> {
    let mut not_null = BTreeSet::new();
    let mut read_only = BTreeSet::new();
    for row in &columns.rows {
        let Some(name) = cell(columns, row, "column_name") else { continue };
        if cell(columns, row, "is_nullable") == Some("NO") {
            not_null.insert(name.to_owned());
        }
        if is_nested(cell(columns, row, "data_type").unwrap_or_default()) {
            read_only.insert(name.to_owned());
        }
    }
    struct Key {
        index: i64,
        kind: String,
        name: String,
        columns: Vec<String>,
    }
    let mut keys: Vec<Key> = Vec::new();
    for row in &constraints.rows {
        let index = cell(constraints, row, "constraint_index").and_then(|it| it.parse().ok());
        let (Some(index), Some(column)) = (index, cell(constraints, row, "column_name")) else {
            continue;
        };
        match keys.last_mut() {
            Some(last) if last.index == index => last.columns.push(column.to_owned()),
            _ => keys.push(Key {
                index,
                kind: cell(constraints, row, "constraint_type").unwrap_or_default().to_owned(),
                name: cell(constraints, row, "constraint_name").unwrap_or_default().to_owned(),
                columns: vec![column.to_owned()],
            }),
        }
    }
    let made = |kind: KeyKind, columns: &[String]| {
        let mut key = TableKey::new(table.clone(), kind, columns.to_vec());
        key.read_only_columns = read_only.clone();
        key
    };
    if let Some(primary) = keys.iter().find(|it| it.kind == "PRIMARY KEY") {
        return Some(made(KeyKind::Primary, &primary.columns));
    }
    keys.iter()
        .find(|it| it.kind == "UNIQUE" && it.columns.iter().all(|c| not_null.contains(c)))
        .map(|unique| made(KeyKind::Unique(unique.name.clone()), &unique.columns))
}

/// A Save's statement that changed other than one row: Swift's
/// `EditApplyError.wrongCount`.
pub fn wrong_count(index: usize, changed: u64, sql: &str) -> String {
    format!(
        "Statement {} changed {changed} rows, not 1 — the row has changed or gone since it was read. Nothing was saved.\n{sql}",
        index + 1
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_select_is_wrapped_as_text_without_its_semicolons() {
        assert_eq!(
            as_text("  SELECT 1 -- one\n;; ", 11),
            "SELECT CAST(COLUMNS(*) AS VARCHAR) FROM (\nSELECT 1 -- one\n) LIMIT 11"
        );
    }

    #[test]
    fn a_place_in_the_wrapper_is_moved_back_into_the_statement() {
        let statement = "\n  SELECT nope FROM t;";
        let wrapped = as_text(statement, 5);
        let at = wrapped.find("nope").unwrap();
        let place = unwrapped(at..at + 4, statement).unwrap();
        assert_eq!(&statement[place], "nope");
        // Before the statement, or past it: nowhere.
        assert_eq!(unwrapped(0..3, statement), None);
        let tail = wrapped.find(") LIMIT").unwrap();
        assert_eq!(unwrapped(tail..tail + 1, statement), None);
    }

    #[test]
    fn a_place_counts_utf16_units() {
        let statement = "SELECT 'ğü', nope";
        let wrapped = as_text(statement, 5);
        let at = utf16(&wrapped[..wrapped.find("nope").unwrap()]);
        assert_eq!(unwrapped(at..at + 4, statement), Some(13..17));
    }

    #[test]
    fn a_lock_is_explained() {
        assert!(explain_open("IO Error: Could not set lock on file").ends_with("connect again."));
        assert!(
            explain_open("Can't open with a Different Configuration")
                .contains("read-only in one connection")
        );
        assert_eq!(explain_open(" Catalog Error \n"), "Catalog Error");
    }

    #[test]
    fn settings_switch_extensions_off_and_read_only_on() {
        assert_eq!(settings(false).len(), 3);
        assert_eq!(settings(true).last(), Some(&("access_mode", "READ_ONLY")));
    }

    #[test]
    fn nested_types_are_not_written_back() {
        for kind in ["INTEGER[]", "STRUCT(a INTEGER)", "map(VARCHAR, INTEGER)", "UNION(a INT)"] {
            assert!(is_nested(kind), "{kind}");
        }
        assert!(!is_nested("VARCHAR"));
        assert_eq!(type_name(4), "INTEGER");
        assert_eq!(type_name(34), "");
    }

    fn table(columns: &[&str], rows: &[&[Option<&str>]]) -> QueryResult {
        QueryResult {
            columns: columns.iter().map(|it| it.to_string()).collect(),
            rows: rows
                .iter()
                .map(|row| row.iter().map(|it| it.map(str::to_owned)).collect())
                .collect(),
            ..QueryResult::default()
        }
    }

    #[test]
    fn the_primary_key_wins_else_a_unique_key_over_not_null_columns() {
        let columns = table(
            &["column_name", "data_type", "is_nullable"],
            &[
                &[Some("a"), Some("INTEGER"), Some("NO")],
                &[Some("b"), Some("VARCHAR"), Some("YES")],
                &[Some("c"), Some("INTEGER[]"), Some("NO")],
            ],
        );
        let names = ["constraint_index", "constraint_type", "constraint_name", "column_name"];
        let unique_b = [Some("0"), Some("UNIQUE"), Some("u_b"), Some("b")];
        let unique_ac = [Some("1"), Some("UNIQUE"), Some("u_ac"), Some("a")];
        let unique_ac2 = [Some("1"), Some("UNIQUE"), Some("u_ac"), Some("c")];
        let name = TableName { schema: Some("main".into()), name: "t".into() };
        let found =
            key(name.clone(), &columns, &table(&names, &[&unique_b, &unique_ac, &unique_ac2]))
                .unwrap();
        assert_eq!(found.kind, KeyKind::Unique("u_ac".into()));
        assert_eq!(found.columns, ["a", "c"]);
        assert!(found.read_only_columns.contains("c"));

        let primary = [Some("2"), Some("PRIMARY KEY"), Some("pk"), Some("b")];
        let found = key(name.clone(), &columns, &table(&names, &[&unique_ac, &primary])).unwrap();
        assert_eq!(found.kind, KeyKind::Primary);
        assert_eq!(found.columns, ["b"]);

        assert_eq!(key(name, &columns, &table(&names, &[&unique_b])), None);
    }
}
