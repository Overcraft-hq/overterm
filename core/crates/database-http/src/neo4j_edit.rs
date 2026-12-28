//! A label's nodes edited (Swift's `Neo4jEdits`): `MATCH (n:Label) [WHERE …]
//! RETURN n …` shown as rows of their properties ([`flatten`]), each found
//! again by its `elementId`; a cell written as the type the catalog has seen
//! for its property, NULL as REMOVE; a node added with CREATE, deleted with
//! DETACH DELETE (its relationships with it — said). Pure.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use overterm_database::console::cypher;
use overterm_database::dialect::CellValue;
use overterm_database::editing::{EditRefusal, EditStatement, EditableResult, PendingEdits};
use overterm_database::number;
use overterm_database::result::QueryResult;
use regex::Regex;
use serde_json::{Map, Value};

use crate::http;

pub const REFUSAL: &str = "Nodes are edited in MATCH (n:Label) [WHERE …] RETURN n [ORDER BY …] [SKIP …] [LIMIT …] — one label, the node itself returned.";

/// What DETACH DELETE's confirmation says beside it.
pub const DETACH_NOTE: &str = "DETACH DELETE deletes a node's relationships with it.";

/// The statement whose nodes are edited: its variable, its label, and
/// `:use db`'s database.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeQuery {
    pub variable: String,
    pub label: String,
    pub database: Option<String>,
}

/// The key column's name in a flattened result.
pub fn key_column(variable: &str) -> String {
    format!("elementId({variable})")
}

/// Swift's `CharacterSet.whitespacesAndNewlines`, trimmed.
fn trim_space(text: &str) -> &str {
    text.trim_matches(char::is_whitespace)
}

/// Swift's `CharacterSet.whitespaces`: a line's blanks, not its end.
fn trim_blanks(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == '\t'
            || (c.is_whitespace()
                && !matches!(
                    c,
                    '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                ))
    })
}

/// `MATCH (n:Label) [WHERE …] RETURN n [ORDER BY …] [SKIP …] [LIMIT …]`, and
/// nothing that makes its rows something else; `None` for anything else.
pub fn node_query(statement: &str) -> Option<NodeQuery> {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?s)^\s*MATCH\s*\(\s*(\w+)\s*:\s*(\w+|\s*X+)\s*(\{[^}]*\})?\s*\)\s*(WHERE\s(.*?))?\s*RETURN\s+(\w+)\s*(ORDER\s+BY\s(.*?))?\s*(SKIP\s+\S+\s*)?(LIMIT\s+\S+\s*)?;?\s*$")
            .expect("a pattern")
    });
    static OTHER: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\b(MATCH|OPTIONAL|WITH|UNWIND|CALL|UNION|RETURN|CREATE|MERGE|SET|DELETE|DETACH|REMOVE|FOREACH|LOAD|USE)\b")
            .expect("a pattern")
    });
    static OPERATOR: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\b(STARTS|ENDS)\s+WITH\b").expect("a pattern"));
    static VARIABLE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^MATCH\s*\(\s*(\w+)").expect("a pattern"));
    let used = cypher::use_database(statement);
    let body = used.as_ref().map_or(statement, |it| it.1.as_str());
    let upper = cypher::stripped(body);
    let found = PATTERN.captures(&upper)?;
    let group = |at: usize| found.get(at).map(|it| it.as_str());
    if group(1) != group(6) {
        return None;
    }
    // STARTS WITH and ENDS WITH are operators, not WITH clauses.
    for clause in [group(5), group(8)].into_iter().flatten() {
        if OTHER.is_match(&OPERATOR.replace_all(clause, " ")) {
            return None;
        }
    }
    // The variable as written (stripped is upper-cased), the label as named.
    let original = trim_space(body);
    let variable = VARIABLE.captures(original)?.get(1)?.as_str().to_string();
    let label = cypher::subject(body)?;
    Some(NodeQuery { variable, label, database: used.map(|it| it.0) })
}

/// A JSON value's type as the rows say it.
pub fn json_type(value: &Value) -> &'static str {
    match value {
        Value::String(_) => "String",
        Value::Bool(_) => "Boolean",
        Value::Number(number) if number.is_f64() => "Float",
        Value::Number(_) => "Integer",
        Value::Array(_) => "List",
        Value::Object(_) => "Map",
        Value::Null => "?",
    }
}

