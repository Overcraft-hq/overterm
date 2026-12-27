//! Elasticsearch and OpenSearch as the client reads them: a console's requests
//! as Kibana's Dev Tools writes them, which only read and which destroy, an
//! answer as rows, a mapping as columns, a pasted address or Cloud ID, the
//! sign-in header. Swift's `SearchRequest`, `SearchText`, `SearchResults`,
//! `SearchCatalog`, `SearchAddress`, `SearchAuth` and `SearchAWS`.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use serde_json::{Map, Value};

use crate::result::{DatabaseError, QueryResult};
use crate::{json, s3, units};

pub const METHODS: [&str; 6] = ["GET", "POST", "PUT", "DELETE", "HEAD", "PATCH"];

/// POSTs that only read.
pub const READING_POSTS: [&str; 19] = [
    "_search",
    "_count",
    "_msearch",
    "_cat",
    "_field_caps",
    "_validate",
    "_explain",
    "_mget",
    "_termvectors",
    "_mtermvectors",
    "_render",
    "_rank_eval",
    "_knn_search",
    "_terms_enum",
    "_sql",
    "_ppl",
    "_eql",
    "_query",
    "_analyze",
];

/// One request: `GET /orders/_search` and the JSON under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    /// Always from the root: `/orders/_search?q=x`.
    pub path: String,
    pub body: Option<String>,
}

