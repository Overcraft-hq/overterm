//! RabbitMQ's console: a small language of Overterm's over the management HTTP
//! API, a statement a line (a payload may go on over the lines below it); a
//! blank line or a `#` comment ends one. And the API's answers as rows.
//! Swift's `RabbitText`.

use std::collections::BTreeSet;
use std::ops::Range;

use serde_json::{Map, Value};
use unicode_segmentation::UnicodeSegmentation;

use crate::completion::{CatalogColumn, CatalogTable};
use crate::result::QueryResult;
use crate::{json, s3, units};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Use(String),
    Peek { queue: String, count: Option<i64> },
    Publish { exchange: String, routing_key: String, payload: String },
    Purge(String),
    Api { method: String, path: String, body: Option<String> },
}

/// Why a statement isn't one, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem(pub String);

pub const COMMANDS: [&str; 4] = ["USE", "PEEK", "PUBLISH", "PURGE"];
pub const METHODS: [&str; 4] = ["GET", "PUT", "POST", "DELETE"];

/// What a new console starts with: the language, as comments.
pub const HELP: &str = "# RabbitMQ — a command a line; # starts a comment. Names with spaces in \"double quotes\".\n#   USE <vhost>                                the vhost the rest runs in (the connection's, else /)\n#   PEEK <queue> [n]                           n messages (10), put back: they stay, marked redelivered\n#   PUBLISH <exchange> <routing key> <payload> the payload is the rest, as written (amq.default: the default exchange)\n#   PURGE <queue>                              deletes every ready message\n#   GET /api/queues/%2F?columns=name,messages  any management API path (vhost / is %2F)\n#   PUT|POST|DELETE /api/… then a JSON body on the lines below\n";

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

fn first_is_space(grapheme: &str) -> bool {
    grapheme.chars().next().is_some_and(char::is_whitespace)
}

fn first_word(text: &str) -> String {
    text.graphemes(true).take_while(|g| !first_is_space(g)).collect::<String>().to_uppercase()
}

pub fn statements(text: &str) -> Vec<Range<usize>> {
    let units = units::of(text);
    let mut ranges = Vec::new();
    let mut current: Option<Range<usize>> = None;
    let end = |current: &mut Option<Range<usize>>, ranges: &mut Vec<Range<usize>>| {
        if let Some(range) = current.take().filter(|it| !it.is_empty()) {
            ranges.push(range);
        }
    };
    let mut at = 0;
    while at < units.len() {
        let line = units::line_range(&units, at);
        at = line.end;
        let content = trimmed(&units, line);
        if content.is_empty() {
            end(&mut current, &mut ranges);
            continue;
        }
        let text = units::text(&units, content.start, content.end);
        if text.starts_with('#') {
            end(&mut current, &mut ranges);
            continue;
        }
        let word = first_word(&text);
        if COMMANDS.contains(&word.as_str()) || METHODS.contains(&word.as_str()) {
            end(&mut current, &mut ranges);
            current = Some(content);
        } else if let Some(started) = current.as_ref() {
            current = Some(started.start..content.end);
        } else {
            current = Some(content);
        }
    }
    end(&mut current, &mut ranges);
    ranges
}

/// A statement's rest, read a character (grapheme) at a time.
struct Rest<'a> {
    graphemes: Vec<&'a str>,
    at: usize,
}

