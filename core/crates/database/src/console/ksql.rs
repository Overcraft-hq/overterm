//! ksqlDB's console: its own statements, ended by `;` as SQL's are, sent to
//! its REST API — a query (`SELECT`, `PRINT`) to `/query`, whose rows come a
//! line at a time, everything else to `/ksql`. Only SHOW, LIST, DESCRIBE,
//! EXPLAIN, SELECT and PRINT read. And the answers as rows. Swift's `KsqlText`.

use std::sync::LazyLock;

use overterm_masking::names;
use regex::Regex;
use serde_json::{Map, Value};

use crate::completion::{CatalogColumn, CatalogTable};
use crate::result::QueryResult;
use crate::{json, sql, units};

pub const STREAMS_SCHEMA: &str = "streams";
pub const TABLES_SCHEMA: &str = "tables";
pub const QUERIES_SCHEMA: &str = "queries";
pub const TOPICS_SCHEMA: &str = "topics";
/// How long a push query is read before it is closed, in seconds.
pub const PUSH_SECONDS: u64 = 30;
pub const READ_VERBS: [&str; 6] = ["SHOW", "LIST", "DESCRIBE", "EXPLAIN", "SELECT", "PRINT"];

pub const HELP: &str = "-- ksqlDB — statements end with ;\n--   SHOW STREAMS;  SHOW TABLES;  SHOW QUERIES;  SHOW TOPICS;  SHOW PROPERTIES;\n--   DESCRIBE <stream or table>;            its columns, formats, the queries reading and writing it\n--   SELECT * FROM <table> WHERE …;         a pull query: what it holds now\n--   SELECT * FROM <stream> EMIT CHANGES;   a push query: rows as they come — read for 30 s\n--                                          or the row limit, then closed; Stop ends it sooner\n--   PRINT '<topic>' FROM BEGINNING LIMIT 10;\n--   TERMINATE <query id>;  CREATE …;  DROP …;  INSERT …;   writes: refused on a read-only connection\n";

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

/// The statement without the comments before it, nor its `;`.
pub fn body(statement: &str) -> String {
    let mut lines: Vec<&str> = statement.split('\n').collect();
    while let Some(first) = lines.first() {
        let line = trim_blanks(first);
        if line.starts_with("--") || line.is_empty() {
            lines.remove(0);
        } else {
            break;
        }
    }
    let mut text = units::trim_space(&lines.join("\n")).to_string();
    while let Some(rest) = text.strip_suffix(';') {
        text = units::trim_space(rest).to_string();
    }
    text
}

fn words(statement: &str, count: usize) -> Vec<String> {
    body(statement)
        .split(char::is_whitespace)
        .filter(|it| !it.is_empty())
        .take(count)
        .map(String::from)
        .collect()
}

/// The first word — two for CREATE, DROP, SHOW and LIST.
pub fn verb(statement: &str) -> String {
    let first: Vec<String> = words(statement, 3).iter().map(|it| it.to_uppercase()).collect();
    let Some(verb) = first.first() else { return String::new() };
    if ["CREATE", "DROP", "SHOW", "LIST"].contains(&verb.as_str()) && first.len() > 1 {
        return if first[1] == "OR" {
            "CREATE OR REPLACE".into()
        } else {
            format!("{verb} {}", first[1])
        };
    }
    verb.clone()
}

pub fn only_reads(statement: &str) -> bool {
    words(statement, 1).first().is_some_and(|it| READ_VERBS.contains(&it.to_uppercase().as_str()))
}

/// An agent reads what a person may read on a read-only connection, a
/// statement at a time.
pub fn agent_reads(statement: &str) -> bool {
    only_reads(statement) && sql::is_one(&sql::agent_text(statement))
}

/// A query: its rows come from `/query`, a line at a time.
pub fn is_query(statement: &str) -> bool {
    let first = words(statement, 1).first().map(|it| it.to_uppercase());
    matches!(first.as_deref(), Some("SELECT" | "PRINT"))
}