fn is_blank_char(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

impl Request {
    /// The path without its query.
    pub fn route(&self) -> &str {
        self.path.split('?').next().unwrap_or_default()
    }

    /// The path's parts, each unescaped.
    pub fn parts(&self) -> Vec<String> {
        self.route()
            .split('/')
            .filter(|it| !it.is_empty())
            .map(|it| s3::decode(it).unwrap_or_else(|| it.to_string()))
            .collect()
    }

    /// The API a path names: its first part that starts with `_`; OpenSearch's
    /// plugins by the one after.
    pub fn endpoint(&self) -> Option<String> {
        let parts = self.parts();
        let at = parts.iter().position(|it| it.starts_with('_'))?;
        if ["_plugins", "_opendistro"].contains(&parts[at].as_str()) && at + 1 < parts.len() {
            return Some(parts[at + 1].clone());
        }
        Some(parts[at].clone())
    }

    /// The indices it names before its endpoint.
    pub fn indices(&self) -> Vec<String> {
        let parts = self.parts();
        match parts.first() {
            Some(first) if !first.starts_with('_') => {
                first.split(',').filter(|it| !it.is_empty()).map(String::from).collect()
            }
            _ => Vec::new(),
        }
    }

    /// Bodies a JSON object a line.
    pub fn is_ndjson(&self) -> bool {
        ["_bulk", "_msearch", "_mtermvectors"]
            .contains(&self.endpoint().unwrap_or_default().as_str())
            || self.route().ends_with("/_msearch/template")
    }

    /// `METHOD path` on its first line, the body on the rest.
    pub fn parse(text: &str) -> Result<Request, DatabaseError> {
        let cleaned = clean(text);
        let lines: Vec<&str> = cleaned.split('\n').collect();
        let Some(first_at) = lines.iter().position(|it| !it.trim_matches(is_blank_char).is_empty())
        else {
            return Err(DatabaseError::failed("No request."));
        };
        let first = lines[first_at].trim_matches(is_blank_char);
        let mut words = first.splitn(2, ' ').filter(|it| !it.is_empty());
        let method = words.next().unwrap_or_default().to_uppercase();
        if !METHODS.contains(&method.as_str()) {
            return Err(DatabaseError::failed(
                "A request starts with its method and path — GET /orders/_search, then its JSON body on the lines below.",
            ));
        }
        let mut path =
            words.next().map_or("/".to_string(), |it| it.trim_matches(is_blank_char).to_string());
        // A whole URL pasted, its path.
        let lower = path.to_lowercase();
        if (lower.starts_with("http://") || lower.starts_with("https://"))
            && !path.contains(char::is_whitespace)
        {
            let after = &path[path.find("://").map_or(0, |it| it + 3)..];
            let (rest, query) = match after.split_once('?') {
                Some((rest, query)) => (rest, Some(query)),
                None => (after, None),
            };
            let rest = rest.split('#').next().unwrap_or_default();
            let route = rest.find('/').map_or(String::new(), |it| rest[it..].to_string());
            let route = s3::decode(&route).unwrap_or(route);
            path = format!(
                "{route}{}",
                query
                    .map(|it| format!("?{}", it.split('#').next().unwrap_or_default()))
                    .unwrap_or_default()
            );
        }
        if !path.starts_with('/') {
            path = format!("/{path}");
        }
        // The first line equal to it, as Swift finds it, then the rest.
        let first_line = lines[first_at];
        let start = lines.iter().position(|it| *it == first_line).unwrap_or(first_at);
        let body = units::trim_space(&lines[start + 1..].join("\n")).to_string();
        let mut request = Request { method, path, body: None };
        if !body.is_empty() {
            let mut body = triple_quoted(&body);
            if request.is_ndjson() {
                body = objects(&body)?
                    .iter()
                    .map(|it| compact(it))
                    .collect::<Result<Vec<_>, _>>()?
                    .join("\n")
                    + "\n";
            }
            request.body = Some(body);
        }
        Ok(request)
    }

    /// Only reads: GET and HEAD, and a POST to an API that only reads.
    pub fn only_reads(&self) -> bool {
        match self.method.as_str() {
            "GET" | "HEAD" => true,
            "POST" => self.endpoint().is_some_and(|it| READING_POSTS.contains(&it.as_str())),
            _ => false,
        }
    }

    /// What only reads, but not the security APIs.
    pub fn agent_reads(&self) -> bool {
        self.only_reads() && !self.parts().iter().take(2).any(|it| it == "_security")
    }

    /// Why it is asked about first.
    pub fn danger(&self) -> Option<String> {
        let endpoint = self.endpoint();
        match endpoint.as_deref() {
            Some("_delete_by_query") => {
                return Some("It deletes every document the query matches.".into());
            }
            Some("_update_by_query") => {
                return Some("It changes every document the query matches.".into());
            }
            _ => {}
        }
        if self.method != "DELETE" {
            return None;
        }
        let parts = self.parts();
        if (endpoint.is_none() || parts == ["_all"])
            && let Some(first) = parts.first()
        {
            let all = first == "_all" || first.contains('*');
            return Some(if all {
                format!("It deletes every index the name {first} matches, and their documents.")
            } else {
                format!("It deletes the index {first} and every document in it.")
            });
        }
        if parts.first().map(String::as_str) == Some("_data_stream") && parts.len() > 1 {
            return Some(format!(
                "It deletes the data stream {}, its backing indices and their documents.",
                parts[1]
            ));
        }
        None
    }

    pub fn verb(&self) -> String {
        format!("{} {}", self.method, self.route())
    }
}

/// A line that starts a request.
pub fn is_method_line(line: &str) -> bool {
    let trimmed = line.trim_start_matches([' ', '\t']);
    match trimmed.find([' ', '\t']) {
        None => {
            METHODS.contains(&trimmed.to_uppercase().as_str()) && trimmed == trimmed.to_uppercase()
        }
        Some(space) => {
            let word = &trimmed[..space];
            word == word.to_uppercase() && METHODS.contains(&word)
        }
    }
}

/// A line of comment: Kibana's `#` and `//`.
pub fn is_comment(line: &str) -> bool {
    let trimmed = line.trim_start_matches([' ', '\t']);
    trimmed.starts_with('#') || trimmed.starts_with("//")
}

/// Requests: each from its method line to the next one, or to a blank line
/// where its body's braces are closed.
pub fn statements(text: &str) -> Vec<Range<usize>> {
    let units = units::of(text);
    let mut found = Vec::new();
    let mut start: Option<usize> = None;
    let mut end = 0;
    let (mut depth, mut in_string, mut in_triple) = (0i64, false, false);
    let mut at = 0;
    while at < units.len() {
        let mut stop = at;
        while stop < units.len() && !units::is_line_end(units[stop]) {
            stop += 1;
        }
        let line = units::text(&units, at, stop);
        let range = at..stop;
        at = if stop < units.len() && units[stop] == 0x0D && units.get(stop + 1) == Some(&0x0A) {
            stop + 2
        } else {
            stop + 1
        };
        let open = depth > 0 || in_string || in_triple;
        if !open && is_method_line(&line) {
            if let Some(begun) = start.take() {
                found.push(begun..end);
            }
            (depth, in_string, in_triple) = (0, false, false);
            start = Some(range.start);
            end = range.end;
            continue;
        }
        if line.trim_matches(is_blank_char).is_empty() {
            if !open {
                if let Some(begun) = start.take() {
                    found.push(begun..end);
                }
                (depth, in_string, in_triple) = (0, false, false);
            }
            continue;
        }
        if !open && is_comment(&line) {
            continue;
        }
        if start.is_none() {
            continue;
        }
        end = range.end;
        scan(&line, &mut depth, &mut in_string, &mut in_triple);
    }
    if let Some(begun) = start {
        found.push(begun..end);
    }
    found
}

/// Braces and strings on a line, carried to the next.
fn scan(line: &str, depth: &mut i64, in_string: &mut bool, in_triple: &mut bool) {
    let mut escaped = false;
    let mut index = 0;
    let bytes = line.as_bytes();
    while index < bytes.len() {
        let c = bytes[index];
        let triple = line[index..].starts_with("\"\"\"");
        if *in_triple {
            if triple {
                *in_triple = false;
                index += 3;
                continue;
            }
        } else if *in_string {
            if escaped {
                escaped = false;
            } else if c == b'\\' {
                escaped = true;
            } else if c == b'"' {
                *in_string = false;
            }
        } else if triple {
            *in_triple = true;
            index += 3;
            continue;
        } else if c == b'"' {
            *in_string = true;
        } else if c == b'{' || c == b'[' {
            *depth += 1;
        } else if c == b'}' || c == b']' {
            *depth = (*depth - 1).max(0);
        }
        index += 1;
        while index < bytes.len() && !line.is_char_boundary(index) {
            index += 1;
        }
    }
    // A JSON string never spans lines; one left open is a typo, not a body.
    *in_string = false;
}

pub fn statement_at(caret: usize, text: &str) -> Option<Range<usize>> {
    statements(text).into_iter().find(|it| caret >= it.start && caret <= it.end)
}

/// The request without its comment lines.
pub fn clean(text: &str) -> String {
    text.split('\n').filter(|it| !is_comment(it)).collect::<Vec<_>>().join("\n")
}

/// Kibana's `"""…"""`: a string over lines, as a JSON string.
pub fn triple_quoted(body: &str) -> String {
    if !body.contains("\"\"\"") {
        return body.into();
    }
    let mut out = String::new();
    let mut rest = body;
    while let Some(open) = rest.find("\"\"\"") {
        out.push_str(&rest[..open]);
        let after = &rest[open + 3..];
        let Some(close) = after.find("\"\"\"") else {
            out.push_str(&rest[open..]);
            return out;
        };
        json::quote(&mut out, &after[..close], true);
        rest = &after[close + 3..];
    }
    out + rest
}

/// The JSON values one after another in an NDJSON body.
pub fn objects(body: &str) -> Result<Vec<String>, DatabaseError> {
    let mut found = Vec::new();
    let (mut depth, mut in_string, mut escaped) = (0i64, false, false);
    let mut current = String::new();
    for c in body.chars() {
        if depth == 0 && !in_string && c.is_whitespace() {
            continue;
        }
        current.push(c);
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' | '[' => depth += 1,
            '}' | ']' => {
                depth -= 1;
                if depth == 0 {
                    found.push(std::mem::take(&mut current));
                }
            }
            _ => {}
        }
    }
    if !units::trim_space(&current).is_empty() {
        let head: String = current.chars().take(60).collect();
        return Err(DatabaseError::failed(format!("The body ends inside a JSON object: {head}")));
    }
    Ok(found)
}

/// A JSON value on one line.
pub fn compact(text: &str) -> Result<String, DatabaseError> {
    serde_json::from_str::<Value>(text).map(|it| json::serialization_compact(&it)).map_err(|_| {
        DatabaseError::failed(format!("Not JSON: {}", text.chars().take(80).collect::<String>()))
    })
}

/// A tab's name: the index, else the API.
pub fn subject(statement: &str) -> Option<String> {
    let request = Request::parse(statement).ok()?;
    if let Some(index) = request.indices().into_iter().next() {
        return Some(index);
    }
    let parts = request.parts();
    Some(if parts.is_empty() {
        "/".into()
    } else {
        parts.iter().take(2).cloned().collect::<Vec<_>>().join("/")
    })
}

// MARK: Answers

/// A value as one cell: text as it is, numbers as JSON says them, an object
/// or an array as compact JSON; null is NULL.
pub fn cell(value: Option<&Value>) -> Option<String> {
    value.and_then(json::text)
}

fn pretty(value: &Value) -> String {
    match value {
        Value::Object(_) | Value::Array(_) => json::serialization_pretty_unescaped(value),
        _ => cell(Some(value)).unwrap_or_default(),
    }
}

/// The keys of objects, in the order they are first met.
fn keys_of(objects: &[&Map<String, Value>], order: &[Vec<String>]) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut keys = Vec::new();
    for (index, object) in objects.iter().enumerate() {
        let listed: Vec<String> = order
            .get(index)
            .map(|it| it.iter().filter(|key| object.contains_key(*key)).cloned().collect())
            .unwrap_or_default();
        let mut rest: Vec<String> =
            object.keys().filter(|key| !listed.contains(key)).cloned().collect();
        rest.sort();
        for key in listed.into_iter().chain(rest) {
            if seen.insert(key.clone()) {
                keys.push(key);
            }
        }
    }
    keys
}