impl Rest<'_> {
    fn text(&self) -> String {
        self.graphemes[self.at..].concat()
    }

    fn is_blank(&self) -> bool {
        units::trim_space(&self.text()).is_empty()
    }

    /// The next whitespace-separated word, unquoted.
    fn word(&mut self) -> Option<String> {
        while self.at < self.graphemes.len() && first_is_space(self.graphemes[self.at]) {
            self.at += 1;
        }
        let start = self.at;
        while self.at < self.graphemes.len() && !first_is_space(self.graphemes[self.at]) {
            self.at += 1;
        }
        (self.at > start).then(|| self.graphemes[start..self.at].concat())
    }

    /// The next name: a word, or a `"double-quoted"` one — `""` the empty name.
    fn token(&mut self) -> Result<Option<String>, Problem> {
        while self.at < self.graphemes.len()
            && (self.graphemes[self.at] == " " || self.graphemes[self.at] == "\t")
        {
            self.at += 1;
        }
        let Some(first) = self.graphemes.get(self.at).copied().filter(|it| *it != "\n") else {
            return Ok(None);
        };
        if first != "\"" {
            let start = self.at;
            while self.at < self.graphemes.len() && !first_is_space(self.graphemes[self.at]) {
                self.at += 1;
            }
            return Ok(Some(self.graphemes[start..self.at].concat()));
        }
        let mut out = String::new();
        let mut index = self.at + 1;
        let mut escaped = false;
        while index < self.graphemes.len() {
            let c = self.graphemes[index];
            if escaped {
                out.push_str(c);
                escaped = false;
            } else if c == "\\" {
                escaped = true;
            } else if c == "\"" {
                self.at = index + 1;
                return Ok(Some(out));
            } else {
                out.push_str(c);
            }
            index += 1;
        }
        Err(Problem("A quote isn't closed.".into()))
    }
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

pub fn parse(statement: &str) -> Result<Command, Problem> {
    let text = units::trim_space(statement);
    let mut rest = Rest { graphemes: text.graphemes(true).collect(), at: 0 };
    let first = rest.word().ok_or_else(|| Problem("No command.".into()))?;
    let verb = first.to_uppercase();
    match verb.as_str() {
        "USE" => match rest.token()? {
            Some(vhost) if rest.is_blank() => Ok(Command::Use(vhost)),
            _ => Err(Problem("USE takes a vhost: USE /".into())),
        },
        "PEEK" => {
            let queue = rest
                .token()?
                .ok_or_else(|| Problem("PEEK takes a queue: PEEK orders 10".into()))?;
            let mut count = None;
            if let Some(n) = rest.word() {
                match n.parse::<i64>() {
                    Ok(number) if number > 0 => count = Some(number),
                    _ => {
                        return Err(Problem(format!("PEEK's count is a number above 0, not {n}.")));
                    }
                }
            }
            if !rest.is_blank() {
                return Err(Problem("PEEK takes a queue and a count, nothing more.".into()));
            }
            Ok(Command::Peek { queue, count })
        }
        "PUBLISH" => {
            let missing = || {
                Problem("PUBLISH takes an exchange, a routing key and the payload: PUBLISH amq.default orders {\"id\": 1}".into())
            };
            let exchange = rest.token()?.ok_or_else(missing)?;
            let routing_key = rest.token()?.ok_or_else(missing)?;
            // One space after the key, then the payload exactly as written.
            if rest.graphemes.get(rest.at).is_some_and(|it| *it == " " || *it == "\t") {
                rest.at += 1;
            }
            Ok(Command::Publish { exchange, routing_key, payload: rest.text() })
        }
        "PURGE" => match rest.token()? {
            Some(queue) if rest.is_blank() => Ok(Command::Purge(queue)),
            _ => Err(Problem("PURGE takes a queue: PURGE orders".into())),
        },
        _ if METHODS.contains(&verb.as_str()) => {
            let line_end = rest.graphemes[rest.at..]
                .iter()
                .position(|it| *it == "\n")
                .map_or(rest.graphemes.len(), |it| rest.at + it);
            let line = rest.graphemes[rest.at..line_end].concat();
            let path = trim_blanks(&line);
            if !(path.starts_with("/api/") || path == "/api") {
                return Err(Problem(format!(
                    "{verb} takes a management API path: {verb} /api/queues"
                )));
            }
            if path.contains(' ') {
                return Err(Problem("A path has no spaces — percent-encode them (%20).".into()));
            }
            let body = units::trim_space(&rest.graphemes[line_end..].concat()).to_string();
            Ok(Command::Api {
                method: verb,
                path: path.to_string(),
                body: (!body.is_empty()).then_some(body),
            })
        }
        _ => Err(Problem(format!(
            "RabbitMQ's console takes USE, PEEK, PUBLISH, PURGE, or GET/PUT/POST/DELETE /api/… — not {first}."
        ))),
    }
}

