//! A Confluent Schema Registry, and the values its schemas read (Swift's
//! `KafkaSchemaRegistry`, `KafkaSchemaValue`, `KafkaAvro`, `KafkaProtobuf`):
//! Confluent's serializers put magic 0 and the schema's id in the five bytes
//! before a key or a value; the schema is fetched by that id, kept for the
//! connection, and the bytes read against it — Avro's binary encoding,
//! Protobuf's wire format, JSON Schema's text. Anything that speaks the
//! registry's REST API will do: Redpanda's, Karapace, Apicurio's
//! compatibility API. Its password is the keychain's
//! (`SecretKind::Registry`); the request goes through `overterm-net`.

pub mod avro;
pub mod json;
pub mod protobuf;

use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use base64::Engine as _;
use overterm_database_tls::Trust;
use overterm_net::{Address, Cancel, Limits, Net, Request, Transport};
use serde_json::Value;
use tokio::sync::Mutex;
use unicode_segmentation::UnicodeSegmentation;
use zeroize::Zeroizing;

pub use json::{Failure, Json};

/// A registry's address, read: http or https, no user or password in it
/// (they have their own fields), no query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegistryUrl {
    pub tls: bool,
    pub host: String,
    pub port: u16,
    /// The path the API is under, without a trailing `/`: empty at the root.
    pub path: String,
    /// `scheme://host:port` as it was typed.
    pub origin: String,
}

impl RegistryUrl {
    /// As the Swift app's `URL` writes it: the port only when it was given.
    pub fn shown(&self) -> String {
        format!("{}{}", self.origin, self.path)
    }
}

/// The address as typed, read; `None` when it is empty or isn't one.
pub fn url(text: &str) -> Option<RegistryUrl> {
    read_url(text).ok().flatten()
}

/// What's wrong with a registry address as typed; `None` when it is fine or empty.
pub fn problem(text: &str) -> Option<String> {
    read_url(text).err()
}

fn read_url(text: &str) -> Result<Option<RegistryUrl>, String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Ok(None);
    }
    let not_one = || {
        "The Schema Registry is an http:// or https:// address, like https://registry.example.com:8081."
            .to_string()
    };
    let (scheme, rest) = trimmed.split_once("://").ok_or_else(not_one)?;
    let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (authority, after) = rest.split_at(end);
    if authority.contains('@') {
        return Err(
            "The Schema Registry's user and password go in their own fields, not in its address."
                .into(),
        );
    }
    let tls = match scheme.to_lowercase().as_str() {
        "https" => true,
        "http" => false,
        _ => return Err(not_one()),
    };
    if after.contains('?') || after.contains('#') {
        return Err(not_one());
    }
    let (host, port) = if let Some(inner) = authority.strip_prefix('[') {
        let (host, rest) = inner.split_once(']').ok_or_else(not_one)?;
        (host.to_string(), rest.strip_prefix(':'))
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => (host.to_string(), Some(port)),
            None => (authority.to_string(), None),
        }
    };
    if host.is_empty() || host.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err(not_one());
    }
    let port = match port {
        None => {
            if tls {
                443
            } else {
                80
            }
        }
        Some(port) => port.parse().map_err(|_| not_one())?,
    };
    let path = after.strip_suffix('/').unwrap_or(after).to_string();
    Ok(Some(RegistryUrl { tls, host, port, path, origin: format!("{scheme}://{authority}") }))
}

/// A schema as the registry has it, its references' texts fetched too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fetched {
    pub id: i32,
    /// AVRO, PROTOBUF or JSON — the registry leaves AVRO out.
    pub schema_type: String,
    pub text: String,
    pub references: Vec<String>,
}

/// A schema ready to read values with.
#[derive(Clone, Debug, PartialEq)]
pub enum Schema {
    Avro(avro::Parsed),
    Protobuf(protobuf::Pool),
    Json,
    /// Fetched, but not read: protobuf by field numbers, anything else shown as it is.
    Unread {
        schema_type: String,
        why: String,
    },
}

