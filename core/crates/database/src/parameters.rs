//! A console's `:name` placeholders (DB-G7), each written as a value in the
//! connection's own SQL — a number as it is, NULL, else a string literal — so a
//! value never ends the statement it is in. Swift's `SQLParameters`.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;

use crate::connection::Kind;
use crate::dialect::{Dialect, Engine};
use crate::sql;

/// The dialect values are written in; `None` where the console isn't SQL.
pub fn dialect(kind: Kind) -> Option<Dialect> {
    let engine = match kind {
        Kind::Postgres => Engine::Postgres,
        Kind::Redshift => Engine::Redshift,
        Kind::Mysql => Engine::Mysql,
        Kind::Mariadb => Engine::Mariadb,
        Kind::Sqlite => Engine::Sqlite,
        Kind::Oracle => Engine::Oracle,
        Kind::Clickhouse => Engine::Clickhouse,
        Kind::Bigquery => Engine::Bigquery,
        Kind::Duckdb => Engine::Duckdb,
        _ => return None,
    };
    Some(Dialect::new(engine))
}

/// The names the statements ask for, each once, in order.
pub fn names(statements: &[String], kind: Kind) -> Vec<String> {
    if dialect(kind).is_none() {
        return Vec::new();
    }
    let mut names: Vec<String> = Vec::new();
    for statement in statements {
        for placeholder in sql::placeholders(statement) {
            if !names.contains(&placeholder.name) {
                names.push(placeholder.name);
            }
        }
    }
    names
}

// ICU's `$`: the end, or before a line's end that ends the text.
static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\A-?(0|[1-9][0-9]*)(\.[0-9]+)?(?:\r\n|[\n\x0B\x0C\r\x{85}\x{2028}\x{2029}])?\z")
        .expect("a pattern")
});

/// Foundation's `whitespaces`: Unicode's spaces and the tab.
fn trim_blanks(text: &str) -> &str {
    text.trim_matches(|c| {
        matches!(
            c,
            '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
    })
}

/// A typed value as SQL: `NULL` (any case) is NULL, a plain number is a
/// number, anything else a string literal in the dialect's quoting.
pub fn value(typed: &str, dialect: Dialect) -> String {
    let text = trim_blanks(typed);
    if text.to_uppercase() == "NULL" {
        return "NULL".into();
    }
    if NUMBER.is_match(text) {
        return text.to_string();
    }
    dialect.literal(typed)
}

/// The statements with their placeholders replaced by `values`; `None` when
/// one has no value.
pub fn filled(
    statements: &[String],
    values: &HashMap<String, String>,
    kind: Kind,
) -> Option<Vec<String>> {
    let Some(dialect) = dialect(kind) else { return Some(statements.to_vec()) };
    if !names(statements, kind).iter().all(|it| values.contains_key(it)) {
        return None;
    }
    Some(
        statements
            .iter()
            .map(|statement| {
                sql::replacing_placeholders(statement, |name| {
                    values.get(name).map(|it| value(it, dialect))
                })
            })
            .collect(),
    )
}
