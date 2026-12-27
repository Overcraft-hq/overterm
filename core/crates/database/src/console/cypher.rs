//! Neo4j's console: Cypher, statements ended by a `;` (outside strings,
//! backtick names and comments) or a blank line; `:use db` says the database
//! the rest runs in. And the HTTP APIs' answers as rows. Swift's `CypherText`
//! and `Neo4jParse`.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};

use crate::completion::CatalogTable;
use crate::result::{DatabaseError, QueryResult};
use crate::{json, units};

/// ICU's `\s`, as Foundation's regular expressions have it.
const SPACE: &str = r"[\t\n\f\r\p{Z}]";

fn trimmed(units: &[u16], range: Range<usize>) -> Range<usize> {
    let (mut start, mut end) = (range.start, range.end);
    while start < end && units::is_space(units[start]) {
        start += 1;
    }
    while end > start && units::is_space(units[end - 1]) {
        end -= 1;
    }
    start..end
}

/// Past the quote that closes the one at `i`.
fn skip_quoted(units: &[u16], i: usize) -> usize {
    let quote = units[i];
    let mut j = i + 1;
    while j < units.len() {
        let c = units[j];
        if c == 0x5C && quote != 0x60 {
            j += 2;
        } else if c != quote {
            j += 1;
        } else if quote == 0x60 && j + 1 < units.len() && units[j + 1] == quote {
            // A doubled backtick is one inside a name.
            j += 2;
        } else {
            return j + 1;
        }
    }
    units.len()
}

pub fn statements(text: &str) -> Vec<Range<usize>> {
    let units = units::of(text);
    let mut ranges = Vec::new();
    let mut add = |start: usize, end: usize| {
        let range = trimmed(&units, start..end);
        if !range.is_empty() {
            ranges.push(range);
        }
    };
    let (mut start, mut i, mut line_start) = (0, 0, 0);
    while i < units.len() {
        let c = units[i];
        let next = units.get(i + 1).copied().unwrap_or(0);
        match c {
            0x27 | 0x22 | 0x60 => {
                i = skip_quoted(&units, i);
                continue;
            }
            0x2F if next == 0x2F => {
                i = units::find(&units, i, &[0x0A]).unwrap_or(units.len());
                continue;
            }
            0x2F if next == 0x2A => {
                i = units::find(&units, i + 2, &[0x2A, 0x2F]).map_or(units.len(), |it| it + 2);
                continue;
            }
            0x3B => {
                add(start, i);
                start = i + 1;
            }
            0x0A => {
                // A blank line ends a statement too.
                let line = units::text(&units, line_start, i);
                if trim_blanks(&line).is_empty() {
                    add(start, line_start);
                    start = i + 1;
                }
                line_start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    add(start, units.len());
    ranges
}

fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Foundation's `whitespaces`.
fn trim_blanks(text: &str) -> &str {
    text.trim_matches(|c| {
        matches!(
            c,
            '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
                ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
        )
    })
}

/// `:use db` leading a statement, and what follows it.
pub fn use_database(statement: &str) -> Option<(String, String)> {
    let trimmed = units::trim_space(statement);
    let first_line: &str = trimmed.split(is_newline).next().unwrap_or("");
    let mut words = first_line.splitn(2, ' ').filter(|it| !it.is_empty());
    let (command, rest) = (words.next()?, words.next()?);
    if command.to_lowercase() != ":use" {
        return None;
    }
    let mut name = trim_blanks(rest).to_string();
    if name.ends_with(';') {
        name.pop();
    }
    let name = name.trim_matches('`').to_string();
    if name.is_empty() {
        return None;
    }
    Some((name, units::trim_space(&trimmed[first_line.len()..]).to_string()))
}

/// The statement with strings, names in backticks and comments blanked,
/// upper-cased — what the checks read.
pub fn stripped(statement: &str) -> String {
    let units = units::of(statement);
    let mut out = String::new();
    let mut i = 0;
    while i < units.len() {
        let c = units[i];
        let next = units.get(i + 1).copied().unwrap_or(0);
        match c {
            0x27 | 0x22 | 0x60 => {
                i = skip_quoted(&units, i);
                out.push_str(if c == 0x60 { " xx" } else { " ''" });
            }
            0x2F if next == 0x2F => {
                while i < units.len() && units[i] != 0x0A && units[i] != 0x0D {
                    i += 1;
                }
            }
            0x2F if next == 0x2A => {
                i = units::find(&units, i + 2, &[0x2A, 0x2F]).map_or(units.len(), |it| it + 2);
                out.push(' ');
            }
            _ => {
                out.push_str(&units::text(&units, i, i + 1));
                i += 1;
            }
        }
    }
    out.to_uppercase()
}

/// ICU's `\w`, which the regex crate's is: letters, marks, digits,
/// connectors and the joiners.
fn is_word_char(c: char) -> bool {
    static WORD: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\A\w\z").expect("a pattern"));
    let mut buffer = [0u8; 4];
    WORD.is_match(c.encode_utf8(&mut buffer))
}

/// The first match of `pattern` (anchored where it is tried) at a place whose
/// character before isn't a word's, `.`, `$` or `:` — and, `free_after`, whose
/// character after isn't a word's: Swift's `(?<![\w.$:])…(?![\w])`.
fn find_free(text: &str, from: usize, pattern: &Regex, free_after: bool) -> Option<(usize, usize)> {
    let mut previous: Option<char> = text[..from].chars().next_back();
    for (at, c) in text[from..].char_indices().map(|(at, c)| (at + from, c)) {
        let blocked = previous.is_some_and(|it| is_word_char(it) || matches!(it, '.' | '$' | ':'));
        previous = Some(c);
        if blocked {
            continue;
        }
        if let Some(found) = pattern.find(&text[at..]) {
            let end = at + found.end();
            if free_after && text[end..].chars().next().is_some_and(is_word_char) {
                continue;
            }
            return Some((at, end));
        }
    }
    None
}

/// A clause that writes, as a keyword — not a property, a parameter, nor a label.
static WRITES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"\A(?:CREATE|INSERT|MERGE|SET|DELETE|REMOVE|DROP|DETACH|FOREACH|LOAD{SPACE}+CSV|ALTER|RENAME|GRANT|REVOKE|DENY|START|STOP|ENABLE|TERMINATE|DEALLOCATE|REALLOCATE)"
    ))
    .expect("a pattern")
});

