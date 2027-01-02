//! A saved response example (Swift's `BruExample`): Bruno's `example { … }`
//! block, one a block, after `docs` in a request's `.bru` (bruno-lang's
//! `example/` grammar). Its body has a grammar of its own — `request: {`,
//! `response: {`, keys with a colon before their brace — so `BruFile` keeps
//! it as text and it is read here.
//!
//! Bruno refuses an example with a key it doesn't know, so nothing of
//! Overterm's is ever added as a key: what a mock is told about an example
//! lives in its description.

use crate::bru::{Block, BruFile, Content, Pair};

/// The request's body: its block (`body:json`) and text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RequestBody {
    pub block: String,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Example {
    pub name: String,
    pub description: String,
    pub url: String,
    pub method: String,
    /// The request's body mode as Bruno says it (`json`, `formUrlEncoded`…).
    pub mode: Option<String>,
    pub query_params: Vec<Pair>,
    pub path_params: Vec<Pair>,
    pub request_headers: Vec<Pair>,
    pub request_body: Option<RequestBody>,
    pub status: Option<i64>,
    pub status_text: Option<String>,
    pub response_headers: Vec<Pair>,
    /// `json`, `text`, `xml`, `html`, `binary` (base64) — as Bruno writes it.
    pub body_type: Option<String>,
    pub body: Option<String>,
}

impl Example {
    pub fn new(name: impl Into<String>) -> Example {
        Example {
            name: name.into(),
            description: String::new(),
            url: String::new(),
            method: "get".into(),
            mode: None,
            query_params: Vec::new(),
            path_params: Vec::new(),
            request_headers: Vec::new(),
            request_body: None,
            status: None,
            status_text: None,
            response_headers: Vec::new(),
            body_type: None,
            body: None,
        }
    }
}

/// What a block's text says: a key and a value, a dictionary, or text (a
/// `'''` value, a request body).
enum Node {
    Value(String),
    Dictionary(Vec<Entry>),
    Text(String),
}

struct Entry {
    key: String,
    enabled: bool,
    node: Node,
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

/// Drops up to `count` spaces from the start of each line.
fn outdent(lines: &[&str], count: usize) -> String {
    lines.iter().map(|line| &line[count.min(indent(line))..]).collect::<Vec<_>>().join("\n")
}

fn trim_spaces(text: &str) -> &str {
    crate::import::trim_spaces(text)
}

/// A dictionary's entries, to its closing `}` (or the end).
fn entries(lines: &[&str], index: &mut usize) -> Vec<Entry> {
    let mut found = Vec::new();
    while *index < lines.len() {
        let line = lines[*index];
        let trimmed = trim_spaces(line);
        *index += 1;
        if trimmed.is_empty() {
            continue;
        }
        if trimmed == "}" {
            return found;
        }
        // `params:query: {`, `body:json: {`: the key's own colons kept.
        let mut opened: Option<Pair> = None;
        if let Some(before) = trimmed.strip_suffix('{')
            && let Some(key) = trim_spaces(before).strip_suffix(':')
        {
            let mut key = key;
            let enabled = !key.starts_with('~');
            if !enabled {
                key = &key[1..];
            }
            if key.starts_with('"') && key.ends_with('"') && key.chars().count() >= 2 {
                key = &key[1..key.len() - 1];
            }
            let mut pair = Pair::new(trim_spaces(key), "{");
            pair.enabled = enabled;
            opened = Some(pair);
        }
        let Some(pair) = opened.or_else(|| Pair::parse(trimmed)) else { continue };
        let at = indent(line);
        if pair.value == "{" {
            if pair.key.starts_with("body:") {
                // A request body: its text, to the brace at the key's place.
                let start = *index;
                while *index < lines.len()
                    && !(trim_spaces(lines[*index]) == "}" && indent(lines[*index]) <= at)
                {
                    *index += 1;
                }
                let text = outdent(&lines[start..*index], at + 2);
                *index += 1;
                found.push(Entry { key: pair.key, enabled: pair.enabled, node: Node::Text(text) });
            } else {
                let inner = entries(lines, index);
                found.push(Entry {
                    key: pair.key,
                    enabled: pair.enabled,
                    node: Node::Dictionary(inner),
                });
            }
        } else if pair.value == "'''" {
            let start = *index;
            while *index < lines.len() && trim_spaces(lines[*index]) != "'''" {
                *index += 1;
            }
            let text = outdent(&lines[start..*index], at + 2);
            *index += 1;
            found.push(Entry { key: pair.key, enabled: pair.enabled, node: Node::Text(text) });
        } else {
            found.push(Entry {
                key: pair.key,
                enabled: pair.enabled,
                node: Node::Value(pair.value),
            });
        }
    }
    found
}

fn dictionary<'e>(entries: &'e [Entry], key: &str) -> &'e [Entry] {
    for entry in entries.iter().filter(|it| it.key == key) {
        if let Node::Dictionary(inner) = &entry.node {
            return inner;
        }
    }
    &[]
}