/// A one-column answer whose every value is a node with an elementId, as
/// rows: `elementId(n)`, then each property (sorted). Either API's answer;
/// `None` for anything else, so it is shown as it was.
pub fn flatten(data: &[u8], variable: &str, limit: usize) -> Option<QueryResult> {
    let object: Map<String, Value> = serde_json::from_slice(data).ok()?;
    if object.get("errors").and_then(Value::as_array).is_some_and(|it| !it.is_empty()) {
        return None;
    }
    let mut nodes: Vec<(String, Map<String, Value>)> = Vec::new();
    let total;
    let one_column = |columns: Option<&Value>| {
        columns
            .and_then(Value::as_array)
            .is_some_and(|it| it.len() == 1 && it[0].as_str() == Some(variable))
    };
    if let Some(query) = object.get("data").and_then(Value::as_object) {
        if !one_column(query.get("fields")) {
            return None;
        }
        let values = query.get("values").and_then(Value::as_array).cloned().unwrap_or_default();
        total = values.len();
        for row in values.iter().take(limit) {
            let row = row.as_array()?;
            let node = (row.len() == 1).then(|| row[0].as_object()).flatten()?;
            node.get("labels")?;
            let id = node.get("elementId")?.as_str()?;
            let properties =
                node.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
            nodes.push((id.to_string(), properties));
        }
    } else {
        let result = object.get("results")?.as_array()?.last()?.as_object()?;
        if !one_column(result.get("columns")) {
            return None;
        }
        let data = result.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
        total = data.len();
        for entry in data.iter().take(limit) {
            let row = entry.get("row")?.as_array()?;
            if row.len() != 1 {
                return None;
            }
            let meta = entry.get("meta")?.as_array()?.first()?.as_object()?;
            if meta.get("type").and_then(Value::as_str) != Some("node") {
                return None;
            }
            let id = meta.get("elementId")?.as_str()?;
            nodes.push((id.to_string(), row[0].as_object().cloned().unwrap_or_default()));
        }
    }
    if nodes.is_empty() {
        return None;
    }
    let key = key_column(variable);
    let names: BTreeSet<&String> = nodes.iter().flat_map(|it| it.1.keys()).collect();
    if names.contains(&key) {
        return None;
    }
    let columns =
        std::iter::once(key.clone()).chain(names.iter().map(|it| (*it).clone())).collect();
    let types = std::iter::once("elementId".to_string())
        .chain(names.iter().map(|name| {
            let kinds: BTreeSet<&str> =
                nodes.iter().filter_map(|it| it.1.get(*name)).map(json_type).collect();
            if kinds.len() == 1 {
                kinds.into_iter().next().unwrap_or_default().to_string()
            } else {
                "mixed".to_string()
            }
        }))
        .collect();
    let rows = nodes
        .iter()
        .map(|(id, properties)| {
            std::iter::once(Some(id.clone()))
                .chain(names.iter().map(|name| http::text(properties.get(*name))))
                .collect()
        })
        .collect();
    Some(QueryResult { columns, types, rows, truncated: total > limit, ..QueryResult::default() })
}

/// `nodeTypeProperties`' rows for a label: each property's types on the
/// nodes that have it (whatever their other labels).
pub fn types(rows: &[Map<String, Value>], label: &str) -> BTreeMap<String, Vec<String>> {
    let mut types: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for row in rows {
        let Some(labels) = row.get("nodeLabels").and_then(Value::as_array) else { continue };
        let labels: Option<Vec<&str>> = labels.iter().map(Value::as_str).collect();
        let Some(labels) = labels else { continue };
        let Some(property) = row.get("propertyName").and_then(Value::as_str) else { continue };
        if !labels.contains(&label) {
            continue;
        }
        let listed: Vec<&str> = row
            .get("propertyTypes")
            .and_then(Value::as_array)
            .and_then(|it| it.iter().map(Value::as_str).collect::<Option<Vec<&str>>>())
            .unwrap_or_default();
        for kind in listed {
            let known = types.entry(property.to_string()).or_default();
            if !known.iter().any(|it| it == kind) {
                known.push(kind.to_string());
            }
        }
    }
    types
}