/// Procedures that only read: the catalog's and the server's own.
static READING_PROCEDURES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\A(DB\.(LABELS|RELATIONSHIPTYPES|PROPERTYKEYS|SCHEMA\.[A-Z.]+|INDEXES|CONSTRAINTS|INFO|PING|INDEX\.FULLTEXT\.QUERY[A-Z]+|INDEX\.VECTOR\.QUERY[A-Z]+)|DBMS\.(COMPONENTS|INFO|PROCEDURES|FUNCTIONS|LISTCONFIG|QUERYJMX|SHOWCURRENTUSER)|APOC\.META\.[A-Z.]+)\z")
        .expect("a pattern")
});

fn spaces(text: &str) -> String {
    static RUNS: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!("{SPACE}+")).expect("a pattern"));
    RUNS.replace_all(text, " ").into_owned()
}

pub fn verb(statement: &str) -> String {
    let body = use_database(statement).map_or(statement.to_string(), |(_, rest)| {
        if rest.is_empty() { statement.to_string() } else { rest }
    });
    let upper = stripped(&body);
    if units::trim_space(&upper).starts_with(":USE") {
        return "USE".into();
    }
    let best = find_free(&upper, 0, &WRITES, true);
    if let Some((at, end)) = best {
        let word = spaces(&upper[at..end]);
        return if word == "DETACH" { "DETACH DELETE".into() } else { word };
    }
    upper
        .trim_start_matches(char::is_whitespace)
        .chars()
        .take_while(|c| c.is_alphabetic())
        .collect()
}