fn string(entries: &[Entry], key: &str) -> Option<String> {
    entries.iter().find(|it| it.key == key).and_then(|entry| match &entry.node {
        Node::Value(value) | Node::Text(value) => Some(value.clone()),
        Node::Dictionary(_) => None,
    })
}

fn pairs(entries: &[Entry]) -> Vec<Pair> {
    entries
        .iter()
        .filter_map(|entry| match &entry.node {
            Node::Value(value) | Node::Text(value) => {
                let mut pair = Pair::new(entry.key.clone(), value.clone());
                pair.enabled = entry.enabled;
                Some(pair)
            }
            Node::Dictionary(_) => None,
        })
        .collect()
}

impl Example {
    /// The block's text, its two spaces already taken off (`BruFile`).
    pub fn parse(text: &str) -> Example {
        let lines: Vec<&str> =
            text.split('\n').map(|it| it.strip_suffix('\r').unwrap_or(it)).collect();
        let mut index = 0;
        let top = entries(&lines, &mut index);
        let request = dictionary(&top, "request");
        let response = dictionary(&top, "response");
        let status = dictionary(response, "status");
        let body = dictionary(response, "body");
        Example {
            name: string(&top, "name").unwrap_or_default(),
            description: string(&top, "description").unwrap_or_default(),
            url: string(request, "url").unwrap_or_default(),
            method: string(request, "method").unwrap_or_else(|| "get".into()),
            mode: string(request, "mode"),
            query_params: pairs(dictionary(request, "params:query")),
            path_params: pairs(dictionary(request, "params:path")),
            request_headers: pairs(dictionary(request, "headers")),
            request_body: request.iter().find(|it| it.key.starts_with("body:")).and_then(|entry| {
                match &entry.node {
                    Node::Text(text) => {
                        Some(RequestBody { block: entry.key.clone(), text: text.clone() })
                    }
                    _ => None,
                }
            }),
            status: string(status, "code").and_then(|it| trim_spaces(&it).parse().ok()),
            status_text: string(status, "text"),
            response_headers: pairs(dictionary(response, "headers")),
            body_type: string(body, "type"),
            body: string(body, "content"),
        }
    }

    /// The block's text as Bruno's writer (`example/jsonToBru.js`) lays it
    /// out, before `BruFile` indents it into `example { … }`.
    pub fn text(&self) -> String {
        let mut out = format!("name: {}\n", self.name.replace('\n', " "));
        if !self.description.is_empty() {
            if self.description.contains('\n') {
                out += &format!("description: '''\n{}\n'''\n", indented(&self.description, 2));
            } else {
                out += &format!("description: {}\n", self.description);
            }
        }
        out += "\nrequest: {\n";
        out += &format!("  url: {}\n", self.url);
        out += &format!("  method: {}\n", self.method);
        if let Some(mode) = &self.mode {
            out += &format!("  mode: {mode}\n");
        }
        for (block, pairs) in [
            ("params:query", &self.query_params),
            ("params:path", &self.path_params),
            ("headers", &self.request_headers),
        ] {
            if !pairs.is_empty() {
                out += &format!("\n  {block}: {{\n{}\n  }}\n", pair_lines(pairs, 4));
            }
        }
        if let Some(body) = self.request_body.as_ref().filter(|it| !it.text.is_empty()) {
            out += &format!("\n  {}: {{\n{}\n  }}\n", body.block, indented(&body.text, 4));
        }
        out += "}\n\nresponse: {\n";
        out += "  headers: {\n";
        if !self.response_headers.is_empty() {
            out += &pair_lines(&self.response_headers, 4);
            out += "\n";
        }
        out += "  }\n";
        if self.status.is_some() || self.status_text.is_some() {
            out += "\n  status: {\n";
            if let Some(status) = self.status {
                out += &format!("    code: {status}\n");
            }
            if let Some(text) = &self.status_text {
                out += &format!("    text: {text}\n");
            }
            out += "  }\n";
        }
        if self.body_type.is_some() || self.body.is_some() {
            out += "\n  body: {\n";
            if let Some(kind) = &self.body_type {
                out += &format!("    type: {kind}\n");
            }
            if let Some(body) = &self.body {
                out += &format!("    content: '''\n{}\n    '''\n", indented(body, 6));
            }
            out += "  }\n";
        }
        out += "}";
        out
    }

