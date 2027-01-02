//! The API client's tools for agents (Swift's `APIMCP`), as far as they are
//! pure: what each tool says of itself — held to the bridge's list
//! (`Tests/Answers/bridge/tools.jsonl`) —, their arguments as read, and
//! what an agent is told of a result: credentials masked, every secret
//! value of the checkout's collections taken out. Running a tool — asking
//! the person, sending — is the desktop's.

use overterm_api::bru::{BruFile, Pair};
use overterm_api::import::{Json, parse_json_fragment, pretty_json, serialized};
use overterm_api::protobuf::Value;
use overterm_api::request::{AuthMode, BodyMode};
use overterm_api::response::{format_duration, format_size, status_text};
use overterm_masking::names::{is_secret, mask, mask_url};
use serde_json::{Map, Value as Argument, json};
use unicode_normalization::UnicodeNormalization;

use crate::execution::RunResult;
use crate::grpc::{Outcome, status_name};
use crate::runner::{Entry, State};

/// What a tool does, as the bridge's annotations say it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Does {
    /// Reads the checkout's collection only.
    Reads,
    /// Reads a server: open world.
    ReadsOutside,
    /// Sends: open world, and what it sends may change something.
    SendsOutside,
}

impl Does {
    /// `readOnlyHint`, `destructiveHint`, `openWorldHint`.
    pub fn hints(self) -> (bool, bool, bool) {
        match self {
            Does::Reads => (true, false, false),
            Does::ReadsOutside => (true, false, true),
            Does::SendsOutside => (false, true, true),
        }
    }
}

/// One tool.
#[derive(Clone, Debug, PartialEq)]
pub struct Definition {
    pub name: &'static str,
    pub description: &'static str,
    pub schema: Argument,
    pub does: Does,
}

impl Definition {
    /// As `tools/list` gives it.
    pub fn described(&self) -> Argument {
        let (read_only, destructive, open_world) = self.does.hints();
        json!({
            "name": self.name, "description": self.description, "inputSchema": self.schema,
            "annotations": {
                "readOnlyHint": read_only, "destructiveHint": destructive, "openWorldHint": open_world,
            },
        })
    }
}

fn schema(properties: Argument, required: &[&str]) -> Argument {
    json!({"type": "object", "properties": properties, "required": required})
}

const REQUEST: &str = "Its path in the collection (Users/List.bru) or its name.";
const ENVIRONMENT: &str = "An environment's name; the one the user picked if omitted.";
const MAX_BODY: &str = "How much of the body to return (default 20000).";