fn all_objects(value: &Value) -> Option<Vec<&Map<String, Value>>> {
    value.as_array()?.iter().map(Value::as_object).collect()
}

fn table(columns: Vec<String>, types: Vec<String>, rows: Vec<Vec<Option<String>>>) -> QueryResult {
    QueryResult { columns, types, rows, ..QueryResult::default() }
}

/// An answer's rows: a search's hits, SQL's and ES|QL's columns, a `_cat`'s
/// rows, a count; anything else its JSON in one cell.
pub fn result(data: &[u8], request: &Request, status: u16, limit: usize) -> QueryResult {
    if request.method == "HEAD" {
        return QueryResult::said(if status == 404 {
            "404 — it doesn't exist.".into()
        } else {
            format!("{status} — it exists.")
        });
    }
    let Ok(parsed) = serde_json::from_slice::<Value>(data) else {
        let text = String::from_utf8_lossy(data).into_owned();
        let mut lines: Vec<&str> = text.split('\n').collect();
        while lines.last().is_some_and(|it| it.is_empty()) {
            lines.pop();
        }
        if lines.is_empty() {
            return QueryResult::said(format!("{status} — no body."));
        }
        let mut result = table(
            vec!["response".into()],
            vec!["text".into()],
            lines.iter().take(limit).map(|it| vec![Some(it.to_string())]).collect(),
        );
        result.truncated = lines.len() > limit;
        return result;
    };
    if let Some(array) = all_objects(&parsed) {
        return rows(&array, limit, &ordered_keys(data));
    }
    let Some(object) = parsed.as_object() else {
        return table(
            vec!["response".into()],
            vec!["json".into()],
            vec![vec![cell(Some(&parsed))]],
        );
    };
    if let Some(hits) = object.get("hits").and_then(Value::as_object)
        && let Some(list) = hits.get("hits").and_then(all_objects)
    {
        return search(object, hits, &list, limit);
    }
    if let Some(result) = sql(object, limit) {
        return result;
    }
    if let Some(count) = object.get("count").filter(|it| it.is_number())
        && object.len() <= 2
    {
        return table(vec!["count".into()], vec!["long".into()], vec![vec![cell(Some(count))]]);
    }
    whole(object)
}

