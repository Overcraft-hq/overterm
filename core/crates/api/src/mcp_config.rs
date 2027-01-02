//! An MCP server the API client can open (Swift's `MCPServerConfig`): how
//! it is reached, and where it was found. The agents' own configs are
//! read, never written — the checkout's `.mcp.json`, Claude Code's
//! `~/.claude.json` (the user's and this checkout's), Codex's
//! `~/.codex/config.toml`, opencode's `~/.config/opencode/opencode.json(c)`
//! and Gemini CLI's `~/.gemini/settings.json` — and servers added here are
//! Overterm's, in its own folder, their secret values in the system's
//! store: nothing goes into a Bruno collection.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::SystemTime;

use overterm_platform::kept;
use overterm_platform::secrets::{Secret, SecretName, SecretStore};
use regex::Regex;

use crate::import::{Json, parse_json};

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Transport {
    /// A process, its stdin and stdout JSON-RPC a line each.
    Stdio { command: String, args: Vec<String>, env: BTreeMap<String, String> },
    /// Streamable HTTP: a POST a message, the answer JSON or an event stream.
    Http { url: String, headers: BTreeMap<String, String> },
    /// The 2024 transport: an event stream, and POSTs to the endpoint it names.
    Sse { url: String, headers: BTreeMap<String, String> },
}