pub fn verb(statement: &str) -> String {
    first_word(units::trim_space(statement))
}

pub fn only_reads(statement: &str) -> bool {
    match parse(statement) {
        Ok(Command::Use(_) | Command::Peek { .. }) => true,
        Ok(Command::Api { method, .. }) => method == "GET",
        _ => false,
    }
}

/// Paths an agent is asked about even though they only read.
pub const PRIVATE_PATHS: [&str; 4] =
    ["/api/users", "/api/definitions", "/api/parameters", "/api/global-parameters"];

/// PEEK isn't among them: its messages go back marked redelivered.
pub fn agent_reads(statement: &str) -> bool {
    if !only_reads(statement) {
        return false;
    }
    match parse(statement) {
        Ok(Command::Peek { .. }) => false,
        Ok(Command::Api { path, .. }) => {
            let bare = path.split('?').find(|it| !it.is_empty()).unwrap_or(&path);
            !PRIVATE_PATHS.iter().any(|it| bare == *it || bare.starts_with(&format!("{it}/")))
        }
        _ => true,
    }
}

pub fn danger(statement: &str) -> Option<String> {
    match parse(statement) {
        Ok(Command::Purge(queue)) => {
            Some(format!("PURGE deletes every ready message in {queue} — they can't be got back."))
        }
        Ok(Command::Api { method, path, .. }) if method == "DELETE" => {
            Some(format!("DELETE {path} removes it — a queue's messages with it."))
        }
        _ => None,
    }
}

pub fn subject(statement: &str) -> Option<String> {
    match parse(statement).ok()? {
        Command::Use(vhost) => Some(vhost),
        Command::Peek { queue, .. } | Command::Purge(queue) => Some(queue),
        Command::Publish { exchange, .. } => Some(exchange_name(&exchange)),
        Command::Api { path, .. } => Some(path),
    }
}

/// `""` is the default exchange, which the API calls `amq.default`.
pub fn exchange_name(name: &str) -> String {
    if name.is_empty() { "amq.default".into() } else { name.into() }
}

/// A name as the console takes it: quoted only when it has to be.
pub fn quoted(name: &str) -> String {
    if !name.is_empty()
        && !name.chars().any(|c| c.is_whitespace() || c == '"' || c == '\\')
        && !name.starts_with('#')
    {
        return name.into();
    }
    format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
}

/// A path segment as the API takes it: the vhost `/` is `%2F`.
pub fn segment(name: &str) -> String {
    s3::encode(name)
}

/// An exchange's name in the tree, apart from the queues'.
pub const EXCHANGE_PREFIX: &str = "exchange:";

/// What the panel's "Select Top" runs: a queue's first messages, an
/// exchange's bindings.
pub fn browse(table: &CatalogTable, limit: usize) -> String {
    if let Some(name) = table.name.strip_prefix(EXCHANGE_PREFIX) {
        return format!(
            "GET /api/exchanges/{}/{}/bindings/source",
            segment(&table.schema),
            segment(name)
        );
    }
    format!("PEEK {} {}", quoted(&table.name), limit.min(100))
}

fn count(object: &Map<String, Value>, key: &str) -> i64 {
    object
        .get(key)
        .and_then(|it| it.as_i64().or_else(|| it.as_f64().map(|it| it as i64)))
        .unwrap_or(0)
}

/// A queue's line in the tree: its type, its messages, its consumers.
pub fn queue_detail(queue: &Map<String, Value>) -> String {
    let mut parts = Vec::new();
    if let Some(kind) = queue.get("type").and_then(Value::as_str).filter(|it| *it != "classic") {
        parts.push(kind.to_string());
    }
    parts.push(format!("{} ready", count(queue, "messages_ready")));
    if count(queue, "messages_unacknowledged") > 0 {
        parts.push(format!("{} unacked", count(queue, "messages_unacknowledged")));
    }
    let consumers = count(queue, "consumers");
    parts.push(format!("{consumers} consumer{}", if consumers == 1 { "" } else { "s" }));
    if let Some(state) =
        queue.get("state").and_then(Value::as_str).filter(|it| !["running", "idle"].contains(it))
    {
        parts.push(state.to_string());
    }
    parts.join(" · ")
}