/// The JSON whole in one cell, and what it said in the message.
pub fn whole(object: &Map<String, Value>) -> QueryResult {
    let mut result = table(
        vec!["response".into()],
        vec!["json".into()],
        vec![vec![Some(pretty(&Value::Object(object.clone())))]],
    );
    let number = |value: &Value| value.as_i64().or_else(|| value.as_f64().map(|it| it as i64));
    if object.get("acknowledged").and_then(Value::as_bool) == Some(true) {
        result.message = Some("Acknowledged.".into());
    } else if let Some(said) = object.get("result").and_then(Value::as_str) {
        let mut chars = said.chars();
        let first: String = chars.next().map(|it| it.to_uppercase().collect()).unwrap_or_default();
        let id = cell(object.get("_id")).map(|it| format!(" — _id {it}")).unwrap_or_default();
        result.message = Some(format!("{first}{}{id}.", chars.as_str()));
        result.affected = Some(if said == "noop" || said == "not_found" { 0 } else { 1 });
    } else if let (Some(errors), Some(items)) = (
        object.get("errors").and_then(Value::as_bool),
        object.get("items").and_then(Value::as_array),
    ) {
        let n = items.len();
        result.message = Some(format!(
            "{n} item{}{}.",
            if n == 1 { "" } else { "s" },
            if errors { ", some failed — see the response" } else { "" }
        ));
        result.affected = Some(n as u64);
    } else if let Some(changed) =
        object.get("deleted").or_else(|| object.get("updated")).filter(|it| it.is_number())
        && object.contains_key("total")
    {
        let text = cell(Some(changed)).unwrap_or_default();
        result.message = Some(if object.contains_key("deleted") {
            format!("{text} deleted.")
        } else {
            format!("{text} updated.")
        });
        result.affected = number(changed).map(|it| it.max(0) as u64);
    }
    result
}

