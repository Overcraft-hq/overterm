//! InfluxDB's console: InfluxQL (1.x, and 2.x's compatibility API), Flux (2.x)
//! or SQL (3.x). A block of lines up to a blank one is a statement, and a `;`
//! outside strings and comments ends one too; `USE db` says the database the
//! rest runs in; `WRITE` followed by line protocol writes those points. And
//! InfluxDB's answers as rows. Swift's `InfluxText`, `InfluxVersion` and
//! `InfluxParse`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::LazyLock;

use fancy_regex::Regex as Fancy;
use regex::Regex;
use serde_json::{Map, Value};

use crate::completion::CatalogTable;
use crate::result::{DatabaseError, QueryResult};
use crate::{json, sql, units};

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

pub fn statements(text: &str) -> Vec<Range<usize>> {
    let units = units::of(text);
    let mut ranges = Vec::new();
    for block in blocks(&units) {
        let chunk = units::text(&units, block.start, block.end);
        if verb(&chunk) == "WRITE" {
            ranges.push(block);
            continue;
        }
        for part in split_on_semicolons(&units::of(&chunk)) {
            ranges.push(block.start + part.start..block.start + part.end);
        }
    }
    ranges
}

/// Runs of lines between blank ones, trimmed.
fn blocks(units: &[u16]) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut start: Option<usize> = None;
    let mut end = 0;
    let mut at = 0;
    while at < units.len() {
        let mut stop = at;
        while stop < units.len() && !units::is_line_end(units[stop]) {
            stop += 1;
        }
        let blank = trim_blanks(&units::text(units, at, stop)).is_empty();
        if blank {
            if let Some(begun) = start.take() {
                ranges.push(begun..end);
            }
        } else {
            start.get_or_insert(at);
            end = stop;
        }
        at = if stop < units.len() && units[stop] == 0x0D && units.get(stop + 1) == Some(&0x0A) {
            stop + 2
        } else {
            stop + 1
        };
    }
    if let Some(begun) = start {
        ranges.push(begun..end);
    }
    ranges.into_iter().map(|it| trimmed(units, it)).filter(|it| !it.is_empty()).collect()
}

/// `;`s outside '…', "…", `--` and `//` comments, and `/* */`.
fn split_on_semicolons(units: &[u16]) -> Vec<Range<usize>> {
    let mut ranges = Vec::new();
    let mut add = |start: usize, end: usize| {
        let range = trimmed(units, start..end);
        if !range.is_empty() {
            ranges.push(range);
        }
    };
    let (mut start, mut i) = (0, 0);
    while i < units.len() {
        let c = units[i];
        let next = units.get(i + 1).copied().unwrap_or(0);
        if c == 0x27 || c == 0x22 {
            let mut j = i + 1;
            while j < units.len() {
                let d = units[j];
                if d == 0x5C {
                    j += 2;
                    continue;
                }
                if d == c {
                    break;
                }
                j += 1;
            }
            i = j + 1;
            continue;
        }
        if (c == 0x2D && next == 0x2D) || (c == 0x2F && next == 0x2F) {
            i = units::find(units, i, &[0x0A]).unwrap_or(units.len());
            continue;
        }
        if c == 0x2F && next == 0x2A {
            i = units::find(units, i + 2, &[0x2A, 0x2F]).map_or(units.len(), |it| it + 2);
            continue;
        }
        if c == 0x3B {
            add(start, i);
            start = i + 1;
        }
        i += 1;
    }
    add(start, units.len());
    ranges
}

fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// A `USE db` line leading a statement, and what follows it.
pub fn use_database(statement: &str) -> Option<(String, String)> {
    let trimmed = units::trim_space(statement);
    let first_line = trimmed.split(is_newline).next().unwrap_or("");
    let mut words = first_line.splitn(2, ' ').filter(|it| !it.is_empty());
    let (command, rest) = (words.next()?, words.next()?);
    if command.to_uppercase() != "USE" {
        return None;
    }
    let mut name = trim_blanks(rest).to_string();
    if name.ends_with(';') {
        name.pop();
    }
    let chars: Vec<char> = name.chars().collect();
    if chars.len() >= 2
        && matches!(chars[0], '"' | '\'' | '`')
        && chars[chars.len() - 1] == chars[0]
    {
        name = chars[1..chars.len() - 1].iter().collect();
    }
    if name.is_empty() {
        return None;
    }
    Some((name, units::trim_space(&trimmed[first_line.len()..]).to_string()))
}