impl Schema {
    /// A fetched schema parsed for its type.
    pub fn read(fetched: &Fetched) -> Schema {
        let read = match fetched.schema_type.as_str() {
            "AVRO" => avro::parse(&fetched.text, &fetched.references).map(Schema::Avro),
            "PROTOBUF" => protobuf::parse(&fetched.text, &fetched.references).map(Schema::Protobuf),
            "JSON" => Ok(Schema::Json),
            other => Err(Failure(format!("Overterm doesn't read {other} schemas"))),
        };
        read.unwrap_or_else(|failure| Schema::Unread {
            schema_type: fetched.schema_type.clone(),
            why: failure.0,
        })
    }
}

/// A schema's answer is at most this; a value of the registry's API never comes near.
const ANSWER_LIMIT: usize = 4 << 20;

#[derive(Default)]
struct Kept {
    known: HashMap<i32, Schema>,
    failed: HashMap<i32, (String, Instant)>,
}

/// A connection's registry: schemas fetched by id and kept for the
/// connection — the tail's driver shares them —; a fetch that failed is
/// tried again after a minute.
pub struct Registry {
    url: RegistryUrl,
    transport: Transport,
    user: String,
    password: Option<Zeroizing<String>>,
    /// The lock makes one fetch at a time.
    kept: Mutex<Kept>,
}

impl std::fmt::Debug for Registry {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Registry").field("url", &self.url.shown()).finish_non_exhaustive()
    }
}

impl Registry {
    /// The connection's registry, when it names one (`schemaRegistry`,
    /// `registryUser`, the keychain's password). Its certificate is checked
    /// as the system's are.
    pub fn new(
        net: &Net,
        address: &str,
        user: &str,
        password: Option<Zeroizing<String>>,
    ) -> Option<Registry> {
        let url = url(address)?;
        Registry::with_trust(net, url, user, password, &Trust::System).ok()
    }

    /// The same, the certificate checked as `trust` says.
    pub fn with_trust(
        net: &Net,
        url: RegistryUrl,
        user: &str,
        password: Option<Zeroizing<String>>,
        trust: &Trust,
    ) -> Result<Registry, String> {
        let default = if url.tls { 443 } else { 80 };
        let host =
            if url.host.contains(':') { format!("[{}]", url.host) } else { url.host.clone() };
        let host_header = if url.port == default { host } else { format!("{host}:{}", url.port) };
        let address = if url.tls {
            let config = overterm_database_tls::client(trust)?;
            Address::TlsWith {
                host: url.host.clone(),
                port: url.port,
                name: url.host.clone(),
                config,
            }
        } else {
            Address::Tcp { host: url.host.clone(), port: url.port }
        };
        let transport = net
            .transport(address, host_header)
            .limits(Limits { body: ANSWER_LIMIT, timeout: Duration::from_secs(10) });
        Ok(Registry {
            url,
            transport,
            user: user.trim().to_string(),
            password,
            kept: Mutex::new(Kept::default()),
        })
    }

    /// The request for a path under the registry, signed with Basic auth
    /// when a user is given.
    pub fn request(&self, path: &str) -> Request {
        let mut request = Request::get(format!("{}/{path}", self.url.path))
            .header("Accept", "application/vnd.schemaregistry.v1+json, application/json");
        if !self.user.is_empty() {
            let pair = Zeroizing::new(format!(
                "{}:{}",
                self.user,
                self.password.as_deref().map_or("", String::as_str)
            ));
            let token = base64::engine::general_purpose::STANDARD.encode(pair.as_bytes());
            request = request.header("Authorization", format!("Basic {token}"));
        }
        request
    }

    async fn send(&self, path: &str) -> Result<overterm_net::Response, Failure> {
        self.transport.send(self.request(path), &Cancel::new()).await.map_err(|error| match error {
            overterm_net::Error::TooLarge { .. } => {
                Failure("the Schema Registry's answer is over 4 MB".into())
            }
            error => Failure(format!(
                "the Schema Registry at {} couldn't be reached — {error}",
                self.url.shown()
            )),
        })
    }