/// Every API tool, in the order Swift lists them.
pub fn definitions() -> Vec<Definition> {
    vec![
        Definition {
            name: "api_collections",
            description: "The Bruno collection in your checkout: its requests (method, name, path) by folder, and its environments. Requests are .bru files you can edit; api_send runs one.",
            schema: schema(json!({}), &[]),
            does: Does::Reads,
        },
        Definition {
            name: "api_send",
            description: "Send one of the collection's requests — its scripts, assertions and tests run as in Bruno — and get the response and the test results. GET, HEAD and OPTIONS go at once; any other method is asked of the user first. Production environments are closed to agents unless the user allows asking.",
            schema: schema(
                json!({
                    "request": {"type": "string", "description": REQUEST},
                    "environment": {"type": "string", "description": ENVIRONMENT},
                    "max_body_chars": {"type": "integer", "description": MAX_BODY},
                }),
                &["request"],
            ),
            does: Does::SendsOutside,
        },
        Definition {
            name: "api_request",
            description: "Send a one-off HTTP request (not saved): {{variables}} of the collection's environment are filled in. GET, HEAD and OPTIONS go at once; any other method is asked of the user first; production environments are closed to agents unless the user allows asking.",
            schema: schema(
                json!({
                    "method": {"type": "string", "description": "GET, POST, PUT, PATCH, DELETE… (default GET)."},
                    "url": {"type": "string", "description": "The URL; {{baseUrl}}/path works."},
                    "headers": {"type": "object", "description": "Header names to values."},
                    "body": {"description": "A JSON value, or text."},
                    "environment": {"type": "string", "description": ENVIRONMENT},
                    "max_body_chars": {"type": "integer", "description": MAX_BODY},
                }),
                &["url"],
            ),
            does: Does::SendsOutside,
        },
        Definition {
            name: "api_run",
            description: "Run the whole collection, or one folder, in order — as Bruno's runner does — and get each request's status and failing tests. Every run is asked of the user first, and the user sees it in Overterm.",
            schema: schema(
                json!({
                    "folder": {"type": "string", "description": "A folder's path or name; the whole collection if omitted."},
                    "environment": {"type": "string", "description": ENVIRONMENT},
                }),
                &[],
            ),
            does: Does::SendsOutside,
        },
        Definition {
            name: "api_compare",
            description: "Send one of the collection's requests and compare its response with the request's baseline — the response kept before a change — ignoring the JSON fields named (ids, timestamps). Without a baseline, with the previous response; with neither, this response becomes the baseline. Asked as api_send is.",
            schema: schema(
                json!({
                    "request": {"type": "string", "description": REQUEST},
                    "environment": {"type": "string", "description": ENVIRONMENT},
                    "ignore": {
                        "type": "array", "items": {"type": "string"},
                        "description": "JSON fields left out of the comparison: `id` anywhere, `user.id` at a path's end, `*` any one key. Replaces the baseline's.",
                    },
                    "headers": {"type": "array", "items": {"type": "string"}, "description": "Headers compared besides Content-Type."},
                    "keep_as_baseline": {
                        "type": "boolean", "description": "Keep this response as the baseline afterwards, only where the request has none yet (default false).",
                    },
                }),
                &["request"],
            ),
            does: Does::SendsOutside,
        },
        Definition {
            name: "api_schema",
            description: "The schema behind one of the collection's GraphQL or gRPC requests: a GraphQL endpoint's types and fields (by introspection, as the request is sent), or a gRPC server's services, methods and message shapes (its .proto files, else reflection). Read as a GET is: at once, but production environments are closed to agents unless the user allows asking.",
            schema: schema(
                json!({
                    "request": {"type": "string", "description": "A GraphQL or gRPC request's path in the collection or its name."},
                    "environment": {"type": "string", "description": ENVIRONMENT},
                }),
                &["request"],
            ),
            does: Does::ReadsOutside,
        },
    ]
}

// MARK: Arguments

/// A text argument; an empty one is none.
pub fn text<'a>(arguments: &'a Map<String, Argument>, key: &str) -> Option<&'a str> {
    arguments.get(key).and_then(Argument::as_str).filter(|it| !it.is_empty())
}

/// How much of a body the agent asked for: 20,000 characters unless it
/// says, never under 1,000 nor over 200,000.
pub fn limit(arguments: &Map<String, Argument>) -> usize {
    let asked = arguments.get("max_body_chars").and_then(Argument::as_i64).unwrap_or(20_000);
    asked.clamp(1000, 200_000) as usize
}

/// A list of names: an array of texts, or one text split at commas (and
/// spaces) as `APIBaseline.fields` reads it.
pub fn names(arguments: &Map<String, Argument>, key: &str) -> Option<Vec<String>> {
    match arguments.get(key)? {
        Argument::Array(items) => {
            Some(items.iter().filter_map(Argument::as_str).map(str::to_owned).collect())
        }
        Argument::String(text) if !text.is_empty() => Some(
            text.split(|c: char| c == ',' || c.is_whitespace())
                .filter(|it| !it.is_empty())
                .map(str::to_owned)
                .collect(),
        ),
        _ => None,
    }
}