pub const SQL_VERBS: [&str; 17] = [
    "SELECT", "SHOW", "EXPLAIN", "WITH", "CREATE", "DROP", "DELETE", "ALTER", "GRANT", "REVOKE",
    "KILL", "SET", "INSERT", "UPDATE", "WRITE", "USE", "DESCRIBE",
];

/// A statement's language: InfluxQL/SQL by its first keyword, else Flux.
pub fn is_flux(statement: &str) -> bool {
    let body = use_database(statement).map_or(statement.to_string(), |it| it.1);
    !SQL_VERBS.contains(&sql::verb(&body).as_str())
}

/// SELECT, SHOW…; WRITE; USE; else "Flux".
pub fn verb(statement: &str) -> String {
    let body = use_database(statement).map_or(statement.to_string(), |(_, rest)| {
        if rest.is_empty() { statement.to_string() } else { rest }
    });
    let verb = sql::verb(&body);
    if SQL_VERBS.contains(&verb.as_str()) { verb } else { "Flux".into() }
}

/// The line protocol after `WRITE`, a point a line.
pub fn line_protocol(statement: &str) -> Option<String> {
    let trimmed = units::trim_space(statement);
    let chars: Vec<char> = trimmed.chars().collect();
    if chars.len() <= 5
        || chars[..5].iter().collect::<String>().to_uppercase() != "WRITE"
        || !chars[5].is_whitespace()
    {
        return None;
    }
    let after: String = chars[5..].iter().collect();
    let lines: Vec<&str> = after
        .split(is_newline)
        .map(trim_blanks)
        .filter(|it| !it.is_empty() && !it.starts_with('#'))
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// The packages that post, notify or write.
const SENDING: &str = "http|requests|slack|pagerduty|opsgenie|telegram|discord|teams|sensu|victorops|pushbullet|zenoss|servicenow|bigpanda|mqtt|alerta|hipchat|alerts|monitor";

/// Flux functions that send data somewhere, called or only named.
static FLUX_WRITES: LazyLock<Fancy> = LazyLock::new(|| {
    let rest = SENDING.split('|').skip(2).collect::<Vec<_>>().join("|");
    Fancy::new(&format!(
        r#"(^|[^\w.])(to|wideTo)\b(?![\t\n\f\r\p{{Z}}]*:)|\b(experimental|influxdb|sql)[\t\n\f\r\p{{Z}}]*(\[|\.[\t\n\f\r\p{{Z}}]*(to|wideTo)\b)|\b(http|requests)[\t\n\f\r\p{{Z}}]*(\[|\.[\t\n\f\r\p{{Z}}]*(post|do|put|patch|delete|endpoint)\b)|\b({rest})[\t\n\f\r\p{{Z}}]*[.\[]"#
    ))
    .expect("a pattern")
});

/// Such a package under another name: `import s "slack"`.
static RENAMED_IMPORT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r#"\bimport[\t\n\f\r\p{{Z}}]+\w+[\t\n\f\r\p{{Z}}]*"([^"]*/)?(experimental|influxdb|sql|{SENDING})""#)).expect("a pattern")
});

/// What an agent's Flux may import: packages that only reckon, or ask InfluxDB.
const READING_PACKAGES: &str = "array|date|dict|generate|interpolate|join|json|math|regexp|sampledata|strings|system|timezone|types|influxdata/influxdb/schema|experimental/(aggregate|array|bitwise|geo|json|query|table)";

