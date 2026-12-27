//! DuckDB's console: SQL as `sql` reads it, with DuckDB's own reads — `FROM t`
//! first, `SUMMARIZE`, `PIVOT` — and one thing more an agent is asked about: a
//! statement that reaches outside the database. DuckDB reads any file or URL a
//! query names, so an agent's statement naming one runs only when the user
//! allows it, as a write does. Swift's `DuckText`.

use std::sync::LazyLock;

use regex::Regex;

use crate::sql;

/// DuckDB's statements that only read, beyond SQL's.
const READS: [&str; 4] = ["FROM", "SUMMARIZE", "PIVOT", "UNPIVOT"];

/// The PRAGMAs an agent runs without asking: each only says something.
const PRAGMAS: [&str; 8] = [
    "TABLE_INFO",
    "SHOW_TABLES",
    "SHOW_TABLES_EXPANDED",
    "DATABASE_LIST",
    "DATABASE_SIZE",
    "VERSION",
    "STORAGE_INFO",
    "SHOW",
];

pub fn only_reads(statement: &str) -> bool {
    sql::only_reads(statement) || READS.contains(&sql::verb(statement).as_str())
}

/// Read only, judged as SQL's are — `FROM t` as `SELECT * FROM t` — and naming
/// nothing outside the database; PRAGMA only for the ones that say what the
/// database is.
pub fn agent_reads(statement: &str) -> bool {
    if !only_reads(statement) || outside(statement).is_some() {
        return false;
    }
    let verb = sql::verb(statement);
    if verb == "PRAGMA" {
        let text = crate::units::trim_space(&sql::stripped(statement)).to_uppercase();
        let name = text.chars().skip("PRAGMA".len()).collect::<String>();
        let name = name.trim_matches(|c| c == ' ' || c == '\t');
        return sql::is_one(&sql::agent_text(statement))
            && PRAGMAS.iter().any(|it| name.starts_with(it));
    }
    if READS.contains(&verb.as_str()) {
        sql::agent_reads(&format!("SELECT * {statement}"))
    } else {
        sql::agent_reads(statement)
    }
}

pub fn subject(statement: &str) -> Option<String> {
    sql::tables(statement).into_iter().next().map(|it| it.name)
}

static FUNCTIONS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)\b(read_[a-z_]+|glob|sniff_csv|parquet_[a-z_]+|delta_scan|iceberg_[a-z_]+|query|query_table|getenv|which_secret|duckdb_secrets|json_execute_serialized_sql)[\t\n\f\r\p{Z}]*\(",
    )
    .expect("a pattern")
});

/// What a statement reaches outside the database, said; `None` when it
/// reaches nothing. It errs towards saying so: a function that reads files or
/// URLs or runs text, however its name is quoted, and any string or quoted
/// name that looks like a path, a URL or a file.
pub fn outside(statement: &str) -> Option<String> {
    let (mut visible, quoted) = scan(statement);
    // Where it isn't sure what is a string, what stands in one counts too.
    if !sql::reads_alike(statement) {
        visible.push('\n');
        visible.push_str(statement);
    }
    if let Some(found) = FUNCTIONS.find(&visible) {
        let name: String =
            found.as_str().chars().take_while(|c| c.is_alphanumeric() || *c == '_').collect();
        return Some(format!(
            "It calls {name}(), which reads outside the database or runs text as SQL."
        ));
    }
    quoted
        .into_iter()
        .find(|it| looks_like_a_place(it))
        .map(|text| format!("It names “{text}”, which DuckDB reads as a file or a URL."))
}

/// Foundation's `pathExtension`: after the last component's last dot, none
/// for a name that only starts with one.
fn path_extension(text: &str) -> &str {
    let last = text.rsplit('/').next().unwrap_or(text);
    match last.rfind('.') {
        Some(0) | None => "",
        Some(at) => &last[at + 1..],
    }
}

/// A string's or a quoted name's text that is a path, a URL or a file by its
/// extension.
fn looks_like_a_place(text: &str) -> bool {
    if text.contains('/') || text.contains('\\') || text.starts_with('~') || text.contains("://") {
        return true;
    }
    const EXTENSIONS: [&str; 16] = [
        "csv", "tsv", "txt", "parquet", "json", "jsonl", "ndjson", "gz", "zst", "xlsx", "db",
        "duckdb", "sqlite", "arrow", "avro", "orc",
    ];
    EXTENSIONS.contains(&path_extension(text).to_lowercase().as_str())
}

/// The statement as DuckDB reads its names — comments out, strings blanked, a
/// quoted name's quotes taken off — and every string's and quoted name's text.
fn scan(statement: &str) -> (String, Vec<String>) {
    let chars: Vec<char> = statement.chars().collect();
    let mut visible = String::new();
    let mut quoted = Vec::new();
    let starts = |text: &[char], at: usize| {
        at + text.len() <= chars.len() && chars[at..at + text.len()] == *text
    };
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if starts(&['-', '-'], i) {
            while i < chars.len() && chars[i] != '\n' && chars[i] != '\r' {
                i += 1;
            }
            continue;
        }
        if starts(&['/', '*'], i) {
            i += 2;
            while i < chars.len() && !starts(&['*', '/'], i) {
                i += 1;
            }
            i += 2;
            visible.push(' ');
            continue;
        }
        if c == '$'
            && let Some(tag) = dollar_tag(&chars, i)
        {
            let body = i + tag.len();
            let mut end = body;
            while end < chars.len() && !starts(&tag, end) {
                end += 1;
            }
            quoted.push(chars[body..end.min(chars.len())].iter().collect());
            visible.push_str(" '' ");
            i = (end + tag.len()).min(chars.len());
            continue;
        }
        if c == '\'' || c == '"' {
            let mut text = String::new();
            i += 1;
            while i < chars.len() {
                if chars[i] == c {
                    if i + 1 < chars.len() && chars[i + 1] == c {
                        text.push(c);
                        i += 2;
                        continue;
                    }
                    break;
                }
                text.push(chars[i]);
                i += 1;
            }
            i += 1;
            if c == '\'' {
                visible.push_str(" '' ");
            } else {
                visible.push_str(&text);
            }
            quoted.push(text);
            continue;
        }
        visible.push(c);
        i += 1;
    }
    (visible, quoted)
}

/// `$$` or `$tag$` starting at `i`; `None` for a `$` that opens no string.
fn dollar_tag(chars: &[char], i: usize) -> Option<Vec<char>> {
    let mut j = i + 1;
    while j < chars.len()
        && (chars[j].is_alphabetic() || chars[j] == '_' || (j > i + 1 && chars[j].is_ascii_digit()))
    {
        j += 1;
    }
    (j < chars.len() && chars[j] == '$').then(|| chars[i..=j].to_vec())
}