/// A search: its hits as rows — or, with none and aggregations, those.
fn search(
    object: &Map<String, Value>,
    hits: &Map<String, Value>,
    list: &[&Map<String, Value>],
    limit: usize,
) -> QueryResult {
    let int = |value: &Value| value.as_i64().or_else(|| value.as_f64().map(|it| it as i64));
    let total: Option<(i64, bool)> = match hits.get("total") {
        Some(Value::Object(value)) => value
            .get("value")
            .filter(|it| it.is_number())
            .and_then(int)
            .map(|n| (n, value.get("relation").and_then(Value::as_str) == Some("gte"))),
        Some(value) if value.is_number() => int(value).map(|n| (n, false)),
        _ => None,
    };
    let took = object
        .get("took")
        .filter(|it| it.is_number())
        .map(|it| format!(" in {} ms", cell(Some(it)).unwrap_or_default()))
        .unwrap_or_default();
    let said = match total {
        Some((n, more)) => format!(
            "{}{n} hit{}",
            if more { "≥ " } else { "" },
            if n == 1 && !more { "" } else { "s" }
        ),
        None => format!("{} hits", list.len()),
    };
    if list.is_empty()
        && let Some(aggregations) = object.get("aggregations").and_then(Value::as_object)
    {
        let mut result = self::aggregations(aggregations, limit);
        result.message = Some(format!("{said}{took}; the aggregations."));
        return result;
    }
    let shown: Vec<&Map<String, Value>> = list.iter().take(limit).copied().collect();
    let sources: Vec<Map<String, Value>> = shown
        .iter()
        .map(|hit| {
            hit.get("_source")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_else(|| flat_fields(hit.get("fields")))
        })
        .collect();
    let source_refs: Vec<&Map<String, Value>> = sources.iter().collect();
    let fields = keys_of(&source_refs, &[]);
    let has_score = shown.iter().any(|hit| hit.get("_score").is_some_and(|it| !it.is_null()));
    let meta: Vec<&str> = ["_seq_no", "_primary_term", "_routing"]
        .into_iter()
        .filter(|name| shown.iter().any(|hit| hit.get(*name).is_some_and(|it| !it.is_null())))
        .collect();
    let mut columns: Vec<String> = vec!["_index".into(), "_id".into()];
    let mut types: Vec<String> = vec!["string".into(), "string".into()];
    if has_score {
        columns.push("_score".into());
        types.push("number".into());
    }
    for name in &meta {
        columns.push(name.to_string());
        types.push(if *name == "_routing" { "string" } else { "number" }.into());
    }
    for field in &fields {
        columns.push(field.clone());
        let values: Vec<&Value> = sources.iter().filter_map(|it| it.get(field)).collect();
        types.push(json_type(&values));
    }
    let rows: Vec<Vec<Option<String>>> = shown
        .iter()
        .zip(&sources)
        .map(|(hit, source)| {
            let mut row = vec![cell(hit.get("_index")), cell(hit.get("_id"))];
            if has_score {
                row.push(cell(hit.get("_score")));
            }
            row.extend(meta.iter().map(|name| cell(hit.get(*name))));
            row.extend(fields.iter().map(|field| cell(source.get(field))));
            row
        })
        .collect();
    let mut result = table(columns, types, rows);
    result.truncated =
        list.len() > limit || total.is_some_and(|(n, more)| n > shown.len() as i64 || more);
    let mut message = format!("{said}{took}");
    if (shown.len() as i64) < total.map_or(0, |it| it.0) {
        message.push_str(&format!(", {} shown — \"size\" in the body for more", shown.len()));
    }
    if object.contains_key("aggregations") {
        message.push_str("; aggregations too — \"size\": 0 shows them");
    }
    result.message = Some(format!("{message}."));
    result
}

/// The JSON type of a field's values; "mixed" for several, "" when all null.
pub fn json_type(values: &[&Value]) -> String {
    let mut found = BTreeSet::new();
    for value in values {
        match value {
            Value::Null => {}
            Value::String(_) => {
                found.insert("string");
            }
            Value::Bool(_) => {
                found.insert("boolean");
            }
            Value::Number(_) => {
                found.insert("number");
            }
            Value::Array(_) => {
                found.insert("array");
            }
            Value::Object(_) => {
                found.insert("object");
            }
        }
    }
    match found.len() {
        0 => String::new(),
        1 => found.into_iter().next().unwrap_or_default().into(),
        _ => "mixed".into(),
    }
}

/// `fields`' values are arrays of one: said as the one.
fn flat_fields(value: Option<&Value>) -> Map<String, Value> {
    let Some(fields) = value.and_then(Value::as_object) else { return Map::new() };
    fields
        .iter()
        .map(|(key, value)| {
            let one = value.as_array().filter(|it| it.len() == 1).map(|it| it[0].clone());
            (key.clone(), one.unwrap_or_else(|| value.clone()))
        })
        .collect()
}

/// One aggregation of buckets as rows; else the aggregations' JSON.
pub fn aggregations(aggregations: &Map<String, Value>, limit: usize) -> QueryResult {
    if aggregations.len() == 1
        && let Some((name, Value::Object(aggregation))) = aggregations.iter().next()
    {
        if let Some(buckets) = aggregation.get("buckets").and_then(all_objects) {
            let trimmed: Vec<Map<String, Value>> = buckets
                .iter()
                .map(|bucket| {
                    bucket
                        .iter()
                        .filter(|(key, _)| {
                            !["key", "doc_count", "key_as_string"].contains(&key.as_str())
                        })
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect()
                })
                .collect();
            let subs = keys_of(&trimmed.iter().collect::<Vec<_>>(), &[]);
            let simple = buckets.iter().all(|bucket| {
                subs.iter().all(|sub| match bucket.get(sub) {
                    None => true,
                    Some(Value::Number(_)) | Some(Value::Bool(_)) => true,
                    Some(Value::Object(it)) => it.contains_key("value"),
                    _ => false,
                })
            });
            if simple {
                let mut columns = vec![name.clone(), "doc_count".into()];
                columns.extend(subs.iter().cloned());
                let rows = buckets
                    .iter()
                    .take(limit)
                    .map(|bucket| {
                        let mut row = vec![
                            cell(bucket.get("key_as_string").or_else(|| bucket.get("key"))),
                            cell(bucket.get("doc_count")),
                        ];
                        row.extend(subs.iter().map(|sub| match bucket.get(sub) {
                            Some(Value::Object(it)) => {
                                cell(it.get("value_as_string").or_else(|| it.get("value")))
                            }
                            other => cell(other),
                        }));
                        row
                    })
                    .collect();
                let types = vec![String::new(); columns.len()];
                let mut result = table(columns, types, rows);
                result.truncated = buckets.len() > limit;
                return result;
            }
        }
        if aggregation.len() <= 2
            && let Some(value) = aggregation.get("value")
        {
            return table(
                vec![name.clone()],
                vec![String::new()],
                vec![vec![cell(aggregation.get("value_as_string").or(Some(value)))]],
            );
        }
    }
    table(
        vec!["aggregations".into()],
        vec!["json".into()],
        vec![vec![Some(pretty(&Value::Object(aggregations.clone())))]],
    )
}