pub fn only_reads(statement: &str) -> bool {
    reads(statement, false)
}

static UNICODE_ESCAPE_OR_LONE_CR: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\[uU]|\r(?:[^\n]|\z)").expect("a pattern"));
static IN_TRANSACTIONS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\bIN{SPACE}+TRANSACTIONS\b")).expect("a pattern"));

/// Stricter: a procedure only from the list that reads, no `CALL { } IN
/// TRANSACTIONS`, and neither a `\u` escape nor a lone carriage return.
pub fn agent_reads(statement: &str) -> bool {
    !UNICODE_ESCAPE_OR_LONE_CR.is_match(statement) && reads(statement, true)
}

fn reads(statement: &str, strict_procedures: bool) -> bool {
    let body = use_database(statement).map_or(statement.to_string(), |it| it.1);
    let upper = stripped(&body);
    if units::trim_space(&upper).is_empty() {
        return true;
    }
    if find_free(&upper, 0, &WRITES, true).is_some() || IN_TRANSACTIONS.is_match(&upper) {
        return false;
    }
    !strict_procedures || calls_only_reading(&upper)
}

/// Every CALL one of a subquery or of a procedure from the list.
fn calls_only_reading(upper: &str) -> bool {
    static CALL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\ACALL").expect("a pattern"));
    static AFTER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"\A{SPACE}*([{{(]|[A-Z_][A-Z0-9_.]*)?")).expect("a pattern")
    });
    static COLON: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(&format!(r"\A{SPACE}*:")).expect("a pattern"));
    let mut start = 0;
    while let Some((at, end)) = find_free(upper, start, &CALL, true) {
        let rest = &upper[end..];
        if COLON.is_match(rest) {
            // `{call: 1}` is a map's key: not a match; look on past it.
            start = at + 1;
            while !upper.is_char_boundary(start) {
                start += 1;
            }
            continue;
        }
        let found = AFTER.captures(rest).expect("it matches the empty text");
        let Some(called) = found.get(1).map(|it| it.as_str()) else { return false };
        if called != "{" && called != "(" && !READING_PROCEDURES.is_match(called) {
            return false;
        }
        start = end + found.get(0).map_or(0, |it| it.end());
    }
    true
}

/// `CALL db.labels()` → DB.LABELS; a subquery's `CALL {` isn't one.
pub fn procedures(upper: &str) -> Vec<String> {
    static PROCEDURE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"\bCALL{SPACE}+([A-Z_][A-Z0-9_]*(?:\.[A-Z_][A-Z0-9_]*)+)"))
            .expect("a pattern")
    });
    PROCEDURE
        .captures_iter(upper)
        .filter_map(|it| it.get(1))
        .map(|it| it.as_str().to_string())
        .collect()
}

/// DELETE with no WHERE and no property to match by; DROP of a database, an
/// alias, a user or a role.
pub fn danger(statement: &str) -> Option<String> {
    static DROPS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"\ADROP{SPACE}+(DATABASE|ALIAS|USER|ROLE)\b")).expect("a pattern")
    });
    static DELETE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\ADELETE").expect("a pattern"));
    static WHERE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bWHERE\b").expect("a pattern"));
    static PROPERTIES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"\({SPACE}*\w*{SPACE}*(:{SPACE}*[\w ]+)?{SPACE}*\{{"))
            .expect("a pattern")
    });
    static LIMIT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bLIMIT\b").expect("a pattern"));
    static LABELLED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"MATCH{SPACE}*\({SPACE}*\w*{SPACE}*:")).expect("a pattern")
    });
    let body = use_database(statement).map_or(statement.to_string(), |it| it.1);
    let upper = stripped(&body);
    if find_free(&upper, 0, &DROPS, false).is_some() {
        let word = upper
            .rsplit("DROP")
            .next()
            .and_then(|it| it.split(' ').find(|it| !it.is_empty()))
            .map(str::to_lowercase);
        return Some(format!(
            "It drops {} — and what it holds.",
            word.unwrap_or_else(|| "it".into())
        ));
    }
    find_free(&upper, 0, &DELETE, true)?;
    if WHERE.is_match(&upper) || PROPERTIES.is_match(&upper) || LIMIT.is_match(&upper) {
        return None;
    }
    Some(if LABELLED.is_match(&upper) {
        "It has no WHERE: every node with that label is deleted.".into()
    } else {
        "It has no WHERE: every node it matches — the whole graph — is deleted.".into()
    })
}