/// A push query: it runs until it is closed.
pub fn is_push(statement: &str) -> bool {
    static EMIT: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"EMIT[\t\n\f\r\p{Z}]+CHANGES").expect("a pattern"));
    let upper = body(statement).to_uppercase();
    upper.starts_with("PRINT") || EMIT.is_match(&upper)
}

pub fn danger(statement: &str) -> Option<String> {
    static DELETE_TOPIC: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"DELETE[\t\n\f\r\p{Z}]+TOPIC").expect("a pattern"));
    let upper: Vec<String> = words(statement, 8).iter().map(|it| it.to_uppercase()).collect();
    let first = upper.first()?;
    if first == "TERMINATE" {
        let id = words(statement, 2).get(1).cloned().unwrap_or_else(|| "the query".into());
        return Some(if id.to_uppercase() == "ALL" {
            "TERMINATE ALL stops every persistent query: nothing they write is written until each is made again.".into()
        } else {
            format!(
                "TERMINATE stops the persistent query {id}: what it writes stops being written until it is made again."
            )
        });
    }
    if first == "DROP" {
        return Some(if DELETE_TOPIC.is_match(&body(statement).to_uppercase()) {
            "DROP … DELETE TOPIC removes it and its Kafka topic — every message in it, which can't be had back.".into()
        } else {
            "DROP removes the stream or table from ksqlDB (its topic stays); a query writing it must be terminated first.".into()
        });
    }
    None
}

/// What a statement is about: the stream or table after FROM, DESCRIBE's,
/// PRINT's topic, TERMINATE's query.
pub fn subject(statement: &str) -> Option<String> {
    let text = body(statement);
    let all: Vec<&str> = text.split(char::is_whitespace).filter(|it| !it.is_empty()).collect();
    let upper: Vec<String> = all.iter().map(|it| it.to_uppercase()).collect();
    let after = |word: &str| {
        let at = upper.iter().position(|it| it == word)?;
        all.get(at + 1)
            .map(|it| it.trim_matches(|c| matches!(c, '\'' | '`' | '"' | ';' | ',')).to_string())
    };
    match upper.first().map(String::as_str) {
        Some("SELECT") => after("FROM"),
        Some("DESCRIBE") => {
            if upper.len() > 1 && upper[1] == "EXTENDED" {
                after("EXTENDED")
            } else {
                after("DESCRIBE")
            }
        }
        Some("PRINT") => after("PRINT"),
        Some("TERMINATE" | "EXPLAIN") => all.get(1).map(|it| it.trim_matches(';').to_string()),
        _ => None,
    }
}

/// A name as ksqlDB reads it: bare when it is an upper-case word, else in backticks.
pub fn identifier(name: &str) -> String {
    static PLAIN: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A[A-Z_][A-Z0-9_]*\z").expect("a pattern"));
    if PLAIN.is_match(name) { name.into() } else { format!("`{}`", name.replace('`', "``")) }
}

/// What the panel's "Select Top" runs for a tree's row.
pub fn browse(table: &CatalogTable, limit: usize) -> Option<String> {
    Some(match table.schema.as_str() {
        STREAMS_SCHEMA => {
            format!("SELECT * FROM {} EMIT CHANGES LIMIT {limit};", identifier(&table.name))
        }
        TABLES_SCHEMA => format!("SELECT * FROM {} LIMIT {limit};", identifier(&table.name)),
        QUERIES_SCHEMA => format!("EXPLAIN {};", table.name),
        TOPICS_SCHEMA => format!(
            "PRINT '{}' FROM BEGINNING LIMIT {};",
            table.name.replace('\'', "''"),
            limit.min(100)
        ),
        _ => return None,
    })
}

/// The folder's SHOW.
pub fn show(schema: &str) -> Option<String> {
    [STREAMS_SCHEMA, TABLES_SCHEMA, QUERIES_SCHEMA, TOPICS_SCHEMA]
        .contains(&schema)
        .then(|| format!("SHOW {};", schema.to_uppercase()))
}