/// Elasticsearch SQL, ES|QL, OpenSearch SQL and PPL.
fn sql(object: &Map<String, Value>, limit: usize) -> Option<QueryResult> {
    let header = object.get("columns").or_else(|| object.get("schema")).and_then(all_objects)?;
    let body: Vec<&Vec<Value>> = object
        .get("rows")
        .or_else(|| object.get("values"))
        .or_else(|| object.get("datarows"))?
        .as_array()?
        .iter()
        .map(Value::as_array)
        .collect::<Option<_>>()?;
    let columns = header
        .iter()
        .map(|it| it.get("name").and_then(Value::as_str).unwrap_or_default().to_string())
        .collect();
    let types = header
        .iter()
        .map(|it| it.get("type").and_then(Value::as_str).unwrap_or_default().to_string())
        .collect();
    let rows =
        body.iter().take(limit).map(|row| row.iter().map(|it| cell(Some(it))).collect()).collect();
    let mut result = table(columns, types, rows);
    result.truncated = body.len() > limit || object.contains_key("cursor");
    if object.contains_key("cursor") {
        result.message = Some("There are more — the answer's cursor pages them.".into());
    }
    Some(result)
}

/// An array of objects (`_cat/*?format=json`): a row each.
pub fn rows(array: &[&Map<String, Value>], limit: usize, order: &[Vec<String>]) -> QueryResult {
    let columns = keys_of(array, order);
    let rows = array
        .iter()
        .take(limit)
        .map(|object| columns.iter().map(|it| cell(object.get(it))).collect())
        .collect();
    let types = vec![String::new(); columns.len()];
    let mut result = table(columns, types, rows);
    result.truncated = array.len() > limit;
    result
}

/// Each object's keys in the order the text has them.
pub fn ordered_keys(data: &[u8]) -> Vec<Vec<String>> {
    let mut out = Vec::new();
    let mut current: Vec<String> = Vec::new();
    let (mut depth, mut in_string, mut escaped, mut expect_key) = (0i64, false, false, false);
    let mut token: Vec<u8> = Vec::new();
    for &byte in data {
        if in_string {
            if escaped {
                escaped = false;
                token.push(byte);
            } else if byte == b'\\' {
                escaped = true;
            } else if byte == b'"' {
                in_string = false;
                if expect_key && depth == 2 {
                    current.push(String::from_utf8_lossy(&token).into_owned());
                }
            } else {
                token.push(byte);
            }
            continue;
        }
        match byte {
            b'"' => {
                in_string = true;
                token.clear();
            }
            b'{' => {
                depth += 1;
                if depth == 2 {
                    current = Vec::new();
                    expect_key = true;
                }
            }
            b'[' => depth += 1,
            b'}' | b']' => {
                if depth == 2 && byte == b'}' {
                    out.push(std::mem::take(&mut current));
                }
                depth -= 1;
            }
            b',' if depth == 2 => expect_key = true,
            b':' if depth == 2 => expect_key = false,
            _ => {}
        }
        if depth != 2 {
            expect_key = false;
        }
    }
    out
}