/// The first label (or relationship type) it names.
pub fn subject(statement: &str) -> Option<String> {
    static LABEL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(&format!(r"[(\[]{SPACE}*\w*{SPACE}*:{SPACE}*(`(?:[^`]|``)+`|\w+)"))
            .expect("a pattern")
    });
    let body = use_database(statement).map_or(statement.to_string(), |it| it.1);
    let found = LABEL.captures(&body)?;
    Some(found.get(1)?.as_str().trim_matches('`').to_string())
}

/// A label or type as Cypher writes it: bare when it can be.
pub fn name(text: &str) -> String {
    static PLAIN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A[A-Za-z_][A-Za-z0-9_]*\z").expect("a pattern"));
    if PLAIN.is_match(text) { text.to_string() } else { format!("`{}`", text.replace('`', "``")) }
}

/// Relationship types in the tree are `[:TYPE]`; labels bare.
pub fn relationship_type(table: &str) -> Option<&str> {
    table.strip_prefix("[:")?.strip_suffix(']')
}

/// The panel's Select Top for a label or a relationship type; `database` the
/// connection's (empty: neo4j).
pub fn browse(table: &CatalogTable, database: &str, limit: usize) -> String {
    let own = if database.is_empty() { "neo4j" } else { database };
    let use_line =
        if table.schema == own { String::new() } else { format!(":use {}\n", table.schema) };
    match relationship_type(&table.name) {
        Some(kind) => {
            format!("{use_line}MATCH (a)-[r:{}]->(b) RETURN a, r, b LIMIT {limit}", name(kind))
        }
        None => format!("{use_line}MATCH (n:{}) RETURN n LIMIT {limit}", name(&table.name)),
    }
}

// MARK: Answers

/// An answer's rows, and the errors it carried.
#[derive(Clone, Debug, PartialEq)]
pub struct Answer {
    pub result: QueryResult,
    /// `Neo.ClientError.Statement.SyntaxError`…, and its message.
    pub errors: Vec<(String, String)>,
}

fn as_int(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| value.as_f64().filter(|it| it.fract() == 0.0).map(|it| it as i64))
}