impl Transport {
    pub fn kind(&self) -> &'static str {
        match self {
            Transport::Stdio { .. } => "stdio",
            Transport::Http { .. } => "http",
            Transport::Sse { .. } => "sse",
        }
    }

    /// What it runs or reaches, on one line.
    pub fn summary(&self) -> String {
        match self {
            Transport::Stdio { command, args, .. } => std::iter::once(command.clone())
                .chain(args.iter().cloned())
                .collect::<Vec<_>>()
                .join(" "),
            Transport::Http { url, .. } | Transport::Sse { url, .. } => url.clone(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    Project,
    ClaudeLocal,
    ClaudeUser,
    Codex,
    Opencode,
    Gemini,
    Overterm,
}

impl Source {
    pub fn raw(self) -> &'static str {
        match self {
            Source::Project => "project",
            Source::ClaudeLocal => "claudeLocal",
            Source::ClaudeUser => "claudeUser",
            Source::Codex => "codex",
            Source::Opencode => "opencode",
            Source::Gemini => "gemini",
            Source::Overterm => "overterm",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Source::Project => ".mcp.json",
            Source::ClaudeLocal => "Claude Code — this checkout",
            Source::ClaudeUser => "Claude Code",
            Source::Codex => "Codex",
            Source::Opencode => "opencode",
            Source::Gemini => "Gemini CLI",
            Source::Overterm => "Added here",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ServerConfig {
    pub name: String,
    pub source: Source,
    pub transport: Transport,
    /// Where a stdio server runs: the checkout, for a project's.
    pub directory: Option<String>,
}

impl ServerConfig {
    /// An added one's: its secrets' account names start with it.
    pub fn id(&self) -> String {
        format!("{}:{}", self.source.raw(), self.name)
    }
}

/// A JSON5 text (comments, trailing commas) as the settings files are read.
fn json5(text: &str) -> Option<Json> {
    let object = overterm_settings::read::object(text).ok()?;
    Some(from_serde(&serde_json::Value::Object(object)))
}

fn from_serde(value: &serde_json::Value) -> Json {
    match value {
        serde_json::Value::Null => Json::Null,
        serde_json::Value::Bool(it) => Json::Bool(*it),
        serde_json::Value::Number(number) => {
            if number.is_f64() {
                Json::Float(number.as_f64().unwrap_or_default())
            } else {
                Json::Integer(number.to_string())
            }
        }
        serde_json::Value::String(text) => Json::String(text.clone()),
        serde_json::Value::Array(items) => Json::Array(items.iter().map(from_serde).collect()),
        serde_json::Value::Object(entries) => Json::Object(
            entries.iter().map(|(key, value)| (key.clone(), from_serde(value))).collect(),
        ),
    }
}

fn entries(value: Option<&Json>) -> &[(String, Json)] {
    match value {
        Some(Json::Object(entries)) => entries,
        _ => &[],
    }
}

/// An object's entries by name, each once (the first), sorted.
fn sorted_entries(value: Option<&Json>) -> Vec<(&str, &Json)> {
    let mut out: Vec<(&str, &Json)> = Vec::new();
    for (key, value) in entries(value) {
        if !out.iter().any(|(it, _)| it == key) {
            out.push((key, value));
        }
    }
    out.sort_by(|a, b| a.0.cmp(b.0));
    out
}

/// Every server the checkout and this machine's agents know, a name once
/// per source; `home` is the user's (a test's own folder in tests).
pub fn discover(
    checkout: Option<&Path>,
    home: &Path,
    environment: &BTreeMap<String, String>,
) -> Vec<ServerConfig> {
    let mut out = Vec::new();
    let directory = checkout.map(|it| it.to_string_lossy().into_owned());
    if let Some(checkout) = checkout
        && let Ok(text) = fs::read_to_string(checkout.join(".mcp.json"))
    {
        out.extend(servers_from_json(&text, Source::Project, directory.clone(), environment));
    }
    if let Ok(text) = fs::read_to_string(home.join(".claude.json"))
        && let Some(object) = parse_json(&text).filter(Json::is_object)
    {
        if let Some(directory) = &directory {
            let project =
                object.get("projects").filter(|it| it.is_object()).and_then(|it| it.get(directory));
            if let Some(servers) =
                project.and_then(|it| it.get("mcpServers")).filter(|it| it.is_object())
            {
                out.extend(self::servers(
                    servers,
                    Source::ClaudeLocal,
                    Some(directory.clone()),
                    environment,
                ));
            }
        }
        if let Some(servers) = object.get("mcpServers").filter(|it| it.is_object()) {
            out.extend(self::servers(servers, Source::ClaudeUser, None, environment));
        }
    }
    if let Ok(text) = fs::read_to_string(home.join(".codex/config.toml")) {
        out.extend(codex(&text, environment));
    }
    let config =
        environment.get("XDG_CONFIG_HOME").map_or_else(|| home.join(".config"), PathBuf::from);
    for name in ["opencode.json", "opencode.jsonc"] {
        if let Ok(text) = fs::read_to_string(config.join("opencode").join(name)) {
            out.extend(opencode(&text, environment));
            break;
        }
    }
    if let Ok(text) = fs::read_to_string(home.join(".gemini/settings.json")) {
        out.extend(gemini(&text, environment));
    }
    out
}

/// Strings of an object, the others left out.
fn string_map(value: Option<&Json>, expand: &dyn Fn(&str) -> String) -> BTreeMap<String, String> {
    entries(value)
        .iter()
        .filter_map(|(key, value)| value.as_str().map(|it| (key.clone(), expand(it))))
        .collect()
}

fn string_list(value: Option<&Json>, expand: &dyn Fn(&str) -> String) -> Vec<String> {
    value
        .and_then(Json::as_array)
        .unwrap_or_default()
        .iter()
        .filter_map(|it| it.as_str().map(expand))
        .collect()
}

/// opencode's `mcp` object (JSONC): `{"type": "local", "command":
/// [program, args…], "environment": {…}}` or `{"type": "remote", "url": …,
/// "headers": {…}}`; `{env:VAR}` substituted, as opencode does.
pub fn opencode(text: &str, environment: &BTreeMap<String, String>) -> Vec<ServerConfig> {
    let Some(object) = json5(text) else { return Vec::new() };
    let Some(servers) = object.get("mcp").filter(|it| it.is_object()) else { return Vec::new() };
    let expand = |text: &str| {
        let mut text = text.to_owned();
        // Bounded: a value that names itself would go on forever.
        for _ in 0..1000 {
            let Some(start) = text.find("{env:") else { break };
            let Some(length) = text[start + 5..].find('}') else { break };
            let name = text[start + 5..start + 5 + length].to_owned();
            text.replace_range(
                start..start + 5 + length + 1,
                environment.get(&name).map_or("", String::as_str),
            );
        }
        text
    };
    sorted_entries(Some(servers))
        .into_iter()
        .filter_map(|(name, entry)| {
            if !entry.is_object() {
                return None;
            }
            if let Some(url) = entry.get("url").and_then(Json::as_str) {
                let transport = Transport::Http {
                    url: expand(url),
                    headers: string_map(entry.get("headers"), &expand),
                };
                return Some(ServerConfig {
                    name: name.into(),
                    source: Source::Opencode,
                    transport,
                    directory: None,
                });
            }
            let command = string_list(entry.get("command"), &expand);
            let (program, args) = command.split_first()?;
            let transport = Transport::Stdio {
                command: program.clone(),
                args: args.to_vec(),
                env: string_map(entry.get("environment"), &expand),
            };
            Some(ServerConfig {
                name: name.into(),
                source: Source::Opencode,
                transport,
                directory: None,
            })
        })
        .collect()
}

/// Gemini CLI's `mcpServers` (JSON with comments): `command`/`args`/`env`,
/// `httpUrl` (streamable HTTP) or `url` (SSE, unless `type` says http),
/// `headers`; `$VAR` and `${VAR}` expanded, as Gemini does.
pub fn gemini(text: &str, environment: &BTreeMap<String, String>) -> Vec<ServerConfig> {
    let Some(object) = json5(text) else { return Vec::new() };
    let Some(servers) = object.get("mcpServers").filter(|it| it.is_object()) else {
        return Vec::new();
    };
    let expand = |text: &str| expand_dollar(text, environment);
    sorted_entries(Some(servers))
        .into_iter()
        .filter_map(|(name, entry)| {
            if !entry.is_object() {
                return None;
            }
            let field = |key: &str| entry.get(key).and_then(Json::as_str).map(expand);
            let headers = || string_map(entry.get("headers"), &expand);
            let transport = if let Some(url) = field("httpUrl") {
                Transport::Http { url, headers: headers() }
            } else if let Some(url) = field("url") {
                let http = entry
                    .get("type")
                    .and_then(Json::as_str)
                    .is_some_and(|it| it.to_lowercase() == "http");
                if http {
                    Transport::Http { url, headers: headers() }
                } else {
                    Transport::Sse { url, headers: headers() }
                }
            } else {
                let command = field("command")?;
                Transport::Stdio {
                    command,
                    args: string_list(entry.get("args"), &expand),
                    env: string_map(entry.get("env"), &expand),
                }
            };
            Some(ServerConfig {
                name: name.into(),
                source: Source::Gemini,
                transport,
                directory: field("cwd"),
            })
        })
        .collect()
}

fn dollar() -> &'static Regex {
    static DOLLAR: OnceLock<Regex> = OnceLock::new();
    DOLLAR.get_or_init(|| {
        Regex::new(r"\$(?:(?P<bare>\w+)|\{(?P<name>[^}:]+?)(?::-(?P<fallback>[^}]*))?\})")
            .expect("a pattern")
    })
}

/// `$VAR`, `${VAR}` and `${VAR:-default}`; an unset one left as written.
pub fn expand_dollar(text: &str, environment: &BTreeMap<String, String>) -> String {
    if !text.contains('$') {
        return text.to_owned();
    }
    dollar()
        .replace_all(text, |found: &regex::Captures<'_>| {
            let name =
                found.name("bare").or_else(|| found.name("name")).map_or("", |it| it.as_str());
            environment
                .get(name)
                .cloned()
                .or_else(|| found.name("fallback").map(|it| it.as_str().to_owned()))
                .unwrap_or_else(|| found[0].to_owned())
        })
        .into_owned()
}

/// `{"mcpServers": {name: {...}}}` — Claude Code's and Claude Desktop's shape.
pub fn servers_from_json(
    text: &str,
    source: Source,
    directory: Option<String>,
    environment: &BTreeMap<String, String>,
) -> Vec<ServerConfig> {
    let Some(object) = parse_json(text).filter(Json::is_object) else { return Vec::new() };
    let Some(servers) = object.get("mcpServers").filter(|it| it.is_object()) else {
        return Vec::new();
    };
    self::servers(servers, source, directory, environment)
}

pub fn servers(
    servers: &Json,
    source: Source,
    directory: Option<String>,
    environment: &BTreeMap<String, String>,
) -> Vec<ServerConfig> {
    let expand = |text: &str| self::expand(text, environment);
    sorted_entries(Some(servers))
        .into_iter()
        .filter_map(|(name, entry)| {
            if !entry.is_object() {
                return None;
            }
            let field = |key: &str| entry.get(key).and_then(Json::as_str).map(expand);
            let kind = entry.get("type").and_then(Json::as_str).map(str::to_lowercase);
            let transport = if let Some(url) = field("url") {
                let headers = string_map(entry.get("headers"), &expand);
                if kind.as_deref() == Some("sse") {
                    Transport::Sse { url, headers }
                } else {
                    Transport::Http { url, headers }
                }
            } else {
                let command = field("command")?;
                Transport::Stdio {
                    command,
                    args: string_list(entry.get("args"), &expand),
                    env: string_map(entry.get("env"), &expand),
                }
            };
            Some(ServerConfig {
                name: name.into(),
                source,
                transport,
                directory: directory.clone(),
            })
        })
        .collect()
}

/// `${VAR}` and `${VAR:-default}`, as Claude Code expands `.mcp.json`.
pub fn expand(text: &str, environment: &BTreeMap<String, String>) -> String {
    if !text.contains("${") {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let Some(length) = rest[start + 2..].find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let inner = &rest[start + 2..start + 2 + length];
        let parts: Vec<&str> = inner.split(":-").collect();
        out.push_str(&environment.get(parts[0]).cloned().unwrap_or_else(|| parts[1..].join(":-")));
        rest = &rest[start + 2 + length + 1..];
    }
    out + rest
}

/// Codex's `[mcp_servers.<name>]` tables: `command`, `args`, `env`, or
/// `url`. Only what those tables use of TOML: strings, arrays of strings,
/// inline tables of strings, `[mcp_servers.<name>.env]` sub-tables.
pub fn codex(text: &str, environment: &BTreeMap<String, String>) -> Vec<ServerConfig> {
    let mut tables: Vec<(String, Vec<(String, Json)>)> = Vec::new();
    let mut current: Option<(String, Option<String>)> = None;
    let newline = |c: char| {
        matches!(c, '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    };
    for raw in text.split(newline) {
        let line = crate::import::trim_spaces(raw);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line.starts_with('[') {
            let header = line.trim_matches(['[', ']', ' ']);
            let parts = toml::key_path(header);
            if parts.len() >= 2 && parts[0] == "mcp_servers" {
                current = Some((parts[1].clone(), parts.get(2).cloned()));
                if !tables.iter().any(|(name, _)| *name == parts[1]) {
                    tables.push((parts[1].clone(), Vec::new()));
                }
            } else {
                current = None;
            }
            continue;
        }
        let Some((server, sub)) = &current else { continue };
        let Some((key, value)) = toml::pair(line) else { continue };
        let Some((_, table)) = tables.iter_mut().find(|(name, _)| name == server) else { continue };
        match sub {
            Some(sub) => {
                let mut inner = match table.iter().find(|(it, _)| it == sub).map(|(_, value)| value)
                {
                    Some(Json::Object(entries)) => entries.clone(),
                    _ => Vec::new(),
                };
                toml::set(&mut inner, key, value);
                toml::set(table, sub.clone(), Json::Object(inner));
            }
            None => toml::set(table, key, value),
        }
    }
    let servers =
        Json::Object(tables.into_iter().map(|(name, table)| (name, Json::Object(table))).collect());
    self::servers(&servers, Source::Codex, None, environment)
}

/// A line of TOML, as far as an MCP server's table needs it.
pub mod toml {
    use crate::import::Json;

    pub(crate) fn set(table: &mut Vec<(String, Json)>, key: String, value: Json) {
        match table.iter_mut().find(|(it, _)| *it == key) {
            Some(slot) => slot.1 = value,
            None => table.push((key, value)),
        }
    }

    /// `mcp_servers."my server".env` → ["mcp_servers", "my server", "env"].
    pub fn key_path(text: &str) -> Vec<String> {
        let mut parts = Vec::new();
        let mut current = String::new();
        let mut quote: Option<char> = None;
        for c in text.chars() {
            if let Some(open) = quote {
                if c == open {
                    quote = None;
                } else {
                    current.push(c);
                }
            } else if c == '"' || c == '\'' {
                quote = Some(c);
            } else if c == '.' {
                parts.push(crate::import::trim_spaces(&current).to_owned());
                current.clear();
            } else {
                current.push(c);
            }
        }
        parts.push(crate::import::trim_spaces(&current).to_owned());
        parts
    }

    pub fn pair(line: &str) -> Option<(String, Json)> {
        let equals = line.find('=')?;
        let key = key_path(&line[..equals]).join(".");
        let mut rest = line[equals + 1..].trim_start_matches(' ');
        let value = value(&mut rest)?;
        Some((key, value))
    }

    fn value(rest: &mut &str) -> Option<Json> {
        *rest = rest.trim_start_matches(' ');
        let first = rest.chars().next()?;
        match first {
            '"' | '\'' => {
                *rest = &rest[1..];
                let mut out = String::new();
                while let Some(c) = rest.chars().next() {
                    *rest = &rest[c.len_utf8()..];
                    if c == first {
                        return Some(Json::String(out));
                    }
                    if c == '\\'
                        && first == '"'
                        && let Some(next) = rest.chars().next()
                    {
                        *rest = &rest[next.len_utf8()..];
                        match next {
                            'n' => out.push('\n'),
                            't' => out.push('\t'),
                            other => out.push(other),
                        }
                        continue;
                    }
                    out.push(c);
                }
                Some(Json::String(out))
            }
            '[' => {
                *rest = &rest[1..];
                let mut items = Vec::new();
                loop {
                    *rest = rest.trim_start_matches([' ', ',']);
                    if let Some(after) = rest.strip_prefix(']') {
                        *rest = after;
                        return Some(Json::Array(items));
                    }
                    let Some(item) = value(rest) else { return Some(Json::Array(items)) };
                    items.push(item);
                }
            }
            '{' => {
                *rest = &rest[1..];
                let mut table = Vec::new();
                loop {
                    *rest = rest.trim_start_matches([' ', ',']);
                    if let Some(after) = rest.strip_prefix('}') {
                        *rest = after;
                        return Some(Json::Object(table));
                    }
                    let Some(equals) = rest.find('=') else { return Some(Json::Object(table)) };
                    let key = key_path(&rest[..equals]).join(".");
                    *rest = &rest[equals + 1..];
                    let Some(item) = value(rest) else { return Some(Json::Object(table)) };
                    set(&mut table, key, item);
                }
            }
            _ => {
                // A number or a boolean: kept as its text.
                let end = rest.find([',', ']', '}', ' ', '#']).unwrap_or(rest.len());
                let word = rest[..end].to_owned();
                *rest = &rest[end..];
                Some(Json::String(word))
            }
        }
    }
}

// MARK: Servers added here

/// The service an added server's secret values are kept under; the account
/// is `<server's id>|<name>`, as the Swift app keeps them.
pub const SECRETS_SERVICE: &str = "Overterm MCP";

/// Servers added here: their names, how they are reached — their headers'
/// and env's values in the system's store, never in the file.
pub struct AddedServers {
    pub file: PathBuf,
    pub secrets: Arc<dyn SecretStore>,
}

/// One entry of the file, as Swift's `Codable` reads it: a name and a kind,
/// the rest optional, a wrong type anywhere refusing the whole file.
struct Stored {
    name: String,
    kind: String,
    command: Option<String>,
    args: Option<Vec<String>>,
    url: Option<String>,
    env: Option<Vec<String>>,
    headers: Option<Vec<String>>,
}

/// Before a file is written over that isn't what we write.
pub(crate) fn lay_aside(file: &Path, is_ours: impl Fn(&str) -> bool) -> std::io::Result<()> {
    let is_ours = match fs::read_to_string(file) {
        Ok(text) => is_ours(&text),
        Err(error) => error.kind() == std::io::ErrorKind::NotFound,
    };
    if !is_ours {
        let now = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        kept::set_aside(file, now.map_or(0, |it| it.as_secs()))?;
    }
    Ok(())
}

fn read_stored(text: &str) -> Option<Vec<Stored>> {
    let items = parse_json(text)?;
    let items = items.as_array()?;
    let mut out = Vec::new();
    for item in items {
        if !item.is_object() {
            return None;
        }
        let optional_text = |key: &str| -> Option<Option<String>> {
            match item.get(key) {
                None | Some(Json::Null) => Some(None),
                Some(Json::String(text)) => Some(Some(text.clone())),
                Some(_) => None,
            }
        };
        let optional_list = |key: &str| -> Option<Option<Vec<String>>> {
            match item.get(key) {
                None | Some(Json::Null) => Some(None),
                Some(value) => {
                    value.strings().map(|it| Some(it.into_iter().map(str::to_owned).collect()))
                }
            }
        };
        out.push(Stored {
            name: item.get("name")?.as_str()?.to_owned(),
            kind: item.get("kind")?.as_str()?.to_owned(),
            command: optional_text("command")?,
            args: optional_list("args")?,
            url: optional_text("url")?,
            env: optional_list("env")?,
            headers: optional_list("headers")?,
        });
    }
    Some(out)
}

/// As Swift's `JSONEncoder` writes `.prettyPrinted, .sortedKeys`:
/// `"key" : value`, `/` escaped, an empty list on two lines.
fn encoder_string(text: &str) -> String {
    Json::String(text.to_owned()).compact().replace('/', "\\/")
}

fn encoder_list(items: &[String], indent: &str) -> String {
    if items.is_empty() {
        return format!("[\n\n{indent}]");
    }
    let inner: Vec<String> =
        items.iter().map(|it| format!("{indent}  {}", encoder_string(it))).collect();
    format!("[\n{}\n{indent}]", inner.join(",\n"))
}

fn encode_stored(stored: &[Stored]) -> String {
    let objects: Vec<String> = stored
        .iter()
        .map(|item| {
            let mut fields: Vec<(&str, String)> = Vec::new();
            if let Some(args) = &item.args {
                fields.push(("args", encoder_list(args, "    ")));
            }
            if let Some(command) = &item.command {
                fields.push(("command", encoder_string(command)));
            }
            if let Some(env) = &item.env {
                fields.push(("env", encoder_list(env, "    ")));
            }
            if let Some(headers) = &item.headers {
                fields.push(("headers", encoder_list(headers, "    ")));
            }
            fields.push(("kind", encoder_string(&item.kind)));
            fields.push(("name", encoder_string(&item.name)));
            if let Some(url) = &item.url {
                fields.push(("url", encoder_string(url)));
            }
            let lines: Vec<String> =
                fields.iter().map(|(key, value)| format!("    \"{key}\" : {value}")).collect();
            format!("  {{\n{}\n  }}", lines.join(",\n"))
        })
        .collect();
    if objects.is_empty() { "[\n\n]".into() } else { format!("[\n{}\n]", objects.join(",\n")) }
}

impl AddedServers {
    fn name(server: &str, name: &str) -> SecretName {
        SecretName::new(SECRETS_SERVICE, format!("{server}|{name}"))
    }

    fn value(&self, server: &str, name: &str) -> Option<String> {
        let secret = self.secrets.read(&Self::name(server, name)).ok()??;
        secret.expose_text().map(str::to_owned)
    }

    /// An empty value is no secret: whatever was kept goes, and nothing is written.
    fn set(&self, value: Option<&str>, server: &str, name: &str) {
        let key = Self::name(server, name);
        let _ = self.secrets.remove(&key);
        let Some(value) = value.filter(|it| !it.is_empty()) else { return };
        let label = format!("Overterm MCP: {name} ({server})");
        let _ = self.secrets.write(&key, &label, &Secret::from(value.to_owned()));
    }

    pub fn load(&self) -> Vec<ServerConfig> {
        let Some(stored) = fs::read_to_string(&self.file).ok().and_then(|it| read_stored(&it))
        else {
            return Vec::new();
        };
        stored
            .into_iter()
            .map(|item| {
                let id = format!("overterm:{}", item.name);
                let values = |names: &Option<Vec<String>>| -> BTreeMap<String, String> {
                    names
                        .iter()
                        .flatten()
                        .map(|name| (name.clone(), self.value(&id, name).unwrap_or_default()))
                        .collect()
                };
                let transport = match item.kind.as_str() {
                    "stdio" => Transport::Stdio {
                        command: item.command.clone().unwrap_or_default(),
                        args: item.args.clone().unwrap_or_default(),
                        env: values(&item.env),
                    },
                    "sse" => Transport::Sse {
                        url: item.url.clone().unwrap_or_default(),
                        headers: values(&item.headers),
                    },
                    _ => Transport::Http {
                        url: item.url.clone().unwrap_or_default(),
                        headers: values(&item.headers),
                    },
                };
                ServerConfig {
                    name: item.name,
                    source: Source::Overterm,
                    transport,
                    directory: None,
                }
            })
            .collect()
    }

    /// A file that can't be read is laid aside first: what somebody added is in there.
    pub fn save(&self, servers: &[ServerConfig]) -> std::io::Result<()> {
        lay_aside(&self.file, |text| read_stored(text).is_some())?;
        let stored: Vec<Stored> = servers
            .iter()
            .filter(|it| it.source == Source::Overterm)
            .map(|server| {
                let id = server.id();
                match &server.transport {
                    Transport::Stdio { command, args, env } => {
                        for (name, value) in env {
                            self.set(Some(value), &id, name);
                        }
                        Stored {
                            name: server.name.clone(),
                            kind: "stdio".into(),
                            command: Some(command.clone()),
                            args: Some(args.clone()),
                            url: None,
                            env: Some(env.keys().cloned().collect()),
                            headers: None,
                        }
                    }
                    Transport::Http { url, headers } | Transport::Sse { url, headers } => {
                        for (name, value) in headers {
                            self.set(Some(value), &id, name);
                        }
                        Stored {
                            name: server.name.clone(),
                            kind: server.transport.kind().into(),
                            command: None,
                            args: None,
                            url: Some(url.clone()),
                            env: None,
                            headers: Some(headers.keys().cloned().collect()),
                        }
                    }
                }
            })
            .collect();
        kept::write(&self.file, encode_stored(&stored).as_bytes())
    }

    pub fn remove(&self, server: &ServerConfig) -> std::io::Result<()> {
        let id = server.id();
        match &server.transport {
            Transport::Stdio { env, .. } => env.keys().for_each(|name| self.set(None, &id, name)),
            Transport::Http { headers, .. } | Transport::Sse { headers, .. } => {
                headers.keys().for_each(|name| self.set(None, &id, name));
            }
        }
        let kept: Vec<ServerConfig> =
            self.load().into_iter().filter(|it| it.name != server.name).collect();
        self.save(&kept)
    }
}
