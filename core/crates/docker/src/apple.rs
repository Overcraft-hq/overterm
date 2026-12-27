//! Apple's `container` (github.com/apple/container): Linux containers in light
//! VMs on Apple silicon. It speaks no Engine API, so the Docker page reads it
//! through its CLI's `--format json`. Read defensively: the tool is young and
//! its output has changed shape between releases, so a field that isn't
//! there, or is another type, is left out rather than failing the list.
//! Swift's `AppleContainers` and `AppleContainerCommands`.

use std::collections::BTreeMap;

use overterm_masking::arguments::mask_arguments;
use overterm_masking::names::masked;
use serde_json::{Map, Value};
use unicode_segmentation::UnicodeSegmentation;

/// A time, in seconds since 1970.
pub type Time = f64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Running,
    Stopped,
    Stopping,
    Unknown,
}

impl State {
    fn of(word: &str) -> State {
        match word {
            "running" => State::Running,
            "stopped" => State::Stopped,
            "stopping" => State::Stopping,
            _ => State::Unknown,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            State::Running => "running",
            State::Stopped => "stopped",
            State::Stopping => "stopping",
            State::Unknown => "unknown",
        }
    }

    pub fn is_up(self) -> bool {
        matches!(self, State::Running | State::Stopping)
    }
}

/// One container, as `container list --all --format json` lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Container {
    pub id: String,
    pub image: String,
    pub state: State,
    pub command: Vec<String>,
    /// `KEY=value`, secret-looking values masked as they are read.
    pub environment: Vec<String>,
    pub working_directory: Option<String>,
    pub ports: Vec<Port>,
    pub networks: Vec<Network>,
    pub mounts: Vec<Mount>,
    pub labels: BTreeMap<String, String>,
    pub platform: Option<String>,
    pub cpus: Option<i64>,
    pub memory_bytes: Option<u64>,
    pub created: Option<Time>,
    pub started: Option<Time>,
}

impl Container {
    /// The address another program reaches it at: its first network's.
    pub fn address(&self) -> Option<&str> {
        self.networks.first()?.address.as_deref()
    }
}

/// A published port: `-p 8080:80` is host 8080 to container 80.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Port {
    pub host_address: String,
    pub host_port: i64,
    pub container_port: i64,
    pub proto: String,
    /// A range's length: `-p 8000-8002:8000-8002` is three.
    pub count: i64,
}

impl Port {
    /// `127.0.0.1:8080→80/tcp`, a range `8000-8002→…`.
    pub fn label(&self) -> String {
        let range = |start: i64| {
            if self.count > 1 {
                format!("{start}-{}", start + self.count - 1)
            } else {
                start.to_string()
            }
        };
        let address = if self.host_address.is_empty() || self.host_address == "0.0.0.0" {
            String::new()
        } else {
            format!("{}:", self.host_address)
        };
        format!("{address}{}→{}/{}", range(self.host_port), range(self.container_port), self.proto)
    }

    /// Where a browser reaches it on this computer: TCP only, the host's
    /// address, a wildcard as localhost.
    pub fn url(&self) -> Option<String> {
        if self.proto != "tcp" {
            return None;
        }
        let address = self.host_address.as_str();
        let host = if address.is_empty() || address == "0.0.0.0" || address == "::" {
            "localhost".to_owned()
        } else if address.contains(':') {
            format!("[{address}]")
        } else {
            address.to_owned()
        };
        Some(format!("http://{host}:{}", self.host_port))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    pub name: String,
    pub hostname: Option<String>,
    /// Its IPv4 address without the prefix length.
    pub address: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mount {
    pub source: String,
    pub destination: String,
}

/// One image, as `container image list --format json` lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    /// Its digest without the algorithm, as the tool's own `id`.
    pub digest_id: String,
    /// As the tool keeps it: `docker.io/library/alpine:3.20`.
    pub reference: String,
    pub digest: Option<String>,
    /// Every platform's content added up.
    pub size: Option<i64>,
    pub platforms: Vec<String>,
    pub created: Option<Time>,
}

impl Image {
    /// A row a tag: two tags of one image share its digest.
    pub fn id(&self) -> &str {
        &self.reference
    }

    /// As a person would type it: Docker Hub's prefix left out.
    pub fn short_name(&self) -> String {
        short_reference(&self.reference)
    }
}

/// One volume, as `container volume list --format json` lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct Volume {
    pub name: String,
    pub driver: Option<String>,
    pub format: Option<String>,
    /// Its disk image on the computer.
    pub source: Option<String>,
    /// How large it may grow — its disk image is sparse.
    pub size_bytes: Option<u64>,
    pub labels: BTreeMap<String, String>,
    pub created: Option<Time>,
}