static READING_IMPORTS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r#"\bimport\b[\t\n\f\r\p{{Z}}]*(\w+[\t\n\f\r\p{{Z}}]*)?"({READING_PACKAGES})""#
    ))
    .expect("a pattern")
});
static READING_PACKAGE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(&format!(r"\A({READING_PACKAGES})\z")).expect("a pattern"));
static IMPORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bimport\b").expect("a pattern"));
static INTO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bINTO\b").expect("a pattern"));

fn reading_import(name: &str) -> bool {
    READING_PACKAGE.is_match(name)
}

pub fn only_reads(statement: &str) -> bool {
    let body = use_database(statement).map_or(statement.to_string(), |it| it.1);
    if body.is_empty() {
        return true;
    }
    match verb(&body).as_str() {
        "Flux" => {
            // A regex or a string with an expression in it isn't followed:
            // then what stands in strings counts too.
            let code = blanked(&body, |_| false);
            let plain = !code.contains('/') && !body.contains("${");
            let judged = if plain { code } else { format!("{code}\n{body}") };
            !FLUX_WRITES.is_match(&judged).unwrap_or(true) && !RENAMED_IMPORT.is_match(&body)
        }
        "SELECT" | "WITH" | "SHOW" | "EXPLAIN" | "DESCRIBE" => !INTO.is_match(&sql_text(&body)),
        _ => false,
    }
}

/// InfluxQL and SQL as they are judged: a regex (`/'/`) may hold a quote.
fn sql_text(body: &str) -> String {
    if sql::stripped(body).contains('/') { body.to_uppercase() } else { sql::agent_text(body) }
}

/// Stricter: one statement, and of Flux's packages only those that reckon.
pub fn agent_reads(statement: &str) -> bool {
    if !only_reads(statement) {
        return false;
    }
    let body = use_database(statement).map_or(statement.to_string(), |it| it.1);
    if !is_flux(&body) {
        return sql::is_one(&sql_text(&body));
    }
    let plain = !blanked(&body, |_| false).contains('/') && !body.contains("${");
    let judged = if plain { blanked(&body, reading_import) } else { body };
    IMPORT.find_iter(&judged).count() == READING_IMPORTS.find_iter(&judged).count()
}

pub fn danger(statement: &str) -> Option<String> {
    static FILTERED: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(WHERE|FROM)\b").expect("a pattern"));
    static WHERE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bWHERE\b").expect("a pattern"));
    let body = use_database(statement).map_or(statement.to_string(), |it| it.1);
    let upper = sql::stripped(&body).to_uppercase();
    let words: Vec<&str> = upper.split(char::is_whitespace).filter(|it| !it.is_empty()).collect();
    match verb(&body).as_str() {
        "DROP" => {
            if words.len() > 1 && words[1] == "SERIES" && !FILTERED.is_match(&upper) {
                return Some("It drops every series of the database.".into());
            }
            let what =
                words.iter().skip(1).take(2).copied().collect::<Vec<_>>().join(" ").to_lowercase();
            Some(format!("It drops {what} — its points with it."))
        }
        "DELETE" if !WHERE.is_match(&upper) => Some(format!(
            "It has no WHERE: every point of {} is deleted.",
            if words.contains(&"FROM") { "the measurement" } else { "the database" }
        )),
        _ => None,
    }
}