/// The tree's menu item for `browse`.
pub fn browse_title(table: &CatalogTable) -> String {
    match table.schema.as_str() {
        STREAMS_SCHEMA => format!("Push Query ({PUSH_SECONDS} s, 100 rows)"),
        TABLES_SCHEMA => "Pull Query (100 rows)".into(),
        QUERIES_SCHEMA => "Explain".into(),
        _ => "Print 100 from the Beginning".into(),
    }
}

// MARK: /ksql's answers

/// Why an answer couldn't be read, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem(pub String);

fn parsed(data: &[u8]) -> Result<Value, Problem> {
    serde_json::from_slice(data).map_err(|_| {
        Problem(format!(
            "ksqlDB's answer wasn't JSON: {}",
            String::from_utf8_lossy(&data[..data.len().min(200)])
        ))
    })
}

fn text(value: Option<&Value>) -> Option<String> {
    value.and_then(json::text)
}

fn strings_joined(value: Option<&Value>) -> Option<String> {
    let items = value?.as_array()?;
    items
        .iter()
        .map(|it| it.as_str().map(String::from))
        .collect::<Option<Vec<_>>>()
        .map(|it| it.join(", "))
}

fn entities(answer: &Value) -> Vec<&Map<String, Value>> {
    match answer {
        Value::Array(items) if items.iter().all(Value::is_object) => {
            items.iter().filter_map(Value::as_object).collect()
        }
        Value::Object(object) => vec![object],
        _ => Vec::new(),
    }
}

fn objects<'a>(entity: &'a Map<String, Value>, key: &str) -> Vec<&'a Map<String, Value>> {
    match entity.get(key) {
        Some(Value::Array(items)) if items.iter().all(Value::is_object) => {
            items.iter().filter_map(Value::as_object).collect()
        }
        _ => Vec::new(),
    }
}

fn table(columns: &[&str], types: &[&str], rows: Vec<Vec<Option<String>>>) -> QueryResult {
    QueryResult {
        columns: columns.iter().map(|it| it.to_string()).collect(),
        types: types.iter().map(|it| it.to_string()).collect(),
        rows,
        ..QueryResult::default()
    }
}

fn by_name(mut rows: Vec<Vec<Option<String>>>) -> Vec<Vec<Option<String>>> {
    rows.sort_by(|a, b| a[0].clone().unwrap_or_default().cmp(&b[0].clone().unwrap_or_default()));
    rows
}

/// `/ksql`'s answer — a list of one entity a statement — as rows.
pub fn result(data: &[u8]) -> Result<QueryResult, Problem> {
    let answer = parsed(data)?;
    let all = entities(&answer);
    let Some(last) = all.last() else { return Ok(QueryResult::said("Done.")) };
    let mut result = entity(last)?;
    let warnings: Vec<String> = all
        .iter()
        .flat_map(|it| objects(it, "warnings"))
        .filter_map(|it| it.get("message").and_then(Value::as_str).map(String::from))
        .collect();
    if !warnings.is_empty() {
        let mut parts: Vec<String> = result.message.clone().into_iter().collect();
        parts.extend(warnings);
        result.message = Some(parts.join(" "));
    }
    Ok(result)
}

fn field(field: &Map<String, Value>) -> Vec<Option<String>> {
    let schema = field.get("schema").and_then(Value::as_object);
    let key = field
        .get("type")
        .and_then(Value::as_str)
        .map_or("", |it| if it == "KEY" { "key" } else { "" });
    vec![text(field.get("name")), text(schema.and_then(|it| it.get("type"))), Some(key.to_string())]
}

fn state_count(value: Option<&Value>) -> Option<String> {
    let counts = value?.as_object().filter(|it| !it.is_empty())?;
    let mut keys: Vec<&String> = counts.keys().collect();
    keys.sort();
    Some(
        keys.iter()
            .map(|key| format!("{key} {}", json::text(&counts[*key]).unwrap_or_default()))
            .collect::<Vec<_>>()
            .join(", "),
    )
}