/// The tree's leaves: a queue's bindings from exchanges, an exchange's to
/// queues and exchanges.
pub fn binding_columns(bindings: &[Map<String, Value>]) -> Vec<CatalogColumn> {
    let mut columns = Vec::new();
    for binding in bindings {
        let (Some(source), Some(destination)) = (
            binding.get("source").and_then(Value::as_str).filter(|it| !it.is_empty()),
            binding.get("destination").and_then(Value::as_str),
        ) else {
            continue;
        };
        let key = binding.get("routing_key").and_then(Value::as_str).unwrap_or_default();
        let shown = if key.is_empty() { "(no key)" } else { key };
        let to_exchange =
            binding.get("destination_type").and_then(Value::as_str) == Some("exchange");
        columns.push(CatalogColumn {
            table: if to_exchange {
                format!("{EXCHANGE_PREFIX}{destination}")
            } else {
                destination.to_string()
            },
            name: format!("← {source}"),
            kind: shown.to_string(),
            nullable: true,
        });
        columns.push(CatalogColumn {
            table: format!("{EXCHANGE_PREFIX}{source}"),
            name: format!("→ {}{destination}", if to_exchange { EXCHANGE_PREFIX } else { "" }),
            kind: shown.to_string(),
            nullable: true,
        });
    }
    columns
}

/// What PEEK read, a message a row.
pub fn messages(data: &[u8], limit: usize) -> Result<QueryResult, Problem> {
    let list: Vec<Map<String, Value>> = match serde_json::from_slice::<Value>(data) {
        Ok(Value::Array(items)) if items.iter().all(Value::is_object) => {
            items.into_iter().filter_map(|it| it.as_object().cloned()).collect()
        }
        _ => return Err(Problem("RabbitMQ's answer wasn't a list of messages.".into())),
    };
    let mut result = QueryResult {
        columns: [
            "#",
            "payload",
            "routing_key",
            "exchange",
            "redelivered",
            "properties",
            "headers",
            "bytes",
        ]
        .map(String::from)
        .to_vec(),
        types: ["", "", "", "", "", "json", "json", ""].map(String::from).to_vec(),
        ..QueryResult::default()
    };
    for (index, message) in list.iter().take(limit).enumerate() {
        let mut payload =
            message.get("payload").and_then(Value::as_str).unwrap_or_default().to_string();
        if message.get("payload_encoding").and_then(Value::as_str) == Some("base64") {
            payload = format!("base64:{payload}");
        }
        let mut properties =
            message.get("properties").and_then(Value::as_object).cloned().unwrap_or_default();
        let headers = properties.remove("headers");
        result.rows.push(vec![
            Some((index + 1).to_string()),
            Some(payload),
            Some(
                message.get("routing_key").and_then(Value::as_str).unwrap_or_default().to_string(),
            ),
            Some(exchange_name(
                message.get("exchange").and_then(Value::as_str).unwrap_or_default(),
            )),
            message.get("redelivered").and_then(json::text),
            if properties.is_empty() { None } else { json::text(&Value::Object(properties)) },
            headers
                .and_then(|it| {
                    it.as_object().filter(|it| !it.is_empty()).map(|it| Value::Object(it.clone()))
                })
                .and_then(|it| json::text(&it)),
            message.get("payload_bytes").and_then(json::text),
        ]);
    }
    result.truncated = list.len() > limit;
    Ok(result)
}

/// What a `get`'s last message says was left in the queue behind it.
pub fn ready_count(data: &[u8]) -> Option<i64> {
    let Ok(Value::Array(items)) = serde_json::from_slice::<Value>(data) else { return None };
    if !items.iter().all(Value::is_object) {
        return None;
    }
    items
        .last()?
        .get("message_count")
        .and_then(|it| it.as_i64().or_else(|| it.as_f64().map(|it| it as i64)))
}