/// The server's error in its own words.
pub fn error(data: &[u8], status: u16) -> String {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        let head = String::from_utf8_lossy(&data[..data.len().min(1000)]).into_owned();
        let text = units::trim_space(&head);
        return if text.is_empty() {
            format!("The server answered {status}.")
        } else {
            text.into()
        };
    };
    if let Some(error) = object.get("error").and_then(Value::as_object) {
        let text = |object: &Map<String, Value>, key: &str| {
            object.get(key).and_then(Value::as_str).map(String::from)
        };
        let mut said = [text(error, "type"), text(error, "reason")]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(": ");
        let mut cause = error.get("caused_by").and_then(Value::as_object);
        if cause.is_none()
            && let Some(root) =
                error.get("root_cause").and_then(all_objects).and_then(|it| it.first().copied())
            && text(root, "reason") != text(error, "reason")
        {
            cause = Some(root);
        }
        if let Some(reason) = cause.and_then(|it| text(it, "reason")) {
            said.push_str(&format!(" — {reason}"));
        }
        if let Some(reason) = error
            .get("failed_shards")
            .and_then(all_objects)
            .and_then(|it| it.first().copied())
            .and_then(|it| it.get("reason"))
            .and_then(Value::as_object)
            .and_then(|it| text(it, "reason"))
            && !said.contains(&reason)
        {
            said.push_str(&format!(" — {reason}"));
        }
        return if said.is_empty() { format!("The server answered {status}.") } else { said };
    }
    if let Some(error) = object.get("error").and_then(Value::as_str) {
        return error.into();
    }
    if let Some(message) = object.get("message").and_then(Value::as_str) {
        return message.into();
    }
    if object.get("found").and_then(Value::as_bool) == Some(false) {
        return "Not found (404).".into();
    }
    format!(
        "The server answered {status}: {}",
        cell(Some(&Value::Object(object))).unwrap_or_default()
    )
}

// MARK: The catalog

pub const INDICES_SCHEMA: &str = "indices";
pub const DATA_STREAMS_SCHEMA: &str = "data streams";
pub const ALIASES_SCHEMA: &str = "aliases";

/// A mapping's fields, dotted, each its type.
pub fn fields(properties: &Map<String, Value>, prefix: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut names: Vec<&String> = properties.keys().collect();
    names.sort();
    for name in names {
        let Some(field) = properties[name].as_object() else { continue };
        let full = format!("{prefix}{name}");
        if let Some(nested) = field.get("properties").and_then(Value::as_object) {
            if let Some(kind) = field.get("type").and_then(Value::as_str) {
                out.push((full.clone(), kind.to_string()));
            }
            out.extend(fields(nested, &format!("{full}.")));
        } else {
            out.push((
                full.clone(),
                field.get("type").and_then(Value::as_str).unwrap_or("object").to_string(),
            ));
        }
        if let Some(multi) = field.get("fields").and_then(Value::as_object) {
            out.extend(fields(multi, &format!("{full}.")));
        }
    }
    out
}

/// `GET /_mapping`'s answer: each index's fields.
pub fn mappings(data: &[u8]) -> BTreeMap<String, Vec<(String, String)>> {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        return BTreeMap::new();
    };
    let mut out = BTreeMap::new();
    for (index, value) in &object {
        let Some(mappings) =
            value.as_object().and_then(|it| it.get("mappings")).and_then(Value::as_object)
        else {
            continue;
        };
        let properties = mappings
            .get("properties")
            .and_then(Value::as_object)
            .or_else(|| {
                mappings.values().find_map(|it| {
                    it.as_object().and_then(|it| it.get("properties")).and_then(Value::as_object)
                })
            })
            .cloned()
            .unwrap_or_default();
        out.insert(index.clone(), fields(&properties, ""));
    }
    out
}

/// A count as the tree says it: 1.2M docs.
pub fn docs(text: Option<&str>) -> Option<String> {
    let n: i64 = text?.parse().ok()?;
    Some(match n {
        1_000_000_000.. => format!("{:.1}B docs", n as f64 / 1e9),
        1_000_000.. => format!("{:.1}M docs", n as f64 / 1e6),
        10_000.. => format!("{:.0}k docs", n as f64 / 1e3),
        _ => format!("{n} doc{}", if n == 1 { "" } else { "s" }),
    })
}

/// Hidden and system indices aren't the user's.
pub fn is_hidden(name: &str) -> bool {
    name.starts_with('.')
}

// MARK: Addresses

/// A pasted address, or Elastic Cloud's Cloud ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Address {
    pub host: String,
    pub port: i64,
    pub tls: bool,
    pub path: String,
    pub user: String,
    pub password: Option<String>,
}