/// `api_request`'s request, as Swift makes it: its method (GET unless
/// said), no auth, its headers by name, its body JSON when it reads as
/// JSON, else text.
pub fn one_off_request(arguments: &Map<String, Argument>) -> Option<BruFile> {
    let address = text(arguments, "url")?;
    let method = text(arguments, "method").unwrap_or("GET").to_lowercase();
    let mut file = BruFile::new_request("Agent request", &method, address, 1);
    file.set_auth_mode(AuthMode::None);
    if let Some(Argument::Object(headers)) = arguments.get("headers") {
        let mut names: Vec<&String> = headers.keys().collect();
        names.sort();
        let pairs: Vec<Pair> = names
            .into_iter()
            .map(|name| {
                let value = match &headers[name] {
                    Argument::String(text) => text.clone(),
                    other => other.to_string(),
                };
                Pair::new(name, value)
            })
            .collect();
        file.set_pairs("headers", pairs, false);
    }
    if let Some(body) = arguments.get("body") {
        let text = match body {
            Argument::String(text) => text.clone(),
            other => parse_json_fragment(&other.to_string())
                .map(|it| pretty_json(&it))
                .unwrap_or_default(),
        };
        let mode =
            if parse_json_fragment(&text).is_some() { BodyMode::Json } else { BodyMode::Text };
        file.set_body_mode(mode);
        file.set_body(mode, Some(&text));
    }
    Some(file)
}

// MARK: What an agent is told

/// The marker a secret value is replaced with.
pub const SECRET: &str = "‹secret›";

/// Headers that carry a credential though their names don't say so.
const CREDENTIAL_HEADERS: [&str; 3] = ["cookie", "set-cookie", "proxy-authorization"];

/// A string as `JSONSerialization` writes it, without its quotes: slashes
/// escaped or not.
fn json_quoted(text: &str, slashes: bool) -> String {
    let written = serialized(&Json::String(text.into()));
    let inner = &written[1..written.len() - 1];
    if slashes { inner.replace('/', "\\/") } else { inner.to_owned() }
}

/// Each secret value (four characters or more: shorter ones would mask
/// ordinary text) replaced by a marker — as written, as it reads once a
/// URL has percent-encoded it, form-encoded, and in a JSON string, where a
/// server that echoes it puts it.
pub fn redact(text: &str, secrets: &[&str]) -> String {
    let mut forms: Vec<String> = Vec::new();
    for secret in secrets.iter().filter(|it| it.chars().count() >= 4) {
        for form in [
            (*secret).to_owned(),
            overterm_api::url::query_encode(secret),
            overterm_api::url::form_encode(secret),
            json_quoted(secret, true),
            json_quoted(secret, false),
        ] {
            if !forms.contains(&form) {
                forms.push(form);
            }
        }
    }
    forms.sort_by_key(|it| std::cmp::Reverse(it.chars().count()));
    let mut out = text.to_owned();
    for form in &forms {
        out = out.replace(form.as_str(), SECRET);
        // A combining mark after a letter hides it from a literal search:
        // the text is then read as Foundation compares it, composed.
        if !out.is_ascii() {
            let composed: String = form.nfc().collect();
            let whole: String = out.nfc().collect();
            if whole.contains(composed.as_str()) {
                out = whole.replace(composed.as_str(), SECRET);
            }
        }
    }
    out
}

/// A header's value as an agent reads it: a credential's masked.
pub fn masked_header(name: &str, value: &str) -> String {
    if is_secret(name) || CREDENTIAL_HEADERS.contains(&name.to_lowercase().as_str()) {
        mask(value)
    } else {
        value.to_owned()
    }
}

/// A URL as an agent reads it: its password, and every query value whose
/// name looks secret (`api_key`, `token`, `sig`…), masked — the pairs
/// masked as written.
pub fn masked_url(address: &str) -> String {
    let text = mask_url(address);
    let Some(question) = text.find('?') else { return text };
    let fragment = text[question..].find('#').map(|it| question + it);
    let query = &text[question + 1..fragment.unwrap_or(text.len())];
    let pairs: Vec<String> = query
        .split('&')
        .map(|pair| {
            let Some(equals) = pair.find('=') else { return pair.to_owned() };
            let written = &pair[..equals];
            let name =
                overterm_api::import::percent_decode(written).unwrap_or_else(|| written.to_owned());
            let secret =
                is_secret(&name) || ["sig", "signature"].contains(&name.to_lowercase().as_str());
            if secret && equals + 1 < pair.len() {
                format!("{written}=••••••")
            } else {
                pair.to_owned()
            }
        })
        .collect();
    format!(
        "{}{}{}",
        &text[..=question],
        pairs.join("&"),
        fragment.map(|it| &text[it..]).unwrap_or_default()
    )
}