/// What a cell of the property is written as: one simple type — String,
/// Long, Double, Boolean, or a list of one — else `None` (a date, a point,
/// several types: not edited, its text isn't its value).
pub fn writable(types: Option<&Vec<String>>) -> Option<String> {
    let types = types?;
    let [kind] = types.as_slice() else { return None };
    let short = kind.strip_suffix("Value").unwrap_or(kind);
    const SIMPLE: [&str; 10] = [
        "String",
        "Long",
        "Double",
        "Boolean",
        "StringArray",
        "LongArray",
        "DoubleArray",
        "BooleanArray",
        "Integer",
        "Float",
    ];
    SIMPLE.contains(&short).then(|| short.to_string())
}

/// A Cypher string literal: `'it\'s'`, backslashes doubled.
pub fn string(text: &str) -> String {
    format!("'{}'", text.replace('\\', "\\\\").replace('\'', "\\'"))
}

/// A property name: bare when it can be, else in backticks.
pub fn property(name: &str) -> String {
    cypher::name(name)
}

/// A cell's text as a literal of its property's type.
pub fn literal(text: &str, kind: &str, name: &str) -> Result<String, EditRefusal> {
    let refuse =
        |what: &str| EditRefusal::Said(format!("“{text}” isn't {what} — {name} holds {what}s."));
    match kind {
        "String" => Ok(string(text)),
        "Long" | "Integer" => trim_blanks(text)
            .parse::<i64>()
            .map(|it| it.to_string())
            .map_err(|_| refuse("an integer")),
        "Double" | "Float" => match number::double(trim_blanks(text)) {
            Some(value) if value.is_finite() => Ok(number::swift_text(value)),
            _ => Err(refuse("a number")),
        },
        "Boolean" => match trim_blanks(text).to_lowercase().as_str() {
            "true" => Ok("true".into()),
            "false" => Ok("false".into()),
            _ => Err(refuse("true or false")),
        },
        _ => {
            // A list: its text as JSON, each element of the list's type.
            let list = kind
                .strip_suffix("Array")
                .and_then(|element| Some((element, serde_json::from_str::<Value>(text).ok()?)))
                .and_then(|(element, value)| Some((element, value.as_array()?.clone())));
            let Some((element, list)) = list else {
                return Err(EditRefusal::Said(format!(
                    "“{text}” isn't a list like [1, 2] — {name} holds lists."
                )));
            };
            let items = list
                .iter()
                .map(|item| {
                    let item = http::text(Some(item)).ok_or_else(|| {
                        EditRefusal::Said("A list in Neo4j holds no NULL.".into())
                    })?;
                    literal(&item, element, name)
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(format!("[{}]", items.join(", ")))
        }
    }
}

/// A Save's statements: deletes, updates, creates, each counting its node.
pub fn statements(
    edits: &PendingEdits,
    rows: &[Vec<Option<String>>],
    result: &EditableResult,
    types: &BTreeMap<String, Vec<String>>,
    use_database: Option<&str>,
) -> Result<Vec<EditStatement>, EditRefusal> {
    let prefix = use_database.map(|it| format!(":use {it}\n")).unwrap_or_default();
    let label = cypher::name(&result.key.table.name);
    let key_at = result.key_indexes.first().copied().unwrap_or(0);
    let node = |row: usize| -> Result<String, EditRefusal> {
        let id = rows
            .get(row)
            .and_then(|it| it.get(key_at))
            .cloned()
            .flatten()
            .ok_or(EditRefusal::TruncatedKey)?;
        Ok(format!("MATCH (n) WHERE elementId(n) = {}", string(&id)))
    };
    let column_name = |column: usize| result.columns.get(column).cloned().unwrap_or_default();
    let value = |column: usize, text: &str| -> Result<String, EditRefusal> {
        let name = column_name(column);
        let kind = writable(types.get(&name)).filter(|_| result.is_editable(column));
        let Some(kind) = kind else { return Err(EditRefusal::UnknownColumn(name)) };
        literal(text, &kind, &name)
    };
    let mut statements = Vec::new();
    for row in edits.deleted() {
        let mut statement = EditStatement::new(
            format!("{prefix}{} DETACH DELETE n RETURN count(n)", node(*row)?),
            None,
        );
        statement.note = Some(DETACH_NOTE.into());
        statements.push(statement);
    }
    for (row, cells) in edits.updates() {
        if cells.is_empty() {
            continue;
        }
        let mut sets = Vec::new();
        let mut removes = Vec::new();
        for (column, cell) in cells {
            let target = format!("n.{}", property(&column_name(*column)));
            match cell {
                // A property is null by being absent.
                CellValue::Null | CellValue::Absent => {
                    if !result.is_editable(*column) {
                        return Err(EditRefusal::UnknownColumn(column_name(*column)));
                    }
                    removes.push(target);
                }
                CellValue::Text(text) => sets.push(format!("{target} = {}", value(*column, text)?)),
            }
        }
        let mut sql = node(*row)?;
        if !sets.is_empty() {
            sql.push_str(&format!(" SET {}", sets.join(", ")));
        }
        if !removes.is_empty() {
            sql.push_str(&format!(" REMOVE {}", removes.join(", ")));
        }
        statements.push(EditStatement::new(format!("{prefix}{sql} RETURN count(n)"), None));
    }
    for values in edits.inserted() {
        let mut properties = Vec::new();
        for (column, cell) in values {
            if !result.is_editable(*column) {
                continue;
            }
            let CellValue::Text(text) = cell else { continue };
            properties.push(format!(
                "{}: {}",
                property(&column_name(*column)),
                value(*column, text)?
            ));
        }
        let map = if properties.is_empty() {
            String::new()
        } else {
            format!(" {{{}}}", properties.join(", "))
        };
        statements.push(EditStatement::new(
            format!("{prefix}CREATE (n:{label}{map}) RETURN count(n)"),
            None,
        ));
    }
    Ok(statements)
}

/// What an explicit transaction answered (Swift's `Neo4jOps.transactionAnswer`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TransactionAnswer {
    /// The id in its `commit` URL.
    pub id: Option<String>,
    /// Each statement's first value as a number (`RETURN count(n)`).
    pub counts: Vec<i64>,
    /// The first error, in Overterm's words.
    pub error: Option<String>,
}

/// An explicit transaction's answer read.
pub fn transaction_answer(data: &[u8]) -> TransactionAnswer {
    let Ok(object) = serde_json::from_slice::<Map<String, Value>>(data) else {
        return TransactionAnswer::default();
    };
    let id = object.get("commit").and_then(Value::as_str).and_then(|commit| {
        let path = commit.split_once("://").map_or(commit, |it| it.1);
        let path = path.split_once('/').map(|it| it.1)?;
        let path = path.split(['?', '#']).next().unwrap_or_default();
        let parts: Vec<&str> = path.split('/').filter(|it| !it.is_empty()).collect();
        let at = parts.iter().rposition(|it| *it == "tx")?;
        parts.get(at + 1).map(|it| (*it).to_string())
    });
    let counts = object
        .get("results")
        .and_then(Value::as_array)
        .and_then(|it| it.iter().map(Value::as_object).collect::<Option<Vec<_>>>())
        .unwrap_or_default()
        .into_iter()
        .map(|result| {
            let first = result
                .get("data")
                .and_then(Value::as_array)
                .and_then(|it| it.first())
                .and_then(|it| it.get("row"))
                .and_then(Value::as_array)
                .and_then(|it| it.first());
            match first {
                Some(Value::Number(number)) => {
                    number.as_i64().or_else(|| number.as_f64().map(|it| it as i64)).unwrap_or(0)
                }
                Some(Value::Bool(flag)) => i64::from(*flag),
                _ => 0,
            }
        })
        .collect();
    let error = object
        .get("errors")
        .and_then(Value::as_array)
        .and_then(|it| it.iter().map(Value::as_object).collect::<Option<Vec<_>>>())
        .and_then(|it| it.into_iter().next())
        .map(|error| {
            let field = |key: &str| error.get(key).and_then(Value::as_str).unwrap_or_default();
            cypher::explain(field("code"), field("message"))
        });
    TransactionAnswer { id, counts, error }
}