/// The measurement: InfluxQL/SQL's FROM, Flux's `_measurement == "…"` (else
/// its bucket), a WRITE's first point's.
pub fn subject(statement: &str) -> Option<String> {
    static MEASUREMENT: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"_measurement[\t\n\f\r\p{Z}]*==[\t\n\f\r\p{Z}]*"([^"]+)""#).expect("a pattern")
    });
    static BUCKET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"bucket[\t\n\f\r\p{Z}]*:[\t\n\f\r\p{Z}]*"([^"]+)""#).expect("a pattern")
    });
    static QUOTED_FROM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?i)\bFROM[\t\n\f\r\p{Z}]+(?:"(?:[^"]+)"\.(?:"[^"]*"|\w*)\.)?"([^"]+)""#)
            .expect("a pattern")
    });
    static BARE_FROM: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\bFROM[\t\n\f\r\p{Z}]+(?:[\w-]+\.[\w-]*\.)?([\w-]+)").expect("a pattern")
    });
    let body = use_database(statement).map_or(statement.to_string(), |it| it.1);
    if let Some(lines) = line_protocol(&body) {
        // It ends at a comma or a space, but for one after a backslash.
        let mut name = String::new();
        let mut escaped = false;
        for c in lines.chars() {
            if escaped {
                if c != ',' && c != ' ' {
                    name.push('\\');
                }
                name.push(c);
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == ',' || c == ' ' || c == '\n' {
                break;
            } else {
                name.push(c);
            }
        }
        return Some(name);
    }
    let group = |pattern: &Regex| {
        pattern.captures(&body).and_then(|it| it.get(1)).map(|it| it.as_str().to_string())
    };
    if is_flux(&body) {
        return group(&MEASUREMENT).or_else(|| group(&BUCKET));
    }
    group(&QUOTED_FROM).or_else(|| group(&BARE_FROM))
}

/// Flux with its strings and comments blanked, but for the strings to keep.
fn blanked(flux: &str, keeps: impl Fn(&str) -> bool) -> String {
    let chars: Vec<char> = flux.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '"' {
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != '"' {
                i += if chars[i] == '\\' { 2 } else { 1 };
            }
            let held: String = chars[start..i.min(chars.len())].iter().collect();
            i += 1;
            if keeps(&held) {
                out.push('"');
                out.push_str(&held);
                out.push('"');
            } else {
                out.push_str("\"\"");
            }
        } else if c == '/' && chars.get(i + 1) == Some(&'/') {
            while i < chars.len() && chars[i] != '\n' && chars[i] != '\r' {
                i += 1;
            }
        } else {
            out.push(c);
            i += 1;
        }
    }
    out
}

/// `"cpu"` in InfluxQL and SQL.
pub fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\\\""))
}

fn json_quoted(text: &str) -> String {
    let mut out = String::new();
    json::quote(&mut out, text, false);
    out
}

/// A measurement's latest points: Flux on 2.x, else InfluxQL/SQL.
pub fn browse(table: &CatalogTable, version: Option<Version>, limit: usize) -> String {
    if version == Some(Version::V2) {
        return format!(
            "from(bucket: {})\n  |> range(start: -1h)\n  |> filter(fn: (r) => r._measurement == {})\n  |> limit(n: {limit})",
            json_quoted(&table.schema),
            json_quoted(&table.name)
        );
    }
    format!(
        "USE {}\nSELECT * FROM {} ORDER BY time DESC LIMIT {limit}",
        quote(&table.schema),
        quote(&table.name)
    )
}

/// Which InfluxDB.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    V1,
    V2,
    V3,
}

impl Version {
    pub fn raw(self) -> &'static str {
        match self {
            Version::V1 => "1",
            Version::V2 => "2",
            Version::V3 => "3",
        }
    }

    pub fn from_raw(raw: &str) -> Option<Version> {
        [Version::V1, Version::V2, Version::V3].into_iter().find(|it| it.raw() == raw)
    }

    pub fn title(self) -> &'static str {
        match self {
            Version::V1 => "1.x — InfluxQL, a user and password",
            Version::V2 => "2.x — Flux, a token and an organization",
            Version::V3 => "3.x — SQL, a token and a database",
        }
    }

    /// `X-Influxdb-Version`: `1.8.10`, `v2.7.11`, `2.7.11`, `3.0.1`…
    pub fn from_header(header: Option<&str>) -> Option<Version> {
        let text = trim_blanks(header?).to_lowercase();
        match text.chars().find(|c| c.is_numeric())? {
            '1' => Some(Version::V1),
            '2' => Some(Version::V2),
            '3' => Some(Version::V3),
            _ => None,
        }
    }
}

// MARK: Answers

/// One InfluxQL series.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Series {
    pub name: String,
    pub tags: BTreeMap<String, String>,
    pub columns: Vec<String>,
    pub values: Vec<Vec<Option<String>>>,
}