    async fn get(&self, path: &str) -> Result<serde_json::Map<String, Value>, Failure> {
        let answer = self.send(path).await?;
        let object = match serde_json::from_slice::<Value>(&answer.body) {
            Ok(Value::Object(object)) => Some(object),
            _ => None,
        };
        let message = |fallback: &str| {
            object
                .as_ref()
                .and_then(|it| it.get("message"))
                .and_then(Value::as_str)
                .unwrap_or(fallback)
                .to_string()
        };
        match answer.status {
            200..=299 => {
                object.ok_or_else(|| Failure("the Schema Registry's answer isn't JSON".into()))
            }
            status @ (401 | 403) => {
                Err(Failure(format!("the Schema Registry refused the user or password ({status})")))
            }
            404 => {
                Err(Failure(format!("the Schema Registry has no such schema ({})", message("404"))))
            }
            status => {
                Err(Failure(format!("the Schema Registry answered {status}: {}", message(""))))
            }
        }
    }

    /// The registry's subjects counted: Test Connection's check that it answers.
    pub async fn subjects(&self) -> Result<usize, Failure> {
        let answer = self.send("subjects").await?;
        if matches!(answer.status, 401 | 403) {
            return Err(Failure(format!(
                "the Schema Registry refused the user or password ({})",
                answer.status
            )));
        }
        match serde_json::from_slice::<Value>(&answer.body) {
            Ok(Value::Array(list)) if answer.status == 200 => Ok(list.len()),
            _ => Err(Failure(format!(
                "{} didn't answer as a Schema Registry ({})",
                self.url.shown(),
                answer.status
            ))),
        }
    }

    /// The schema with that id, its references fetched too (8 deep, 32 in all).
    pub async fn fetch(&self, id: i32) -> Result<Fetched, Failure> {
        let answer = self.get(&format!("schemas/ids/{id}")).await?;
        let Some(text) = answer.get("schema").and_then(Value::as_str) else {
            return Err(Failure(format!("schema {id} came without its text")));
        };
        let mut references = Vec::new();
        let mut seen = HashSet::new();
        self.gather(answer.get("references"), &mut references, &mut seen, 0).await?;
        let schema_type =
            answer.get("schemaType").and_then(Value::as_str).unwrap_or("AVRO").to_uppercase();
        Ok(Fetched { id, schema_type, text: text.to_string(), references })
    }

    /// References depth first: a referenced schema's own references before it.
    fn gather<'a>(
        &'a self,
        list: Option<&'a Value>,
        out: &'a mut Vec<String>,
        seen: &'a mut HashSet<String>,
        depth: usize,
    ) -> std::pin::Pin<Box<dyn Future<Output = Result<(), Failure>> + Send + 'a>> {
        Box::pin(async move {
            let Some(Value::Array(list)) = list else { return Ok(()) };
            if list.is_empty() {
                return Ok(());
            }
            if depth >= 8 {
                return Err(Failure("the schema's references nest over 8 deep".into()));
            }
            for reference in list {
                let Some(subject) = reference.get("subject").and_then(Value::as_str) else {
                    continue;
                };
                let version = reference
                    .get("version")
                    .and_then(Value::as_i64)
                    .map_or_else(|| "latest".to_string(), |it| it.to_string());
                let key = format!("{subject}@{version}");
                if !seen.insert(key) {
                    continue;
                }
                if seen.len() > 32 {
                    return Err(Failure("the schema has over 32 references".into()));
                }
                let answer =
                    self.get(&format!("subjects/{}/versions/{version}", escaped(subject))).await?;
                self.gather(answer.get("references"), out, seen, depth + 1).await?;
                if let Some(text) = answer.get("schema").and_then(Value::as_str) {
                    out.push(text.to_string());
                }
            }
            Ok(())
        })
    }

    /// The schema for an id, read: kept for the connection once fetched.
    pub async fn schema(&self, id: i32) -> Result<Schema, Failure> {
        let mut kept = self.kept.lock().await;
        if let Some(schema) = kept.known.get(&id) {
            return Ok(schema.clone());
        }
        if let Some((message, at)) = kept.failed.get(&id)
            && at.elapsed() < Duration::from_secs(60)
        {
            return Err(Failure(message.clone()));
        }
        match self.fetch(id).await {
            Ok(fetched) => {
                let schema = Schema::read(&fetched);
                kept.known.insert(id, schema.clone());
                kept.failed.remove(&id);
                Ok(schema)
            }
            Err(failure) => {
                kept.failed.insert(id, (failure.0.clone(), Instant::now()));
                Err(failure)
            }
        }
    }
}