/// The transactional API's answer, or the Query API's, as rows: a node as
/// `{"labels", "properties"}`, a relationship as `{"type", "properties"}`, a
/// path as the list of both.
pub fn answer(data: &[u8], limit: usize) -> Result<Answer, DatabaseError> {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        let head = String::from_utf8_lossy(&data[..data.len().min(300)]).into_owned();
        return Err(DatabaseError::failed(format!("Neo4j's answer isn't JSON: {head}")));
    };
    let errors: Vec<(String, String)> = object
        .get("errors")
        .and_then(Value::as_array)
        .map(|it| {
            it.iter()
                .filter_map(Value::as_object)
                .map(|error| {
                    let text = |key: &str| {
                        error.get(key).and_then(Value::as_str).unwrap_or_default().to_string()
                    };
                    (text("code"), text("message"))
                })
                .collect()
        })
        .unwrap_or_default();
    if let Some(Value::Object(query)) = object.get("data") {
        return Ok(Answer { result: query_api(query, object.get("counters"), limit), errors });
    }
    let mut result = QueryResult::default();
    let Some(first) = object
        .get("results")
        .and_then(Value::as_array)
        .and_then(|it| it.iter().filter_map(Value::as_object).next_back())
    else {
        return Ok(Answer { result, errors });
    };
    result.columns = first
        .get("columns")
        .and_then(Value::as_array)
        .map(|it| it.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default();
    result.types = vec![String::new(); result.columns.len()];
    let data: Vec<&Map<String, Value>> = first
        .get("data")
        .and_then(Value::as_array)
        .map(|it| it.iter().filter_map(Value::as_object).collect())
        .unwrap_or_default();
    for entry in data.iter().take(limit) {
        let row = entry.get("row").and_then(Value::as_array).cloned().unwrap_or_default();
        let meta = entry.get("meta").and_then(Value::as_array).cloned().unwrap_or_default();
        let graph = entry.get("graph").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut labels: BTreeMap<String, Vec<Value>> = BTreeMap::new();
        for node in graph
            .get("nodes")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
        {
            if let Some(id) = node.get("id").and_then(json::text) {
                labels.insert(
                    id,
                    node.get("labels").and_then(Value::as_array).cloned().unwrap_or_default(),
                );
            }
        }
        let mut types: BTreeMap<String, String> = BTreeMap::new();
        for relationship in graph
            .get("relationships")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_object)
        {
            if let Some(id) = relationship.get("id").and_then(json::text) {
                types.insert(
                    id,
                    relationship
                        .get("type")
                        .and_then(Value::as_str)
                        .unwrap_or_default()
                        .to_string(),
                );
            }
        }
        let mut cells: Vec<Option<String>> = Vec::new();
        for (index, value) in row.iter().enumerate() {
            let kind = meta.get(index);
            let shaped = shape(value, kind, &labels, &types);
            cells.push(json::text(&shaped));
            if index < result.types.len()
                && result.types[index].is_empty()
                && let Some(kind) = kind
                    .and_then(Value::as_object)
                    .and_then(|it| it.get("type"))
                    .and_then(Value::as_str)
            {
                result.types[index] = kind.to_string();
            }
        }
        let missing = result.columns.len().saturating_sub(cells.len());
        cells.extend(std::iter::repeat_n(None, missing));
        result.rows.push(cells);
    }
    result.truncated = data.len() > limit;
    if let Some(stats) = first.get("stats").and_then(Value::as_object)
        && stats.get("contains_updates").and_then(Value::as_bool) == Some(true)
    {
        let mut changes: Vec<String> = stats
            .iter()
            .filter(|(key, _)| *key != "contains_updates" && *key != "contains_system_updates")
            .filter_map(|(key, value)| {
                as_int(value).filter(|it| *it > 0).map(|n| format!("{n} {}", key.replace('_', " ")))
            })
            .collect();
        changes.sort();
        result.message = Some(changes.join(", "));
    }
    Ok(Answer { result, errors })
}

/// The Query API's plain JSON: `{"data": {"fields", "values"}, "counters"}`.
pub fn query_api(data: &Map<String, Value>, counters: Option<&Value>, limit: usize) -> QueryResult {
    let mut result = QueryResult {
        columns: data
            .get("fields")
            .and_then(Value::as_array)
            .map(|it| it.iter().filter_map(Value::as_str).map(String::from).collect())
            .unwrap_or_default(),
        ..QueryResult::default()
    };
    result.types = vec![String::new(); result.columns.len()];
    let values: Vec<Vec<Value>> = data
        .get("values")
        .and_then(Value::as_array)
        .map(|it| it.iter().filter_map(|row| row.as_array().cloned()).collect())
        .unwrap_or_default();
    result.rows = values
        .iter()
        .take(limit)
        .map(|row| {
            let mut cells: Vec<Option<String>> =
                row.iter().map(|it| json::text(&plain(it))).collect();
            let missing = result.columns.len().saturating_sub(row.len());
            cells.extend(std::iter::repeat_n(None, missing));
            cells
        })
        .collect();
    result.truncated = values.len() > limit;
    if let Some(counters) = counters.and_then(Value::as_object)
        && counters.get("containsUpdates").and_then(Value::as_bool) == Some(true)
    {
        static CAMEL: LazyLock<Regex> =
            LazyLock::new(|| Regex::new("([a-z])([A-Z])").expect("a pattern"));
        let mut changes: Vec<String> = counters
            .iter()
            .filter(|(key, _)| !key.starts_with("contains"))
            .filter_map(|(key, value)| {
                as_int(value)
                    .filter(|it| *it > 0)
                    .map(|n| format!("{n} {}", CAMEL.replace_all(key, "$1 $2").to_lowercase()))
            })
            .collect();
        changes.sort();
        result.message = Some(changes.join(", "));
    }
    result
}

