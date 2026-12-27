//! DynamoDB's console: PartiQL, a statement a `;` as SQL splits them; only
//! SELECT reads, a DELETE or UPDATE without WHERE is said before it runs. And
//! DynamoDB's typed values (`{"S": "a"}`, `{"N": "1"}`, `{"M": {…}}`) as the
//! grid shows them. Swift's `DynamoText` and `DynamoItems`.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};

use crate::completion::CatalogColumn;
use crate::{json, sql};

pub fn only_reads(statement: &str) -> bool {
    sql::verb(statement) == "SELECT"
}

pub fn agent_reads(statement: &str) -> bool {
    only_reads(statement) && (sql::reads_alike(statement) || sql::agent_reads(statement))
}

static WHERE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\bWHERE\b").expect("a pattern"));

pub fn danger(statement: &str) -> Option<String> {
    let verb = sql::verb(statement);
    if verb != "DELETE" && verb != "UPDATE"
        || WHERE.is_match(&sql::stripped(statement).to_uppercase())
    {
        return None;
    }
    Some(format!(
        "It has no WHERE: every item of the table is {}.",
        if verb == "DELETE" { "deleted" } else { "changed" }
    ))
}

static SUBJECT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i)\b(?:FROM|UPDATE|INTO)[\t\n\f\r\p{Z}]+(?:"((?:[^"]|"")+)"|([A-Za-z0-9_.\-]+))"#,
    )
    .expect("a pattern")
});

/// Its table: `FROM "orders"."byUser"` → orders (the index after the dot).
pub fn subject(statement: &str) -> Option<String> {
    let found = SUBJECT.captures(statement)?;
    if let Some(quoted) = found.get(1) {
        return Some(quoted.as_str().replace("\"\"", "\""));
    }
    let bare = found.get(2)?.as_str();
    Some(bare.split('.').find(|it| !it.is_empty()).unwrap_or(bare).to_string())
}

/// `"orders"` — PartiQL quotes a name with double quotes.
pub fn quote(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// The panel's Select Top: PartiQL has no LIMIT — the driver stops at the row limit.
pub fn browse(table: &str) -> String {
    format!("SELECT * FROM {}", quote(table))
}

fn first(value: &Map<String, Value>) -> Option<(&String, &Value)> {
    value.iter().next()
}

/// A value as text: S and N as written, B as its base64, BOOL as a word, NULL
/// as NULL; sets, lists and maps as JSON.
pub fn text(value: &Map<String, Value>) -> Option<String> {
    let (kind, inner) = first(value)?;
    match kind.as_str() {
        "S" | "N" | "B" => inner.as_str().map(String::from),
        "BOOL" => inner.as_bool().map(|it| if it { "true" } else { "false" }.to_string()),
        "NULL" => None,
        _ => Some(to_json(value)),
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::new();
    json::quote(&mut out, text, false);
    out
}

static NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\A-?(0|[1-9][0-9]*)(\.[0-9]+)?([eE][+-]?[0-9]+)?\z").expect("a pattern")
});

/// A DynamoDB number as JSON writes one; one JSON can't read, quoted.
fn number(text: &str) -> String {
    if NUMBER.is_match(text) { text.to_string() } else { quoted(text) }
}

fn strings(value: &Value) -> Vec<String> {
    value
        .as_array()
        .map(|it| it.iter().filter_map(Value::as_str).map(String::from).collect())
        .unwrap_or_default()
}

/// A value as plain JSON: numbers as numbers, binary as its base64, sets as
/// arrays, maps' keys sorted.
pub fn to_json(value: &Map<String, Value>) -> String {
    let Some((kind, inner)) = first(value) else { return "null".into() };
    match kind.as_str() {
        "S" | "B" => quoted(inner.as_str().unwrap_or_default()),
        "N" => number(inner.as_str().unwrap_or_default()),
        "BOOL" => if inner.as_bool() == Some(true) { "true" } else { "false" }.into(),
        "NULL" => "null".into(),
        "SS" | "BS" => format!(
            "[{}]",
            strings(inner).iter().map(|it| quoted(it)).collect::<Vec<_>>().join(",")
        ),
        "NS" => format!(
            "[{}]",
            strings(inner).iter().map(|it| number(it)).collect::<Vec<_>>().join(",")
        ),
        "L" => {
            let items: Vec<String> = inner
                .as_array()
                .map(|it| it.iter().filter_map(Value::as_object).map(to_json).collect())
                .unwrap_or_default();
            format!("[{}]", items.join(","))
        }
        "M" => {
            let map: BTreeMap<&String, &Map<String, Value>> = inner
                .as_object()
                .map(|it| {
                    it.iter().filter_map(|(key, value)| Some((key, value.as_object()?))).collect()
                })
                .unwrap_or_default();
            let mut keys: Vec<&&String> = map.keys().collect();
            keys.sort();
            format!(
                "{{{}}}",
                keys.iter()
                    .map(|key| format!("{}:{}", quoted(key), to_json(map[**key])))
                    .collect::<Vec<_>>()
                    .join(",")
            )
        }
        _ => json::text(inner).map_or("null".into(), |it| quoted(&it)),
    }
}