fn entity(entity: &Map<String, Value>) -> Result<QueryResult, Problem> {
    let kind = entity.get("@type").and_then(Value::as_str).unwrap_or_default();
    let strings = |count: usize| vec!["string"; count];
    Ok(match kind {
        "statement_error" | "generic_error" => {
            return Err(Problem(
                entity
                    .get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("ksqlDB refused it.")
                    .to_string(),
            ));
        }
        "streams" | "tables" => {
            let rows = objects(entity, kind)
                .iter()
                .map(|it| {
                    vec![
                        text(it.get("name")),
                        text(it.get("topic")),
                        text(it.get("keyFormat")),
                        text(it.get("valueFormat")),
                        text(it.get("isWindowed")),
                    ]
                })
                .collect();
            table(
                &["name", "topic", "key format", "value format", "windowed"],
                &strings(5),
                by_name(rows),
            )
        }
        "queries" => {
            let rows = objects(entity, "queries")
                .iter()
                .map(|q| {
                    vec![
                        text(q.get("id")),
                        text(q.get("queryType")),
                        text(q.get("state")).or_else(|| state_count(q.get("statusCount"))),
                        strings_joined(q.get("sinks")),
                        strings_joined(q.get("sinkKafkaTopics")),
                        text(q.get("queryString")),
                    ]
                })
                .collect();
            table(&["id", "type", "state", "sinks", "sink topics", "query"], &strings(6), rows)
        }
        "kafka_topics" | "kafka_topics_extended" => {
            let rows = objects(entity, "topics")
                .iter()
                .map(|t| {
                    let replicas: Vec<String> = t
                        .get("replicaInfo")
                        .and_then(Value::as_array)
                        .map(|it| it.iter().filter_map(json::text).collect())
                        .unwrap_or_default();
                    vec![
                        text(t.get("name")),
                        Some(replicas.len().to_string()),
                        Some(replicas.join(", ")),
                    ]
                })
                .collect();
            table(&["topic", "partitions", "replicas"], &["string", "int", "string"], by_name(rows))
        }
        "properties" => {
            let rows = objects(entity, "properties")
                .iter()
                .map(|p| {
                    let name = text(p.get("name")).unwrap_or_default();
                    let value = text(p.get("value")).map(|it| {
                        if names::is_secret_column(&name) {
                            names::mask(&it)
                        } else {
                            names::mask_url(&it)
                        }
                    });
                    vec![Some(name), text(p.get("scope")), value]
                })
                .collect();
            table(&["property", "scope", "value"], &strings(3), rows)
        }
        "sourceDescription" => describe(
            entity.get("sourceDescription").and_then(Value::as_object).unwrap_or(&Map::new()),
        ),
        "queryDescription" => {
            let empty = Map::new();
            let q = entity.get("queryDescription").and_then(Value::as_object).unwrap_or(&empty);
            let fields = objects(q, "fields").into_iter().map(field).collect();
            let parts: Vec<String> = [
                text(q.get("id")).map(|it| format!("Query {it}")),
                text(q.get("state")),
                text(q.get("statementText")),
                strings_joined(q.get("sources")).map(|it| format!("reads {it}")),
                strings_joined(q.get("sinks")).map(|it| format!("writes {it}")),
            ]
            .into_iter()
            .flatten()
            .collect();
            let mut result = table(&["column", "type", "key"], &strings(3), fields);
            result.message = Some(parts.join(" · "));
            result
        }
        "currentStatus" => {
            let status = entity.get("commandStatus").and_then(Value::as_object);
            QueryResult::said(
                text(status.and_then(|it| it.get("message")))
                    .or_else(|| text(status.and_then(|it| it.get("status"))))
                    .unwrap_or_else(|| "Done.".into()),
            )
        }
        "function_names" => {
            let rows = objects(entity, "functions")
                .iter()
                .map(|it| {
                    vec![text(it.get("name")), text(it.get("category")), text(it.get("type"))]
                })
                .collect();
            table(&["function", "category", "type"], &strings(3), rows)
        }
        _ => {
            let mut keys: Vec<&String> = entity
                .keys()
                .filter(|it| !["@type", "statementText", "warnings"].contains(&it.as_str()))
                .collect();
            keys.sort();
            table(
                &["key", "value"],
                &strings(2),
                keys.iter()
                    .map(|key| vec![Some((*key).clone()), json::text(&entity[*key])])
                    .collect(),
            )
        }
    })
}