/// Columns the management API's objects read best by, first.
pub const LEADING: [&str; 14] = [
    "name",
    "vhost",
    "type",
    "state",
    "messages",
    "messages_ready",
    "messages_unacknowledged",
    "consumers",
    "source",
    "destination",
    "destination_type",
    "routing_key",
    "user",
    "node",
];

/// Any management API answer as rows.
pub fn rows(data: &[u8], limit: usize) -> Result<QueryResult, Problem> {
    if data.is_empty() {
        return Ok(QueryResult::said("Done"));
    }
    let value: Value = serde_json::from_slice(data).map_err(|error| Problem(format!("{error}")))?;
    let mut message = None;
    let list: Vec<Value> = match &value {
        Value::Object(object) => match object.get("items").and_then(Value::as_array) {
            Some(items) => {
                if let (Some(page), Some(pages)) = (object.get("page"), object.get("page_count")) {
                    message = Some(format!(
                        "Page {} of {}",
                        json::text(page).unwrap_or_else(|| "?".into()),
                        json::text(pages).unwrap_or_else(|| "?".into())
                    ));
                }
                items.clone()
            }
            None => {
                let mut keys: Vec<&String> = object.keys().collect();
                keys.sort();
                return Ok(QueryResult {
                    columns: vec!["key".into(), "value".into()],
                    rows: keys
                        .iter()
                        .take(limit)
                        .map(|key| vec![Some((*key).clone()), json::text(&object[*key])])
                        .collect(),
                    truncated: keys.len() > limit,
                    ..QueryResult::default()
                });
            }
        },
        Value::Array(items) => items.clone(),
        other => {
            return Ok(QueryResult {
                columns: vec!["value".into()],
                rows: vec![vec![json::text(other)]],
                ..QueryResult::default()
            });
        }
    };
    let mut result = QueryResult { message, ..QueryResult::default() };
    let objects: Vec<&Map<String, Value>> = list.iter().filter_map(Value::as_object).collect();
    if objects.len() == list.len() && !objects.is_empty() {
        let keys: BTreeSet<&String> = objects.iter().flat_map(|it| it.keys()).collect();
        let mut columns: Vec<String> = LEADING
            .iter()
            .filter(|it| keys.iter().any(|key| key == *it))
            .map(|it| it.to_string())
            .collect();
        columns.extend(keys.into_iter().filter(|it| !LEADING.contains(&it.as_str())).cloned());
        result.rows = objects
            .iter()
            .take(limit)
            .map(|object| columns.iter().map(|it| object.get(it).and_then(json::text)).collect())
            .collect();
        result.columns = columns;
    } else {
        result.columns = vec!["value".into()];
        result.rows = list.iter().take(limit).map(|it| vec![json::text(it)]).collect();
    }
    result.truncated = list.len() > limit;
    Ok(result)
}

/// What a server over HTTP said when it refused (Swift's
/// `HTTPDriverTransport.said`): a JSON `message`/`error`, else its text.
pub fn http_said(data: &[u8], status: u16, title: &str) -> String {
    if let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) {
        for key in ["message", "Message", "error", "err"] {
            if let Some(text) = object.get(key).and_then(Value::as_str).filter(|it| !it.is_empty())
            {
                return text.to_string();
            }
        }
    }
    let head = String::from_utf8_lossy(&data[..data.len().min(2000)]).into_owned();
    let text = units::trim_space(&head);
    if text.is_empty() { format!("{title} answered {status}.") } else { text.to_string() }
}

/// What RabbitMQ said when it refused: `error: reason`, else its text.
pub fn said(data: &[u8], status: u16) -> String {
    if let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) {
        let error = object.get("error").and_then(Value::as_str).unwrap_or_default();
        let reason = object.get("reason").and_then(Value::as_str).unwrap_or_default();
        let mut both: Vec<&str> = Vec::new();
        for part in [error, reason] {
            if !part.is_empty() && !both.contains(&part) {
                both.push(part);
            }
        }
        if !both.is_empty() {
            return both.join(": ");
        }
    }
    http_said(data, status, "RabbitMQ")
}