/// Items as rows: the table's keys first (partition then sort), then every
/// other attribute any item has, by name; a column's type the letter its first
/// value has. An attribute an item lacks is NULL.
pub fn rows(
    items: &[Map<String, Value>],
    keys: &[String],
) -> (Vec<String>, Vec<String>, Vec<Vec<Option<String>>>) {
    let names: BTreeSet<&String> = items.iter().flat_map(|it| it.keys()).collect();
    let mut columns: Vec<String> = keys.iter().filter(|it| names.contains(it)).cloned().collect();
    let mut rest: Vec<&String> = names.into_iter().filter(|it| !keys.contains(it)).collect();
    rest.sort();
    columns.extend(rest.into_iter().cloned());
    let mut types = vec![String::new(); columns.len()];
    let mut rows = Vec::new();
    for item in items {
        let mut row = Vec::with_capacity(columns.len());
        for (index, name) in columns.iter().enumerate() {
            let Some(value) = item.get(name).and_then(Value::as_object) else {
                row.push(None);
                continue;
            };
            if let Some(kind) = value.keys().next().filter(|it| *it != "NULL") {
                // Several types: an edit reads the value from its JSON.
                if types[index].is_empty() {
                    types[index] = kind.clone();
                } else if types[index] != *kind {
                    types[index] = "mixed".into();
                }
            }
            row.push(text(value));
        }
        rows.push(row);
    }
    (columns, types, rows)
}

/// AWS's error type without its namespace, and its message.
pub fn error_type(data: &[u8]) -> Option<(String, String)> {
    let object: Map<String, Value> = serde_json::from_slice(data).ok()?;
    let raw = object.get("__type")?.as_str()?;
    let kind = raw.split('#').filter(|it| !it.is_empty()).next_back().unwrap_or(raw).to_string();
    let message = object
        .get("message")
        .or_else(|| object.get("Message"))
        .and_then(Value::as_str)
        .map_or(kind.clone(), String::from);
    Some((kind, message))
}

/// An error in words — the credentials' kinds said as what to do.
pub fn explain(kind: &str, message: &str) -> String {
    match kind {
        "UnrecognizedClientException" => format!("AWS doesn't know this access key ({message}) — check it, or the profile."),
        "InvalidSignatureException" => "The secret key doesn't match the access key — Edit Connection to enter it again.".into(),
        "ExpiredTokenException" | "ExpiredToken" => {
            "The session's credentials have expired — sign in again (aws sso login, or refresh the profile).".into()
        }
        "MissingAuthenticationTokenException" => "No credentials were sent — an access key, or an AWS profile.".into(),
        _ => message.into(),
    }
}

fn key_schema(schema: Option<&Value>) -> Vec<(String, String)> {
    let mut keys: Vec<(String, String)> = schema
        .and_then(Value::as_array)
        .map(|it| {
            it.iter()
                .filter_map(|key| {
                    let name = key.get("AttributeName")?.as_str()?;
                    Some((
                        name.to_string(),
                        key.get("KeyType").and_then(Value::as_str).unwrap_or_default().to_string(),
                    ))
                })
                .collect()
        })
        .unwrap_or_default();
    keys.sort_by(|a, b| {
        if a.1 == "HASH" && b.1 != "HASH" {
            std::cmp::Ordering::Less
        } else if b.1 == "HASH" && a.1 != "HASH" {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
    keys
}

/// A table's description as the tree's columns: its keys with their types,
/// then each index with its keys.
pub fn columns(table: &str, description: &Map<String, Value>) -> Vec<CatalogColumn> {
    let mut definitions: BTreeMap<String, String> = BTreeMap::new();
    for definition in
        description.get("AttributeDefinitions").and_then(Value::as_array).into_iter().flatten()
    {
        if let (Some(name), Some(kind)) = (
            definition.get("AttributeName").and_then(Value::as_str),
            definition.get("AttributeType").and_then(Value::as_str),
        ) {
            definitions.entry(name.to_string()).or_insert_with(|| kind.to_string());
        }
    }
    let mut out: Vec<CatalogColumn> = key_schema(description.get("KeySchema"))
        .into_iter()
        .map(|(name, role)| CatalogColumn {
            table: table.to_string(),
            kind: format!(
                "{} · {}",
                definitions.get(&name).map_or("?", String::as_str),
                if role == "HASH" { "partition key" } else { "sort key" }
            ),
            name,
            nullable: false,
        })
        .collect();
    for (field, label) in [("GlobalSecondaryIndexes", "GSI"), ("LocalSecondaryIndexes", "LSI")] {
        for index in description.get(field).and_then(Value::as_array).into_iter().flatten() {
            let Some(name) = index.get("IndexName").and_then(Value::as_str) else { continue };
            let on = key_schema(index.get("KeySchema"))
                .into_iter()
                .map(|it| it.0)
                .collect::<Vec<_>>()
                .join(", ");
            out.push(CatalogColumn {
                table: table.to_string(),
                name: name.to_string(),
                kind: format!("{label} · {on}"),
                nullable: true,
            });
        }
    }
    out
}

/// Partition key, then sort key.
pub fn key_names(description: &Map<String, Value>) -> Vec<String> {
    key_schema(description.get("KeySchema")).into_iter().map(|it| it.0).collect()
}

/// AWS's own endpoint, not DynamoDB Local or another.
pub fn is_aws(host: &str) -> bool {
    let host = host.to_lowercase();
    host.ends_with(".amazonaws.com")
        || host.ends_with(".amazonaws.com.cn")
        || host.ends_with(".api.aws")
}

/// A region's endpoint.
pub fn endpoint(region: &str) -> String {
    format!(
        "dynamodb.{}.amazonaws.com{}",
        if region.is_empty() { "us-east-1" } else { region },
        if region.starts_with("cn-") { ".cn" } else { "" }
    )
}