/// DESCRIBE: its columns as rows, the rest said.
fn describe(source: &Map<String, Value>) -> QueryResult {
    let fields = objects(source, "fields").into_iter().map(field).collect();
    let ids = |key: &str| -> Vec<String> {
        objects(source, key)
            .iter()
            .filter_map(|it| it.get("id").and_then(Value::as_str).map(String::from))
            .collect()
    };
    let (reads, writes) = (ids("readQueries"), ids("writeQueries"));
    let mut said = format!(
        "{} {}",
        text(source.get("type")).unwrap_or_else(|| "SOURCE".into()),
        text(source.get("name")).unwrap_or_default()
    );
    if let Some(topic) = text(source.get("topic")) {
        said.push_str(&format!(" on topic {topic}"));
    }
    let formats: Vec<String> = [text(source.get("keyFormat")), text(source.get("valueFormat"))]
        .into_iter()
        .flatten()
        .collect();
    if !formats.is_empty() {
        let value = formats.get(1).map(|it| format!(", value {it}")).unwrap_or_default();
        said.push_str(&format!(" (key {}{value})", formats[0]));
    }
    if !reads.is_empty() {
        said.push_str(&format!("; read by {}", reads.join(", ")));
    }
    if !writes.is_empty() {
        said.push_str(&format!("; written by {}", writes.join(", ")));
    }
    let mut result = table(&["column", "type", "key"], &["string", "string", "string"], fields);
    result.message = Some(format!("{said}."));
    result
}

/// SHOW STREAMS/TABLES as the tree's rows.
pub fn source_tables(data: &[u8], schema: &str) -> Result<Vec<CatalogTable>, Problem> {
    Ok(result(data)?
        .rows
        .into_iter()
        .filter_map(|row| {
            let name = row.first().cloned().flatten()?;
            let detail = [row.get(1).cloned().flatten(), row.get(3).cloned().flatten()]
                .into_iter()
                .flatten()
                .collect::<Vec<_>>()
                .join(" · ");
            Some(CatalogTable {
                schema: schema.into(),
                name,
                is_view: schema == TABLES_SCHEMA,
                detail: (!detail.is_empty()).then_some(detail),
            })
        })
        .collect())
}

pub fn query_tables(data: &[u8]) -> Result<Vec<CatalogTable>, Problem> {
    Ok(result(data)?
        .rows
        .into_iter()
        .filter_map(|row| {
            let id = row.first().cloned().flatten()?;
            let detail = [
                row.get(2).cloned().flatten(),
                row.get(3).cloned().flatten().map(|it| format!("→ {it}")),
            ]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
            Some(CatalogTable {
                schema: QUERIES_SCHEMA.into(),
                name: id,
                is_view: false,
                detail: (!detail.is_empty()).then_some(detail),
            })
        })
        .collect())
}

pub fn topic_tables(data: &[u8]) -> Result<Vec<CatalogTable>, Problem> {
    Ok(result(data)?
        .rows
        .into_iter()
        .filter_map(|row| {
            let name = row.first().cloned().flatten()?;
            let partitions = row.get(1).cloned().flatten().unwrap_or_else(|| "0".into());
            Some(CatalogTable {
                schema: TOPICS_SCHEMA.into(),
                name,
                is_view: false,
                detail: Some(format!("{partitions} partitions")),
            })
        })
        .collect())
}

/// SHOW STREAMS EXTENDED / SHOW TABLES EXTENDED: every source's columns.
pub fn source_columns(data: &[u8]) -> Result<Vec<CatalogColumn>, Problem> {
    let answer = parsed(data)?;
    let entities: Vec<&Map<String, Value>> = match &answer {
        Value::Array(items) if items.iter().all(Value::is_object) => {
            items.iter().filter_map(Value::as_object).collect()
        }
        _ => Vec::new(),
    };
    let mut out = Vec::new();
    for entity in entities {
        for source in objects(entity, "sourceDescriptions") {
            let Some(name) = source.get("name").and_then(Value::as_str) else { continue };
            for f in objects(source, "fields").into_iter().map(field) {
                let Some(column) = f[0].clone() else { continue };
                let kind = f[1]
                    .clone()
                    .map(|it| if f[2].as_deref() == Some("key") { format!("{it} KEY") } else { it })
                    .unwrap_or_default();
                out.push(CatalogColumn { table: name.into(), name: column, kind, nullable: true });
            }
        }
    }
    Ok(out)
}