/// What an agent reads when the Runner is busy.
pub fn run_busy(title: &str) -> String {
    format!(
        "A run of “{title}” is going on in Overterm's Runner; api_run waits for nobody and cancels nothing. Call it again once that run has finished, or use api_send for one request."
    )
}

/// A protobuf value as Swift's `JSONValue.pretty` writes it.
fn pretty(value: &Value) -> String {
    fn json(value: &Value) -> Json {
        match value {
            Value::Null => Json::Null,
            Value::Bool(it) => Json::Bool(*it),
            Value::Int(it) => Json::Integer(it.to_string()),
            Value::Double(it) => Json::Float(*it),
            Value::String(it) => Json::String(it.clone()),
            Value::Array(items) => Json::Array(items.iter().map(json).collect()),
            Value::Object(entries) => {
                Json::Object(entries.iter().map(|(k, v)| (k.clone(), json(v))).collect())
            }
        }
    }
    serialized(&json(value))
}

/// The first `count` characters of `text`.
fn prefix(text: &str, count: usize) -> &str {
    text.char_indices().nth(count).map_or(text, |(at, _)| &text[..at])
}

/// A gRPC call as an agent is told it: the method and where, the status,
/// the metadata that came back (credentials masked), what was sent and
/// every reply. `error`: why it ended without a status.
pub fn grpc_report(result: &Outcome, error: Option<&str>, address: &str, limit: usize) -> String {
    let method = if result.method.is_empty() { "(no method)" } else { &result.method };
    let kind = if result.kind.is_empty() { String::new() } else { format!(" — {}", result.kind) };
    let mut lines = vec![format!("gRPC {method}{kind} at {}", mask_url(address))];
    if let Some(error) = error {
        lines.push(format!("Error: {error}"));
    }
    if let Some(status) = result.status {
        let message = if result.status_message.is_empty() {
            String::new()
        } else {
            format!(" — {}", result.status_message)
        };
        lines.push(format!(
            "Status: {} ({status}){message} — {}",
            status_name(status),
            format_duration(result.duration.as_secs_f64() * 1000.0)
        ));
    }
    let masked = |line: &String| match line.split_once(": ") {
        Some((name, value)) => format!("{name}: {}", masked_header(name, value)),
        None => line.clone(),
    };
    if !result.headers.is_empty() {
        let shown: Vec<String> = result.headers.iter().map(masked).collect();
        lines.push(format!("Headers:\n{}", shown.join("\n")));
    }
    if !result.trailers.is_empty() {
        let shown: Vec<String> = result.trailers.iter().map(masked).collect();
        lines.push(format!("Trailers:\n{}", shown.join("\n")));
    }
    if !result.sent.is_empty() {
        let sent: Vec<String> = result.sent.iter().map(pretty).collect();
        lines.push(format!("Sent:\n{}", sent.join("\n")));
    }
    if result.status.is_some() {
        let mut received = result.received.iter().map(pretty).collect::<Vec<_>>().join("\n");
        if received.chars().count() > limit {
            received = format!("{}\n… cut at {limit} characters", prefix(&received, limit));
        }
        let count = result.received.len();
        let plural = if count == 1 { "" } else { "s" };
        lines.push(format!("Received ({count} message{plural}):\n{received}"));
    }
    lines.join("\n")
}