/// A Query API value shaped as the transactional one's are.
pub fn plain(value: &Value) -> Value {
    if let Some(object) = value.as_object()
        && object.contains_key("elementId")
        && let Some(properties) = object.get("properties")
    {
        if let Some(labels) = object.get("labels") {
            return json!({"labels": labels, "properties": properties});
        }
        if let Some(kind) = object.get("type") {
            return json!({"type": kind, "properties": properties});
        }
    }
    if let Some(list) = value.as_array() {
        return Value::Array(list.iter().map(plain).collect());
    }
    value.clone()
}

/// Either API's rows, their raw values.
pub fn raw_rows(data: &[u8]) -> Vec<Vec<Value>> {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        return Vec::new();
    };
    if let Some(Value::Object(query)) = object.get("data") {
        return query
            .get("values")
            .and_then(Value::as_array)
            .map(|it| it.iter().filter_map(|row| row.as_array().cloned()).collect())
            .unwrap_or_default();
    }
    let result = object
        .get("results")
        .and_then(Value::as_array)
        .and_then(|it| it.first())
        .and_then(Value::as_object);
    result
        .and_then(|it| it.get("data"))
        .and_then(Value::as_array)
        .map(|it| {
            it.iter()
                .map(|entry| {
                    entry.get("row").and_then(Value::as_array).cloned().unwrap_or_default()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A value with its meta: a node, a relationship, a path, or what it is.
pub fn shape(
    value: &Value,
    meta: Option<&Value>,
    labels: &BTreeMap<String, Vec<Value>>,
    types: &BTreeMap<String, String>,
) -> Value {
    if let Some(meta) = meta.and_then(Value::as_object)
        && let Some(kind) = meta.get("type").and_then(Value::as_str)
    {
        let id = meta.get("id").and_then(json::text).unwrap_or_default();
        let properties = value.as_object().cloned().map_or(json!({}), Value::Object);
        return match kind {
            "node" => {
                json!({"labels": labels.get(&id).cloned().unwrap_or_default(), "properties": properties})
            }
            "relationship" => {
                json!({"type": types.get(&id).cloned().unwrap_or_default(), "properties": properties})
            }
            _ => value.clone(),
        };
    }
    // A path: its parts, each with its own meta.
    if let (Some(metas), Some(parts)) = (meta.and_then(Value::as_array), value.as_array())
        && metas.len() == parts.len()
    {
        return Value::Array(
            parts
                .iter()
                .zip(metas)
                .map(|(part, meta)| shape(part, Some(meta), labels, types))
                .collect(),
        );
    }
    value.clone()
}

/// An error in words: credentials, a missing database, else the server's.
pub fn explain(code: &str, message: &str) -> String {
    if code.starts_with("Neo.ClientError.Security.Unauthorized")
        || code.starts_with("Neo.ClientError.Security.AuthenticationRateLimit")
    {
        return format!("Neo4j refused the user or password ({message}).");
    }
    if code == "Neo.ClientError.Security.CredentialsExpired" {
        return "The password has expired — Neo4j asks for a new one before anything runs (change it in Neo4j Browser or cypher-shell).".into();
    }
    if code == "Neo.ClientError.Database.DatabaseNotFound" {
        return format!("No such database: {message}");
    }
    if code.starts_with("Neo.ClientError.Statement.AccessMode")
        || code.starts_with("Neo.ClientError.Security.Forbidden")
    {
        return format!("This connection only reads: {message}");
    }
    message.to_string()
}