fn objects(value: Option<&Value>) -> Vec<&Map<String, Value>> {
    value
        .and_then(Value::as_array)
        .map(|it| it.iter().filter_map(Value::as_object).collect())
        .unwrap_or_default()
}

/// `/query`'s JSON: each statement's series, or its error.
pub fn influxql(data: &[u8]) -> Result<Vec<Vec<Series>>, DatabaseError> {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        let head = String::from_utf8_lossy(&data[..data.len().min(300)]).into_owned();
        return Err(DatabaseError::failed(format!("InfluxDB's answer isn't JSON: {head}")));
    };
    if let Some(error) = object.get("error").and_then(Value::as_str) {
        return Err(DatabaseError::failed(error));
    }
    let mut statements = Vec::new();
    for result in objects(object.get("results")) {
        if let Some(error) = result.get("error").and_then(Value::as_str) {
            return Err(DatabaseError::failed(error));
        }
        let series = objects(result.get("series"))
            .into_iter()
            .map(|it| Series {
                name: it.get("name").and_then(Value::as_str).unwrap_or_default().to_string(),
                tags: it
                    .get("tags")
                    .and_then(Value::as_object)
                    .map(|tags| {
                        tags.iter()
                            .map(|(key, value)| {
                                (key.clone(), json::text(value).unwrap_or_default())
                            })
                            .collect()
                    })
                    .unwrap_or_default(),
                columns: it
                    .get("columns")
                    .and_then(Value::as_array)
                    .map(|it| it.iter().filter_map(Value::as_str).map(String::from).collect())
                    .unwrap_or_default(),
                values: it
                    .get("values")
                    .and_then(Value::as_array)
                    .map(|rows| {
                        rows.iter()
                            .filter_map(Value::as_array)
                            .map(|row| row.iter().map(json::text).collect())
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect();
        statements.push(series);
    }
    Ok(statements)
}

/// Series as one table: the measurement's name when there are several, then
/// their tags (by name), then their columns in the order they come.
pub fn rows(series: &[Series], limit: usize) -> QueryResult {
    let mut result = QueryResult::default();
    if series.is_empty() {
        return result;
    }
    let named = series.iter().map(|it| &it.name).collect::<BTreeSet<_>>().len() > 1;
    let tag_keys: Vec<String> = series
        .iter()
        .flat_map(|it| it.tags.keys().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut columns: Vec<String> = Vec::new();
    for s in series {
        for column in &s.columns {
            if !columns.contains(column) {
                columns.push(column.clone());
            }
        }
    }
    result.columns = if named { vec!["name".to_string()] } else { Vec::new() };
    result.columns.extend(tag_keys.iter().cloned());
    result.columns.extend(columns.iter().cloned());
    result.types = vec![String::new(); result.columns.len()];
    let mut count = 0;
    'outer: for s in series {
        let mut index: BTreeMap<&String, usize> = BTreeMap::new();
        for (at, column) in s.columns.iter().enumerate() {
            index.entry(column).or_insert(at);
        }
        for value in &s.values {
            count += 1;
            if count > limit {
                break 'outer;
            }
            let mut row: Vec<Option<String>> =
                if named { vec![Some(s.name.clone())] } else { Vec::new() };
            row.extend(tag_keys.iter().map(|it| s.tags.get(it).cloned()));
            row.extend(
                columns
                    .iter()
                    .map(|it| index.get(it).and_then(|at| value.get(*at).cloned().flatten())),
            );
            result.rows.push(row);
        }
    }
    result.truncated = count > limit;
    result
}

/// RFC 4180: fields split on commas, quoted ones with `""` for a quote and
/// line breaks inside; a record a line.
pub fn csv(text: &str) -> Vec<Vec<String>> {
    let mut records = Vec::new();
    let mut record: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut started_quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if quoted {
            if c == '"' {
                if chars.peek() == Some(&'"') {
                    field.push('"');
                    chars.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(c);
            }
            continue;
        }
        match c {
            '"' if field.is_empty() && !started_quoted => {
                quoted = true;
                started_quoted = true;
            }
            ',' => {
                record.push(std::mem::take(&mut field));
                started_quoted = false;
            }
            '\r' => {}
            '\n' => {
                record.push(std::mem::take(&mut field));
                records.push(std::mem::take(&mut record));
                started_quoted = false;
            }
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !record.is_empty() || started_quoted {
        record.push(field);
        records.push(record);
    }
    records
}

/// Flux's annotated CSV as one table: every column any table has, a cell
/// empty in a non-string column NULL. An `error` table is thrown.
pub fn flux(text: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
    let mut result = QueryResult::default();
    let mut columns: Vec<String> = Vec::new();
    let mut types: BTreeMap<String, String> = BTreeMap::new();
    let mut header: Option<Vec<String>> = None;
    let mut datatypes: Vec<String> = Vec::new();
    let mut count = 0;
    for record in csv(text) {
        if record.iter().all(String::is_empty) {
            header = None;
            datatypes.clear();
            continue;
        }
        if let Some(first) = record.first()
            && first.starts_with('#')
        {
            if first == "#datatype" {
                datatypes = record.clone();
            }
            continue;
        }
        let Some(names) = header.as_ref() else {
            let is_error = record.contains(&"error".to_string())
                && (record.contains(&"reference".to_string()) || record.len() <= 3);
            if !is_error {
                for (index, name) in record.iter().enumerate() {
                    if index == 0 || name == "result" || name.is_empty() {
                        continue;
                    }
                    if !columns.contains(name) {
                        columns.push(name.clone());
                    }
                    if index < datatypes.len() {
                        types.entry(name.clone()).or_insert_with(|| datatypes[index].clone());
                    }
                }
            }
            header = Some(record);
            continue;
        };
        if let Some(at) = names.iter().position(|it| it == "error")
            && (names.contains(&"reference".to_string()) || names.len() <= 3)
            && at < record.len()
            && !record[at].is_empty()
        {
            return Err(DatabaseError::failed(record[at].clone()));
        }
        count += 1;
        if count > limit {
            continue;
        }
        let mut cells: BTreeMap<&String, Option<String>> = BTreeMap::new();
        for (index, name) in names.iter().enumerate() {
            if index == 0 || index >= record.len() {
                continue;
            }
            let value = &record[index];
            let kind = types.get(name).map_or("", String::as_str);
            cells.insert(
                name,
                if value.is_empty() && kind != "string" { None } else { Some(value.clone()) },
            );
        }
        result.rows.push(columns.iter().map(|it| cells.get(it).cloned().flatten()).collect());
    }
    // A table's columns that arrive late: earlier rows NULL there.
    for row in &mut result.rows {
        row.resize(columns.len(), None);
    }
    result.types = columns.iter().map(|it| types.get(it).cloned().unwrap_or_default()).collect();
    result.columns = columns;
    result.truncated = count > limit;
    Ok(result)
}

/// A plain CSV with a header (InfluxDB 3's): empty cells NULL.
pub fn plain_csv(text: &str, limit: usize) -> QueryResult {
    let mut records = csv(text);
    let mut result = QueryResult::default();
    if records.is_empty() {
        return result;
    }
    result.columns = records.remove(0);
    result.types = vec![String::new(); result.columns.len()];
    records.retain(|it| !(it.len() == 1 && it[0].is_empty()));
    result.rows = records
        .iter()
        .take(limit)
        .map(|record| {
            (0..result.columns.len())
                .map(|at| record.get(at).filter(|it| !it.is_empty()).cloned())
                .collect()
        })
        .collect();
    result.truncated = records.len() > limit;
    result
}

/// One column's values (a Flux `_value`, InfluxQL's `name`), in order.
pub fn column(name: &str, result: &QueryResult) -> Vec<String> {
    let Some(index) = result.columns.iter().position(|it| it == name) else { return Vec::new() };
    result.rows.iter().filter_map(|row| row.get(index).cloned().flatten()).collect()
}