/// A request's result as an agent is told it: the request, its undefined
/// variables, the response (secret headers masked) cut at `limit`, the
/// tests and the console. `redact` it before it goes.
pub fn report(result: &RunResult, limit: usize) -> String {
    let mut lines = Vec::new();
    if let Some(plan) = &result.plan {
        lines.push(format!("{} {}", plan.method, masked_url(&plan.url)));
        if !plan.unresolved.is_empty() {
            lines.push(format!("Undefined variables: {}", plan.unresolved.join(", ")));
        }
    }
    if let Some(error) = &result.error {
        lines.push(format!("Error: {error}"));
    }
    if let Some(response) = &result.response {
        lines.push(format!(
            "{} {} — {}, {}",
            response.status,
            status_text(response.status),
            format_duration(response.duration),
            format_size(response.body.len())
        ));
        let headers: Vec<String> = response
            .headers
            .iter()
            .map(|(name, value)| format!("{name}: {}", masked_header(name, value)))
            .collect();
        lines.push(headers.join("\n"));
        let (mut body, _, _) = overterm_api::response::format(&response.body);
        if body.chars().count() > limit {
            body = format!("{}\n… ({} bytes in all)", prefix(&body, limit), response.body.len());
        }
        lines.push(String::new());
        lines.push(body);
    }
    if !result.tests.is_empty() {
        lines.push(String::new());
        lines.push(format!("Tests: {}/{} passed", result.passed(), result.tests.len()));
        for test in &result.tests {
            let mark = if test.passed { "✓" } else { "✗" };
            let error = test.error.as_ref().map(|it| format!(" — {it}")).unwrap_or_default();
            lines.push(format!("{mark} {}{error}", test.name));
        }
    }
    if !result.logs.is_empty() {
        lines.push(String::new());
        lines.push("Console:".into());
        lines.extend(result.logs.iter().map(|(level, text)| format!("[{}] {text}", level.raw())));
    }
    lines.join("\n")
}

/// A run as an agent is told it: how many ran and passed, then a line a
/// request with its failing tests under it.
pub fn summary(entries: &[Entry], title: &str) -> String {
    let done: Vec<&Entry> = entries.iter().filter(|it| it.state == State::Done).collect();
    let failed = done.iter().filter(|it| !it.passed()).count();
    let mut lines = vec![format!(
        "Ran {title}: {} of {} requests, {} passed, {failed} failed.",
        done.len(),
        entries.len(),
        done.len() - failed
    )];
    for entry in entries {
        let Some(result) = &entry.result else {
            lines.push(format!("· {} — not run", entry.name));
            continue;
        };
        let status = match (&result.response, &result.error) {
            (Some(response), _) => response.status.to_string(),
            (None, Some(error)) => error.clone(),
            (None, None) => "no response".into(),
        };
        let tests = if result.tests.is_empty() {
            String::new()
        } else {
            format!(", tests {}/{}", result.passed(), result.tests.len())
        };
        let mark = if entry.passed() { "✓" } else { "✗" };
        lines.push(format!("{mark} {} {} — {status}{tests}", entry.method, entry.name));
        for test in result.tests.iter().filter(|it| !it.passed) {
            let error = test.error.as_ref().map(|it| format!(" — {it}")).unwrap_or_default();
            lines.push(format!("    ✗ {}{error}", test.name));
        }
    }
    lines.join("\n")
}

// MARK: The gate (Swift's `APIAgentGate`)

/// Whether an agent's call is sent at once, asked first, or refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Decision {
    Go,
    /// Asked first: the tab and the agent named.
    Ask,
    /// Not sent; the agent reads why.
    Refuse,
}

/// `method`: the request's (none for `api_run`, which is always asked);
/// `production`: the environment it would go to is. A read goes; anything
/// else is asked; production refused unless the person lets agents ask.
pub fn decide(
    tool: &str,
    method: Option<&str>,
    production: bool,
    production_allowed: bool,
) -> Decision {
    if production {
        return if production_allowed { Decision::Ask } else { Decision::Refuse };
    }
    if tool == "api_run" {
        return Decision::Ask;
    }
    let reads =
        method.is_some_and(|it| matches!(it.to_uppercase().as_str(), "GET" | "HEAD" | "OPTIONS"));
    if reads { Decision::Go } else { Decision::Ask }
}

/// What the agent reads when production is closed to it.
pub fn refusal(environment: &str) -> String {
    format!(
        "“{environment}” is a production environment, and agents can't send requests to it: nothing was sent. Use another environment, or ask the user — Settings ▸ API Client can let agents ask, each request then confirmed by the user."
    )
}

/// What the agent reads when the user said no.
pub const DECLINED: &str = "The user declined: nothing was sent.";

// MARK: The collections, as an agent reads them