/// A subject in a path: everything but letters, digits and `-._~` escaped.
fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

// MARK: The values

/// Magic byte 0, then the schema id, big-endian: the id and what follows;
/// `None` when the bytes aren't framed so.
pub fn frame(bytes: Option<&[u8]>) -> Option<(i32, &[u8])> {
    let bytes = bytes?;
    if bytes.len() < 5 || bytes[0] != 0 {
        return None;
    }
    let id = i32::from_be_bytes([bytes[1], bytes[2], bytes[3], bytes[4]]);
    (id > 0).then_some((id, &bytes[5..]))
}

/// What a framed value shows: its JSON, or why not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    /// The value as JSON; `None` when it couldn't be read.
    pub json: Option<String>,
    /// The schema column's words: "Avro #3", "Protobuf #4 shop.Order", or why not decoded.
    pub said: String,
    /// A problem worth a line under the grid, once.
    pub problem: Option<String>,
}

/// The JSON a value is shown as is cut here, as text values are.
pub const SHOWN_LIMIT: usize = 50_000;

/// Text cut to `SHOWN_LIMIT` characters, `tail` after what was cut.
fn cut(text: String, tail: impl FnOnce(&str) -> String) -> String {
    if text.graphemes(true).nth(SHOWN_LIMIT).is_none() {
        return text;
    }
    let kept: String = text.graphemes(true).take(SHOWN_LIMIT).collect();
    format!("{kept}{}", tail(&text))
}

/// The value as JSON, cut with its size said.
fn shown(json: &Json) -> String {
    cut(json.text(), |text| format!("… ({} bytes)", text.len()))
}

/// A type as Swift's `capitalized` writes it: `Xml`.
fn capitalized(text: &str) -> String {
    let mut out = String::new();
    let mut start = true;
    for c in text.chars() {
        if c.is_alphanumeric() {
            if start {
                out.extend(c.to_uppercase());
            } else {
                out.extend(c.to_lowercase());
            }
            start = false;
        } else {
            out.push(c);
            start = true;
        }
    }
    out
}

/// A framed value's payload read against its schema.
pub fn decode(payload: &[u8], id: i32, schema: &Schema) -> Decoded {
    match schema {
        Schema::Avro(parsed) => match avro::decode(payload, parsed) {
            Ok(json) => {
                Decoded { json: Some(shown(&json)), said: format!("Avro #{id}"), problem: None }
            }
            Err(why) => Decoded {
                json: None,
                said: format!("Avro #{id} — not decoded: {why}"),
                problem: Some(format!(
                    "Avro schema {id}: {why} — those values are shown as bytes."
                )),
            },
        },
        Schema::Protobuf(pool) => {
            let read = protobuf::message_name(payload, pool).and_then(|(name, start)| {
                protobuf::decode(&payload[start..], &name, pool).map(|json| (name, json))
            });
            match read {
                Ok((name, json)) => Decoded {
                    json: Some(shown(&json)),
                    said: format!("Protobuf #{id} {}", name.strip_prefix('.').unwrap_or(&name)),
                    problem: None,
                },
                Err(why) => by_numbers(payload, id, &why.0),
            }
        }
        Schema::Json => match std::str::from_utf8(payload) {
            Ok(text) => Decoded {
                json: Some(cut(text.to_string(), |_| "…".into())),
                said: format!("JSON Schema #{id}"),
                problem: None,
            },
            Err(_) => Decoded {
                json: None,
                said: format!("JSON Schema #{id} — not UTF-8"),
                problem: Some(format!("JSON Schema {id}: a value isn't UTF-8 — shown as bytes.")),
            },
        },
        Schema::Unread { schema_type, why } => {
            if schema_type == "PROTOBUF" {
                return by_numbers(payload, id, why);
            }
            Decoded {
                json: None,
                said: format!("{} #{id} — not decoded: {why}", capitalized(schema_type)),
                problem: Some(format!("Schema {id}: {why} — those values are shown as bytes.")),
            }
        }
    }
}