impl Address {
    pub fn parse(text: &str) -> Option<Address> {
        let text = units::trim_space(text);
        if !text.contains("://")
            && let Some(cloud) = cloud_id(text)
        {
            return Some(cloud);
        }
        let full = if text.contains("://") { text.to_string() } else { format!("http://{text}") };
        if full.chars().any(|c| c.is_whitespace() || c.is_control()) {
            return None;
        }
        let (scheme, rest) = full.split_once("://")?;
        let rest = rest.split(['?', '#']).next().unwrap_or_default();
        let (authority, path) = match rest.find('/') {
            Some(at) => (&rest[..at], &rest[at..]),
            None => (rest, ""),
        };
        let (userinfo, hostport) = match authority.rfind('@') {
            Some(at) => (Some(&authority[..at]), &authority[at + 1..]),
            None => (None, authority),
        };
        // A bracketed IPv6 host keeps its brackets, as URLComponents gives it.
        let (host, port) = match hostport.rsplit_once(':') {
            Some((host, port)) if !host.contains(']') || host.ends_with(']') => {
                (host, Some(port.parse::<i64>().ok()?))
            }
            _ => (hostport, None),
        };
        if host.is_empty() {
            return None;
        }
        let tls = scheme.to_lowercase() == "https";
        let decode = |it: &str| s3::decode(it).unwrap_or_else(|| it.to_string());
        let (user, password) = match userinfo {
            Some(info) => match info.split_once(':') {
                Some((user, password)) => (decode(user), Some(decode(password))),
                None => (decode(info), None),
            },
            None => (String::new(), None),
        };
        Some(Address {
            host: host.into(),
            port: port.unwrap_or(if tls { 443 } else { 9200 }),
            tls,
            path: if path == "/" { String::new() } else { path.into() },
            user,
            password,
        })
    }
}

fn base64_decode(text: &str) -> Option<Vec<u8>> {
    let value = |c: u8| -> Option<u32> {
        Some(match c {
            b'A'..=b'Z' => u32::from(c - b'A'),
            b'a'..=b'z' => u32::from(c - b'a') + 26,
            b'0'..=b'9' => u32::from(c - b'0') + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        })
    };
    let bytes = text.as_bytes();
    if bytes.len() % 4 != 0 {
        return None;
    }
    let mut out = Vec::new();
    for chunk in bytes.chunks(4) {
        let pad = chunk.iter().rev().take_while(|it| **it == b'=').count();
        if pad > 2 || chunk[..4 - pad].contains(&b'=') {
            return None;
        }
        let mut n = 0u32;
        for (at, c) in chunk.iter().enumerate() {
            n = (n << 6) | if at < 4 - pad { value(*c)? } else { 0 };
        }
        let three = [(n >> 16) as u8, (n >> 8) as u8, n as u8];
        out.extend_from_slice(&three[..3 - pad]);
    }
    Some(out)
}

/// Base64, with its padding.
pub fn base64_encode(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = (u32::from(chunk[0]) << 16)
            | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8)
            | u32::from(*chunk.get(2).unwrap_or(&0));
        for at in 0..4 {
            if at <= chunk.len() {
                out.push(char::from(ALPHABET[((n >> (18 - 6 * at)) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `deployment:base64(domain$es-id$kibana-id)` → its host on 443.
pub fn cloud_id(text: &str) -> Option<Address> {
    let colon = text.find(':')?;
    let mut encoded = text[colon + 1..].to_string();
    while encoded.chars().count() % 4 != 0 {
        encoded.push('=');
    }
    let decoded = String::from_utf8(base64_decode(&encoded)?).ok()?;
    let parts: Vec<&str> = decoded.split('$').collect();
    if parts.len() < 2 || parts[0].is_empty() || parts[1].is_empty() {
        return None;
    }
    let mut domain = parts[0].to_string();
    let mut port = 443;
    if let Some(at) = domain.rfind(':')
        && let Ok(given) = domain[at + 1..].parse::<i64>()
    {
        port = given;
        domain.truncate(at);
    }
    Some(Address {
        host: format!("{}.{domain}", parts[1]),
        port,
        tls: true,
        path: String::new(),
        user: String::new(),
        password: None,
    })
}

/// How a request is signed in: Basic with a user; else an API key or a token.
pub fn auth_header(user: &str, secret: Option<&str>) -> Option<String> {
    let secret = secret.unwrap_or_default();
    if !user.is_empty() {
        return Some(format!("Basic {}", base64_encode(format!("{user}:{secret}").as_bytes())));
    }
    let trimmed = units::trim_space(secret);
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_lowercase();
    if lower.starts_with("bearer ") {
        return Some(format!("Bearer {}", trimmed[7..].trim_matches(is_blank_char)));
    }
    if lower.starts_with("apikey ") {
        return Some(format!("ApiKey {}", trimmed[7..].trim_matches(is_blank_char)));
    }
    if trimmed.contains(':') {
        return Some(format!("ApiKey {}", base64_encode(trimmed.as_bytes())));
    }
    Some(format!("ApiKey {trimmed}"))
}

/// AWS's managed OpenSearch: its service, `es` or `aoss`.
pub fn aws_service(host: &str) -> &'static str {
    if host.contains(".aoss.") { "aoss" } else { "es" }
}

/// Its region from the endpoint's name.
pub fn aws_region(host: &str) -> Option<String> {
    let lower = host.to_lowercase();
    let parts: Vec<&str> = lower.split('.').filter(|it| !it.is_empty()).collect();
    let at = parts.iter().position(|it| *it == "es" || *it == "aoss")?;
    (at >= 1 && parts[at..].contains(&"amazonaws")).then(|| parts[at - 1].to_string())
}