/// A collection as `api_collections` lists it: its environments (the
/// production ones said), the one picked, its requests by folder.
pub fn describe(
    collections: &[(&overterm_api::collection::Collection, Option<String>, Vec<String>)],
) -> String {
    if collections.is_empty() {
        return "This checkout has no Bruno collection (a folder with bruno.json). api_request sends one-off requests; the user can import an OpenAPI document from the API panel.".into();
    }
    let mut lines = Vec::new();
    for (collection, picked, production) in collections {
        lines.push(format!("Collection “{}” at {}", collection.name, collection.root.display()));
        let environments: Vec<String> = collection
            .environments
            .iter()
            .map(|it| {
                if production.contains(&it.name) {
                    format!("{} (production)", it.name)
                } else {
                    it.name.clone()
                }
            })
            .collect();
        let listed = if environments.is_empty() { "none".into() } else { environments.join(", ") };
        let picked = match picked {
            Some(name) => format!(" — the user picked {name}"),
            None => " — none picked".into(),
        };
        lines.push(format!("Environments: {listed}{picked}"));
        fn walk(
            item: &overterm_api::collection::Item,
            root: &std::path::Path,
            depth: usize,
            lines: &mut Vec<String>,
        ) {
            for child in item.children.iter().flatten() {
                let indent = "  ".repeat(depth);
                if child.is_folder() {
                    lines.push(format!("{indent}{}/", child.name));
                    walk(child, root, depth + 1, lines);
                } else {
                    let path = child.path.strip_prefix(root).unwrap_or(&child.path);
                    // As a path in the collection is named back: `users/List.bru`.
                    let parts: Vec<String> = path
                        .components()
                        .map(|it| it.as_os_str().to_string_lossy().into_owned())
                        .collect();
                    let method = child.method.as_deref().unwrap_or("GET");
                    lines.push(format!("{indent}{method} {} — {}", child.name, parts.join("/")));
                }
            }
        }
        walk(&collection.tree, &collection.root, 0, &mut lines);
    }
    lines.join("\n")
}

/// A request by its path in a collection or its name — never a file outside
/// the collection: an absolute path or `..` would run another checkout's
/// scripts in this one.
pub fn find(
    target: &str,
    collections: &[overterm_api::collection::Collection],
) -> Option<std::path::PathBuf> {
    for collection in collections {
        let Ok(root) = std::fs::canonicalize(&collection.root) else { continue };
        let prefix = format!("{}/", collection.root.display());
        let relative = target.strip_prefix(&prefix).unwrap_or(target);
        for candidate in
            [collection.root.join(relative), collection.root.join(format!("{relative}.bru"))]
        {
            if candidate.extension().is_none_or(|it| it != "bru") || !candidate.is_file() {
                continue;
            }
            if std::fs::canonicalize(&candidate).is_ok_and(|it| it.starts_with(&root) && it != root)
            {
                return Some(candidate);
            }
        }
        let named = collection
            .tree
            .all_requests()
            .into_iter()
            .find(|it| !it.is_folder() && it.name.to_lowercase() == target.to_lowercase());
        if let Some(named) = named {
            return Some(named.path.clone());
        }
    }
    None
}

/// A folder by its path in the collection (`Users/Admin`), inside it; else
/// by its name.
pub fn find_folder(
    target: &str,
    collection: &overterm_api::collection::Collection,
) -> Option<overterm_api::collection::Item> {
    let root = std::fs::canonicalize(&collection.root).ok()?;
    let candidate = collection.root.join(target);
    let inside =
        std::fs::canonicalize(&candidate).is_ok_and(|it| it.starts_with(&root) && it != root);
    if inside && let Some(found) = collection.tree.find(&candidate).filter(|it| it.is_folder()) {
        return Some(found.clone());
    }
    fn named(
        item: &overterm_api::collection::Item,
        name: &str,
    ) -> Option<overterm_api::collection::Item> {
        for child in item.children.iter().flatten().filter(|it| it.is_folder()) {
            if child.name.to_lowercase() == name.to_lowercase() {
                return Some(child.clone());
            }
            if let Some(found) = named(child, name) {
                return Some(found);
            }
        }
        None
    }
    named(&collection.tree, target)
}