/// Protobuf whose schema couldn't be read: by field numbers, said so.
fn by_numbers(payload: &[u8], id: i32, why: &str) -> Decoded {
    let read = protobuf::skip_indexes(payload)
        .and_then(|start| protobuf::decode_by_numbers(&payload[start..]));
    match read {
        Ok(json) => Decoded {
            json: Some(cut(json.text(), |_| "…".into())),
            said: format!("Protobuf #{id} by field number"),
            problem: Some(format!(
                "Protobuf schema {id} couldn't be read ({why}) — its values are shown by field number."
            )),
        },
        Err(_) => Decoded {
            json: None,
            said: format!("Protobuf #{id} — not decoded: {why}"),
            problem: Some(format!(
                "Protobuf schema {id}: {why} — those values are shown as bytes."
            )),
        },
    }
}

/// One key's or value's bytes through the registry: its JSON, the schema
/// column's words, a problem; all `None` when it isn't framed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Read {
    pub json: Option<String>,
    pub said: Option<String>,
    pub problem: Option<String>,
}

impl Registry {
    /// A key's or value's bytes read (`whole`: none of it was cut by the fetch).
    pub async fn read(&self, bytes: Option<&[u8]>, whole: bool, label: &str) -> Read {
        let Some((id, payload)) = frame(bytes) else { return Read::default() };
        let prefix = if label == "value" { String::new() } else { format!("{label}: ") };
        if !whole {
            return Read {
                said: Some(format!("{prefix}schema #{id} — cut at 64 KB, not decoded")),
                ..Read::default()
            };
        }
        match self.schema(id).await {
            Ok(schema) => {
                let decoded = decode(payload, id, &schema);
                Read {
                    json: decoded.json,
                    said: Some(format!("{prefix}{}", decoded.said)),
                    problem: decoded.problem,
                }
            }
            Err(why) => Read {
                json: None,
                said: Some(format!("{prefix}schema #{id} — not decoded: {why}")),
                problem: Some(format!("Schema {id}: {why} — those values are shown as bytes.")),
            },
        }
    }
}

/// A record's key and value as their schemas read them; `said`, the schema
/// column's words; `problem`, the first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Values {
    pub key: Option<String>,
    pub value: Option<String>,
    pub said: Option<String>,
    pub problem: Option<String>,
}

impl Registry {
    /// Each message's key and value, as `KafkaDriver.schemaValues` reads them.
    pub async fn values(&self, messages: &[overterm_database::kafka_wire::Message]) -> Vec<Values> {
        let mut out = Vec::with_capacity(messages.len());
        for message in messages {
            let whole = message.value_size <= message.value.as_ref().map_or(0, Vec::len);
            let value = self.read(message.value.as_deref(), whole, "value").await;
            let key = self.read(message.key.as_deref(), true, "key").await;
            let mut parts = Vec::new();
            let mut problems = Vec::new();
            for read in [&value, &key] {
                if let Some(said) = &read.said {
                    parts.push(said.clone());
                }
                if let Some(problem) = &read.problem {
                    problems.push(problem.clone());
                }
            }
            out.push(Values {
                key: key.json,
                value: value.json,
                said: (!parts.is_empty()).then(|| parts.join("; ")),
                problem: problems.into_iter().next(),
            });
        }
        out
    }
}