/// `container system status --format json`: whether its service answers.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Service {
    Running {
        version: Option<String>,
    },
    /// Installed but not started: `container system start`.
    Stopped,
    /// What it said made no sense: its words.
    Unreadable(String),
}

/// `docker.io/library/nginx:alpine` is `nginx:alpine`.
pub fn short_reference(reference: &str) -> String {
    for prefix in ["docker.io/library/", "docker.io/"] {
        if let Some(rest) = reference.strip_prefix(prefix) {
            return rest.to_owned();
        }
    }
    reference.to_owned()
}

pub fn containers(data: &[u8]) -> Vec<Container> {
    array(data).iter().filter_map(container).collect()
}

pub fn images(data: &[u8]) -> Vec<Image> {
    array(data).iter().filter_map(image).collect()
}

pub fn volumes(data: &[u8]) -> Vec<Volume> {
    array(data).iter().filter_map(volume).collect()
}

pub fn service(data: &[u8]) -> Service {
    let object = serde_json::from_slice::<Value>(data).ok();
    let status = object.as_ref().and_then(|it| it.get("status")).and_then(Value::as_str);
    let Some(status) = status.filter(|_| object.as_ref().is_some_and(Value::is_object)) else {
        let text = String::from_utf8_lossy(data);
        let text = text.trim();
        return Service::Unreadable(text.graphemes(true).take(300).collect());
    };
    if status != "running" {
        return Service::Stopped;
    }
    let version = object
        .as_ref()
        .and_then(|it| it.get("server"))
        .and_then(|it| it.get("version"))
        .and_then(Value::as_str)
        .map(str::to_owned);
    Service::Running { version }
}

fn array(data: &[u8]) -> Vec<Map<String, Value>> {
    // Nothing at all is an empty list: the tool prints nothing for none.
    if data.iter().all(|it| matches!(it, b' ' | b'\n' | b'\r' | b'\t')) {
        return Vec::new();
    }
    match serde_json::from_slice::<Value>(data) {
        Ok(Value::Array(items)) => items
            .into_iter()
            .filter_map(|it| if let Value::Object(map) = it { Some(map) } else { None })
            .collect(),
        _ => Vec::new(),
    }
}

/// `NSNumber.stringValue`: a whole number without a fraction, a boolean as
/// 1 or 0.
fn number_text(value: &Value) -> Option<String> {
    match value {
        Value::Bool(it) => Some(if *it { "1" } else { "0" }.to_owned()),
        Value::Number(number) => Some(match (number.as_i64(), number.as_u64(), number.as_f64()) {
            (Some(it), _, _) => it.to_string(),
            (_, Some(it), _) => it.to_string(),
            (_, _, Some(it)) if it.fract() == 0.0 && it.abs() < 1e15 => format!("{it:.0}"),
            (_, _, Some(it)) => it.to_string(),
            _ => return None,
        }),
        _ => None,
    }
}

fn string(value: Option<&Value>) -> Option<String> {
    match value? {
        Value::String(text) => Some(text.clone()),
        it @ (Value::Number(_) | Value::Bool(_)) => number_text(it),
        // An address the tool may encode as its parts.
        Value::Object(object) => string(
            object
                .get("address")
                .or_else(|| object.get("value"))
                .or_else(|| object.get("description")),
        ),
        _ => None,
    }
}

/// Swift's `Int(text)`.
fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

#[allow(clippy::cast_possible_truncation)]
fn int(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Bool(it) => Some(i64::from(*it)),
        Value::Number(number) => number.as_i64().or_else(|| number.as_f64().map(|it| it as i64)),
        Value::String(text) => swift_int(text),
        _ => None,
    }
}

fn object(value: Option<&Value>) -> Option<&Map<String, Value>> {
    value?.as_object()
}