// MARK: /query's lines

/// One line of a `/query` answer, which streams a JSON list an element a line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum QueryLine {
    Header {
        query_id: Option<String>,
        columns: Vec<String>,
        types: Vec<String>,
    },
    Row(Vec<Option<String>>),
    End(String),
    Error(String),
    /// PRINT's lines are text.
    Text(String),
}

pub fn query_line(raw: &str) -> Option<QueryLine> {
    let mut line = units::trim_space(raw).to_string();
    if line.starts_with('[') {
        line.remove(0);
    }
    if line.ends_with(']') {
        line.pop();
    }
    if line.ends_with(',') {
        line.pop();
    }
    let line = trim_blanks(&line).to_string();
    if line.is_empty() {
        return None;
    }
    let object =
        match line.starts_with('{').then(|| serde_json::from_str::<Value>(&line).ok()).flatten() {
            Some(Value::Object(object)) => object,
            _ => return Some(QueryLine::Text(line)),
        };
    if let Some(header) = object.get("header").and_then(Value::as_object) {
        let columns =
            schema_columns(header.get("schema").and_then(Value::as_str).unwrap_or_default());
        return Some(QueryLine::Header {
            query_id: header.get("queryId").and_then(Value::as_str).map(String::from),
            columns: columns.iter().map(|it| it.0.clone()).collect(),
            types: columns.iter().map(|it| it.1.clone()).collect(),
        });
    }
    if let Some(row) = object.get("row").and_then(Value::as_object) {
        return Some(QueryLine::Row(
            row.get("columns")
                .and_then(Value::as_array)
                .map(|it| it.iter().map(json::text).collect())
                .unwrap_or_default(),
        ));
    }
    if let Some(end) = object.get("finalMessage").and_then(Value::as_str) {
        return Some(QueryLine::End(end.into()));
    }
    if let Some(error) = object.get("errorMessage").and_then(Value::as_object) {
        return Some(QueryLine::Error(
            text(error.get("message")).unwrap_or_else(|| "ksqlDB stopped the query.".into()),
        ));
    }
    if object.contains_key("@type")
        && let Some(message) = object.get("message").and_then(Value::as_str)
    {
        return Some(QueryLine::Error(message.into()));
    }
    Some(QueryLine::Text(line))
}

/// A header's schema — "`ID` BIGINT KEY, `NAME` STRING, …" — as columns.
pub fn schema_columns(schema: &str) -> Vec<(String, String)> {
    let mut parts: Vec<String> = Vec::new();
    let mut depth = 0i64;
    let mut current = String::new();
    let mut in_name = false;
    for c in schema.chars() {
        if c == '`' {
            in_name = !in_name;
        }
        if !in_name {
            if c == '<' || c == '(' {
                depth += 1;
            }
            if c == '>' || c == ')' {
                depth -= 1;
            }
            if c == ',' && depth == 0 {
                parts.push(std::mem::take(&mut current));
                continue;
            }
        }
        current.push(c);
    }
    if !trim_blanks(&current).is_empty() {
        parts.push(current);
    }
    parts
        .iter()
        .map(|part| {
            let part = trim_blanks(part);
            if let Some(rest) = part.strip_prefix('`')
                && let Some(close) = rest.find('`')
            {
                return (rest[..close].to_string(), trim_blanks(&rest[close + 1..]).to_string());
            }
            let name: String = part.chars().take_while(|c| !c.is_whitespace()).collect();
            let rest = trim_blanks(&part[name.len()..]).to_string();
            (name, rest)
        })
        .collect()
}