    /// The block as the file holds it.
    pub fn block(&self) -> Block {
        Block::new("example", Content::Text(self.text()))
    }
}

/// A key as Bruno's `quoteKey` writes it: quoted when it holds a colon, a
/// quote, a brace or a space.
pub fn quote_key(key: &str) -> String {
    if !key.contains([':', '"', '{', '}', ' ']) {
        return key.to_owned();
    }
    format!("\"{}\"", key.replace('"', "\\\""))
}

fn indented(text: &str, count: usize) -> String {
    let pad = " ".repeat(count);
    text.split('\n').map(|line| format!("{pad}{line}")).collect::<Vec<_>>().join("\n")
}

fn pair_lines(pairs: &[Pair], count: usize) -> String {
    // A value is one line in this grammar: a newline in one is a space.
    let lines: Vec<String> = pairs
        .iter()
        .map(|it| {
            format!(
                "{}{}: {}",
                if it.enabled { "" } else { "~" },
                quote_key(&it.key),
                it.value.replace('\n', " ")
            )
        })
        .collect();
    indented(&lines.join("\n"), count)
}

impl BruFile {
    /// The request's saved examples, in the file's order.
    pub fn examples(&self) -> Vec<Example> {
        self.blocks_named("example")
            .filter_map(|block| match &block.content {
                Content::Text(text) => Some(Example::parse(text)),
                _ => None,
            })
            .collect()
    }

    /// Adds an example after the last one (after `docs` for the first),
    /// every other byte of the file kept.
    pub fn add_example(&mut self, example: &Example) {
        self.append(example.block());
    }
}

/// Headers a saved example leaves out: a cookie the server set, and what
/// describes the connection rather than the answer.
pub const DROPPED_HEADERS: [&str; 7] = [
    "set-cookie",
    "date",
    "content-length",
    "connection",
    "keep-alive",
    "transfer-encoding",
    "content-encoding",
];

impl Example {
    /// A response as Bruno's example block (Swift's
    /// `APIRequestModel.example(named:file:response:)`): the request as the
    /// file writes it — its `{{variables}}`, never their values — and the
    /// response's status, headers and body; a body that isn't text, base64.
    pub fn of_response(
        name: &str,
        file: &BruFile,
        status: i64,
        status_text: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Example {
        let kind = headers
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
            .map(|(_, value)| value.to_lowercase())
            .unwrap_or_default();
        let (body_type, text) = match std::str::from_utf8(body) {
            Ok(text) if !body.contains(&0) => {
                let kind = if kind.contains("json") {
                    "json"
                } else if kind.contains("xml") {
                    "xml"
                } else if kind.contains("html") {
                    "html"
                } else {
                    "text"
                };
                (kind, text.to_owned())
            }
            _ => ("binary", crate::protobuf::base64(body)),
        };
        let mode = file.body_mode();
        let request_body =
            mode.block().filter(|block| crate::bru::is_text_block(block)).and_then(|block| {
                let text = file.text_block(&block)?;
                (!text.is_empty()).then(|| RequestBody { block, text: text.to_owned() })
            });
        Example {
            name: name.to_owned(),
            description: String::new(),
            url: file.url(),
            method: file.method().to_lowercase(),
            mode: (mode != crate::request::BodyMode::None).then(|| mode.raw().to_owned()),
            query_params: file.pairs("params:query"),
            path_params: file.pairs("params:path"),
            request_headers: file.pairs("headers"),
            request_body,
            status: Some(status),
            status_text: Some(status_text.to_owned()),
            response_headers: headers
                .iter()
                .filter(|(name, _)| !DROPPED_HEADERS.contains(&name.to_lowercase().as_str()))
                .map(|(name, value)| Pair::new(name, value))
                .collect(),
            body_type: Some(body_type.into()),
            body: Some(text),
        }
    }

    /// A name no example of `file` has yet: `200 OK`, `200 OK 2`…
    pub fn unique_name(base: &str, file: &BruFile) -> String {
        let taken: Vec<String> = file.examples().into_iter().map(|it| it.name).collect();
        if !taken.iter().any(|it| it == base) {
            return base.to_owned();
        }
        (2..).map(|n| format!("{base} {n}")).find(|it| !taken.contains(it)).unwrap_or_default()
    }
}