fn list(value: Option<&Value>) -> &[Value] {
    value.and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

fn strings(value: Option<&Value>) -> BTreeMap<String, String> {
    object(value)
        .map(|map| {
            map.iter()
                .filter_map(|(key, value)| Some((key.clone(), string(Some(value))?)))
                .collect()
        })
        .unwrap_or_default()
}

/// ISO 8601, with or without fractions — or seconds since 2001, the
/// encoder's own default.
pub fn date(value: Option<&Value>) -> Option<Time> {
    match value? {
        Value::Number(number) => number.as_f64().map(|it| it + crate::builds::REFERENCE),
        Value::Bool(it) => Some(f64::from(u8::from(*it)) + crate::builds::REFERENCE),
        Value::String(text) => {
            let stamp: jiff::Timestamp = text.parse().ok()?;
            #[allow(clippy::cast_precision_loss)]
            let seconds = stamp.as_second() as f64;
            Some(seconds + f64::from(stamp.subsec_nanosecond()) / 1e9)
        }
        _ => None,
    }
}

/// `linux/arm64`, a variant after it: `linux/arm/v7`.
fn platform(value: Option<&Value>) -> Option<String> {
    let object = object(value)?;
    let (os, architecture) = (string(object.get("os"))?, string(object.get("architecture"))?);
    let parts: Vec<String> = [Some(os), Some(architecture), string(object.get("variant"))]
        .into_iter()
        .flatten()
        .filter(|it| !it.is_empty())
        .collect();
    Some(parts.join("/"))
}

fn masked_variable(pair: &str) -> String {
    match pair.split_once('=') {
        Some((key, value)) => format!("{key}={}", masked(key, value)),
        None => pair.to_owned(),
    }
}

fn container(object_map: &Map<String, Value>) -> Option<Container> {
    let empty = Map::new();
    let configuration = object(object_map.get("configuration")).unwrap_or(&empty);
    let id = string(object_map.get("id")).or_else(|| string(configuration.get("id")))?;
    if id.is_empty() {
        return None;
    }
    // 1.7: `status` an object — state, networks, startedDate. Before it: a
    // word, the networks beside it.
    let status = object_map.get("status");
    let status_object = object(status);
    let state = string(status)
        .or_else(|| string(status_object.and_then(|it| it.get("state"))))
        .unwrap_or_default();
    let image = object(configuration.get("image"));
    let process = object(configuration.get("initProcess")).unwrap_or(&empty);
    let mut command: Vec<String> = string(process.get("executable")).into_iter().collect();
    command.extend(list(process.get("arguments")).iter().filter_map(|it| string(Some(it))));
    let resources = object(configuration.get("resources"));
    let networks =
        status_object.and_then(|it| it.get("networks")).or_else(|| object_map.get("networks"));
    Some(Container {
        id,
        image: string(image.and_then(|it| it.get("reference"))).unwrap_or_default(),
        state: State::of(&state),
        command: mask_arguments(&command),
        environment: list(process.get("environment"))
            .iter()
            .filter_map(|it| string(Some(it)))
            .map(|it| masked_variable(&it))
            .collect(),
        working_directory: string(process.get("workingDirectory")),
        ports: list(configuration.get("publishedPorts"))
            .iter()
            .filter_map(|it| port(it.as_object()))
            .collect(),
        networks: list(networks).iter().filter_map(|it| network(it.as_object())).collect(),
        mounts: list(configuration.get("mounts"))
            .iter()
            .filter_map(|it| mount(it.as_object()))
            .collect(),
        labels: strings(configuration.get("labels")),
        platform: platform(configuration.get("platform")),
        cpus: int(resources.and_then(|it| it.get("cpus"))),
        memory_bytes: int(resources.and_then(|it| it.get("memoryInBytes")))
            .map(|it| it.max(0).unsigned_abs()),
        created: date(configuration.get("creationDate")),
        started: date(
            status_object
                .and_then(|it| it.get("startedDate"))
                .or_else(|| object_map.get("startedDate")),
        ),
    })
}

fn port(object: Option<&Map<String, Value>>) -> Option<Port> {
    let object = object?;
    let (host, inside) = (int(object.get("hostPort"))?, int(object.get("containerPort"))?);
    Some(Port {
        host_address: string(object.get("hostAddress")).unwrap_or_default(),
        host_port: host,
        container_port: inside,
        proto: string(object.get("proto")).unwrap_or_else(|| "tcp".to_owned()),
        count: int(object.get("count")).unwrap_or(1).max(1),
    })
}

fn network(object: Option<&Map<String, Value>>) -> Option<Network> {
    let object = object?;
    let name = string(object.get("network"))?;
    let cidr = string(object.get("ipv4Address")).or_else(|| string(object.get("address")));
    Some(Network {
        name,
        hostname: string(object.get("hostname")),
        address: cidr
            .map(|it| it.split('/').find(|part| !part.is_empty()).unwrap_or(&it).to_owned()),
    })
}

fn mount(object: Option<&Map<String, Value>>) -> Option<Mount> {
    let object = object?;
    Some(Mount {
        destination: string(object.get("destination"))?,
        source: string(object.get("source")).unwrap_or_default(),
    })
}

fn image(object_map: &Map<String, Value>) -> Option<Image> {
    let empty = Map::new();
    let configuration = object(object_map.get("configuration")).unwrap_or(&empty);
    let reference = string(configuration.get("name"))
        .or_else(|| string(configuration.get("reference")))
        .or_else(|| string(object_map.get("reference")))?;
    if reference.is_empty() {
        return None;
    }
    let descriptor =
        object(configuration.get("descriptor").or_else(|| object_map.get("descriptor")));
    let digest = string(descriptor.and_then(|it| it.get("digest")));
    let variants: Vec<&Map<String, Value>> =
        list(object_map.get("variants")).iter().filter_map(Value::as_object).collect();
    // An index's attestations are `unknown/unknown`: not a platform.
    let platforms = variants
        .iter()
        .filter_map(|it| platform(it.get("platform")))
        .filter(|it| it != "unknown/unknown")
        .collect();
    let sizes: Vec<i64> = variants.iter().filter_map(|it| int(it.get("size"))).collect();
    let digest_id = string(object_map.get("id"))
        .or_else(|| digest.as_ref().map(|it| it.rsplit(':').next().unwrap_or(it).to_owned()))
        .unwrap_or_else(|| reference.clone());
    Some(Image {
        digest_id,
        size: if sizes.is_empty() {
            int(descriptor.and_then(|it| it.get("size")))
        } else {
            Some(sizes.iter().sum())
        },
        reference,
        digest,
        platforms,
        created: date(configuration.get("creationDate")),
    })
}

fn volume(object_map: &Map<String, Value>) -> Option<Volume> {
    let configuration = object(object_map.get("configuration")).unwrap_or(object_map);
    let name = string(configuration.get("name")).or_else(|| string(object_map.get("id")))?;
    if name.is_empty() {
        return None;
    }
    Some(Volume {
        name,
        driver: string(configuration.get("driver")),
        format: string(configuration.get("format")),
        source: string(configuration.get("source")),
        size_bytes: int(configuration.get("sizeInBytes")).map(|it| it.max(0).unsigned_abs()),
        labels: strings(configuration.get("labels")),
        created: date(configuration.get("creationDate").or_else(|| configuration.get("createdAt"))),
    })
}

/// What Overterm asks of `container`, and the commands typed into a
/// terminal tab.
pub mod commands {
    use crate::commands::quote;

    fn words(words: &[&str]) -> Vec<String> {
        words.iter().map(|it| (*it).to_owned()).collect()
    }

    pub fn status() -> Vec<String> {
        words(&["system", "status", "--format", "json"])
    }
    pub fn list() -> Vec<String> {
        words(&["list", "--all", "--format", "json"])
    }
    pub fn images() -> Vec<String> {
        words(&["image", "list", "--format", "json"])
    }
    pub fn volumes() -> Vec<String> {
        words(&["volume", "list", "--format", "json"])
    }
    pub fn start(id: &str) -> Vec<String> {
        words(&["start", id])
    }
    pub fn stop(id: &str) -> Vec<String> {
        words(&["stop", id])
    }
    pub fn kill(id: &str) -> Vec<String> {
        words(&["kill", id])
    }
    /// Running ones stopped first, as `docker rm -f`.
    pub fn delete(id: &str) -> Vec<String> {
        words(&["delete", "--force", id])
    }
    pub fn delete_image(reference: &str) -> Vec<String> {
        words(&["image", "delete", reference])
    }
    pub fn delete_volume(name: &str) -> Vec<String> {
        words(&["volume", "delete", name])
    }
    pub fn prune() -> Vec<String> {
        words(&["prune"])
    }
    pub fn prune_images() -> Vec<String> {
        words(&["image", "prune"])
    }
    pub fn prune_volumes() -> Vec<String> {
        words(&["volume", "prune"])
    }

    /// The tool as a terminal tab types it: its full path.
    pub fn typed(tool: &str, arguments: &[String]) -> String {
        std::iter::once(tool.to_owned())
            .chain(arguments.iter().cloned())
            .map(|it| quote(&it))
            .collect::<Vec<_>>()
            .join(" ")
    }
    pub fn shell(tool: &str, id: &str) -> String {
        typed(tool, &words(&["exec", "-it", id, "sh"]))
    }
    pub fn follow_logs(tool: &str, id: &str) -> String {
        typed(tool, &words(&["logs", "--follow", "-n", "200", id]))
    }
    pub fn run(tool: &str, reference: &str) -> String {
        typed(tool, &words(&["run", "-it", "--rm", reference]))
    }
    pub fn pull(tool: &str, reference: &str) -> String {
        typed(tool, &words(&["image", "pull", reference]))
    }
    pub fn start_service(tool: &str) -> String {
        typed(tool, &words(&["system", "start"]))
    }
    pub fn stop_service(tool: &str) -> String {
        typed(tool, &words(&["system", "stop"]))
    }
}
