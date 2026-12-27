//! Where Docker's engine answers, found the way the `docker` CLI finds it, so
//! Overterm talks to the engine the person's terminal does:
//!
//! 1. `DOCKER_HOST`;
//! 2. `DOCKER_CONTEXT`, else `currentContext` in `~/.docker/config.json`;
//! 3. that context's record, `~/.docker/contexts/meta/<sha256(name)>/meta.json`
//!    (`Endpoints.docker.Host`) — `default` has none;
//! 4. `unix:///var/run/docker.sock` (on Windows `npipe:////./pipe/docker_engine`).

use std::collections::BTreeMap;
use std::path::Path;

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::runtime::Runtime;

/// `ssh://[user@]host[:port][/socket]`, as `DOCKER_HOST` and a context spell
/// a remote engine.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct SshTarget {
    pub user: Option<String>,
    pub host: String,
    pub port: Option<i64>,
    pub socket: Option<String>,
}

/// Swift's `Int(text)`.
fn int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

impl SshTarget {
    pub fn parse(url: &str) -> Option<SshTarget> {
        let mut rest = url.strip_prefix("ssh://")?;
        let mut socket = None;
        if let Some(slash) = rest.find('/') {
            let path = &rest[slash..];
            if path != "/" {
                socket = Some(path.to_owned());
            }
            rest = &rest[..slash];
        }
        let mut user = None;
        if let Some(at) = rest.rfind('@') {
            user = Some(&rest[..at]);
            rest = &rest[at + 1..];
        }
        let mut host = rest;
        let mut port = None;
        if rest.starts_with('[')
            && let Some(close) = rest.find(']')
        {
            host = &rest[1..close];
            if let Some(after) = rest[close + 1..].strip_prefix(':') {
                port = int(after);
            }
        } else if rest.matches(':').count() == 1
            && let Some(colon) = rest.find(':')
        {
            host = &rest[..colon];
            port = int(&rest[colon + 1..]);
        }
        if host.is_empty() {
            return None;
        }
        // A host or user ssh would read as an option — `ssh://-oProxyCommand=…`
        // — or with a space or a control character in it, is no address.
        for word in [host, user.unwrap_or("")] {
            if word.starts_with('-')
                || word.chars().any(|it| it.is_whitespace() || (it as u32) < 32)
            {
                return None;
            }
        }
        Some(SshTarget {
            user: user.filter(|it| !it.is_empty()).map(str::to_owned),
            host: host.to_owned(),
            port,
            socket,
        })
    }

    /// As `DOCKER_HOST` spells it.
    pub fn url(&self) -> String {
        let user = self.user.as_ref().map(|it| format!("{it}@")).unwrap_or_default();
        let host =
            if self.host.contains(':') { format!("[{}]", self.host) } else { self.host.clone() };
        let port = self.port.map(|it| format!(":{it}")).unwrap_or_default();
        format!("ssh://{user}{host}{port}{}", self.socket.as_deref().unwrap_or(""))
    }

    /// ssh's words for where to go, last on its command line.
    pub fn destination(&self) -> Vec<String> {
        let mut words = Vec::new();
        if let Some(user) = &self.user {
            words.extend(["-l".to_owned(), user.clone()]);
        }
        if let Some(port) = self.port.filter(|it| *it != 22) {
            words.extend(["-p".to_owned(), port.to_string()]);
        }
        // `--` ends ssh's options: nothing after it is read as one.
        words.extend(["--".to_owned(), self.host.clone()]);
        words
    }

    /// What the engine menu offers on the host, run in a terminal tab where
    /// ssh and sudo ask what they need.
    pub fn commands(&self) -> Vec<(String, String)> {
        let line = |tty: bool| {
            let mut words = vec!["ssh".to_owned()];
            if tty {
                words.push("-t".to_owned());
            }
            words.extend(self.destination());
            words.iter().map(|it| crate::commands::quote(it)).collect::<Vec<_>>().join(" ")
        };
        let host = &self.host;
        vec![
            (format!("Open a Shell on {host}"), line(false)),
            (
                format!("Edit the Engine's Settings on {host}"),
                format!("{} sudoedit /etc/docker/daemon.json", line(true)),
            ),
            (
                format!("Follow the Engine's Log on {host}"),
                format!("{} journalctl -fu docker", line(true)),
            ),
        ]
    }

    /// Why the host's end refused the last request, as ssh said it.
    pub fn refusal(stderr: &str) -> Option<String> {
        let line = stderr.split(['\n', '\r']).rfind(|it| it.contains("open failed"))?;
        let at = line.find("open failed: ")?;
        Some(line[at + "open failed: ".len()..].trim_matches([' ', '\t']).to_owned())
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Address {
    Unix(String),
    Tcp {
        host: String,
        port: i64,
    },
    /// A remote engine, its socket forwarded here by the system's ssh.
    Ssh(SshTarget),
    /// Windows' named pipe, `npipe:////./pipe/docker_engine`: the pipe's path.
    Pipe(String),
    /// Anything else, kept as written.
    Unsupported(String),
}

/// Where the engine answers, and why there.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Endpoint {
    pub address: Address,
    /// The context it came from, or None for `DOCKER_HOST` and the default.
    pub context: Option<String>,
    /// Why this one: "DOCKER_HOST", "context desktop-linux", "default".
    pub source: String,
}

pub const DEFAULT_HOST: &str = "unix:///var/run/docker.sock";
pub const WINDOWS_DEFAULT_HOST: &str = "npipe:////./pipe/docker_engine";

/// The default engine's address on this system.
pub fn default_host() -> &'static str {
    if cfg!(windows) { WINDOWS_DEFAULT_HOST } else { DEFAULT_HOST }
}

impl Endpoint {
    /// As `DOCKER_HOST` spells it.
    pub fn host(&self) -> String {
        match &self.address {
            Address::Unix(path) => format!("unix://{path}"),
            Address::Tcp { host, port } => {
                let host = if host.contains(':') { format!("[{host}]") } else { host.clone() };
                format!("tcp://{host}:{port}")
            }
            Address::Ssh(target) => target.url(),
            Address::Pipe(path) => format!("npipe://{}", path.replace('\\', "/")),
            Address::Unsupported(host) => host.clone(),
        }
    }

    /// Which engine this is, for a write decided earlier and done later.
    pub fn identity(&self) -> String {
        format!("{}#{}", self.host(), self.context.as_deref().unwrap_or(""))
    }

    /// The host a remote engine runs on — where its published ports are — or
    /// None for one on this computer.
    pub fn remote_host(&self) -> Option<&str> {
        match &self.address {
            Address::Tcp { host, .. } => {
                (!matches!(host.as_str(), "127.0.0.1" | "localhost" | "::1"))
                    .then_some(host.as_str())
            }
            Address::Ssh(target) => Some(&target.host),
            _ => None,
        }
    }

    /// What a question that deletes says it reaches.
    pub fn confirmation_scope(&self, runtime: Runtime) -> String {
        match self.remote_host() {
            Some(host) => format!("Remote engine on {host} · {}", self.source),
            None => format!("{} on this Mac · {}", runtime.name(), self.source),
        }
    }

    /// What a `docker` command is given to reach this engine: the context it
    /// came from, else its host; nothing for the default.
    pub fn environment(&self) -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        if let Some(context) = &self.context {
            out.insert("DOCKER_CONTEXT".to_owned(), context.clone());
        } else if self.source != "default" {
            out.insert("DOCKER_HOST".to_owned(), self.host());
        }
        out
    }

    /// `unix:///path`, `tcp://host:port`, `http://host:port`,
    /// `ssh://user@host`, `npipe:////./pipe/name`; anything else is
    /// unsupported, kept as written.
    pub fn address_of(host: &str) -> Address {
        if let Some(path) = host.strip_prefix("unix://") {
            return Address::Unix(path.to_owned());
        }
        if let Some(target) = SshTarget::parse(host) {
            return Address::Ssh(target);
        }
        if let Some(pipe) = host.strip_prefix("npipe://") {
            // `npipe:////./pipe/docker_engine` is `\\.\pipe\docker_engine`.
            return Address::Pipe(pipe.replace('/', "\\"));
        }
        for scheme in ["tcp://", "http://"] {
            let Some(rest) = host.strip_prefix(scheme) else { continue };
            let rest = rest.split('/').find(|it| !it.is_empty()).unwrap_or("");
            let parts: Vec<&str> = rest.split(':').collect();
            let port =
                if parts.len() > 1 { int(parts[parts.len() - 1]).unwrap_or(2375) } else { 2375 };
            let mut name =
                if parts.len() > 1 { parts[..parts.len() - 1].join(":") } else { rest.to_owned() };
            // `[::1]`: the brackets are the URL's, not the address's.
            if name.starts_with('[') && name.ends_with(']') && name.len() >= 2 {
                name = name[1..name.len() - 1].to_owned();
            }
            return Address::Tcp {
                host: if name.is_empty() { "127.0.0.1".to_owned() } else { name },
                port,
            };
        }
        Address::Unsupported(host.to_owned())
    }

    /// The context's record's folder name.
    pub fn meta_folder(context: &str) -> String {
        Sha256::digest(context.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// What the files say, in the CLI's order. `context_host` answers a
    /// context's endpoint from its record (None: no record).
    pub fn resolve(
        environment: &BTreeMap<String, String>,
        current_context: Option<&str>,
        default: &str,
        context_host: impl Fn(&str) -> Option<String>,
    ) -> Endpoint {
        if let Some(host) = environment.get("DOCKER_HOST").filter(|it| !it.is_empty()) {
            return Endpoint {
                address: Self::address_of(host),
                context: None,
                source: "DOCKER_HOST".to_owned(),
            };
        }
        let context = environment
            .get("DOCKER_CONTEXT")
            .map(String::as_str)
            .filter(|it| !it.is_empty())
            .or(current_context);
        if let Some(context) = context
            && context != "default"
            && let Some(host) = context_host(context)
        {
            return Endpoint {
                address: Self::address_of(&host),
                context: Some(context.to_owned()),
                source: format!("context {context}"),
            };
        }
        Endpoint { address: Self::address_of(default), context: None, source: "default".to_owned() }
    }

    /// The endpoint from what the CLI reads: the environment and the docker
    /// folder (`DOCKER_CONFIG`, else `~/.docker`, which the caller has from
    /// the platform's folders).
    pub fn current(environment: &BTreeMap<String, String>, docker: &Path) -> Endpoint {
        let config = read_json(&docker.join("config.json"));
        let current =
            config.as_ref().and_then(|it| it.get("currentContext")).and_then(Value::as_str);
        Self::resolve(environment, current, default_host(), |context| context_host(context, docker))
    }

    /// A context picked in Overterm, for Overterm alone: the CLI's own current
    /// context is never changed. None when it has no record.
    pub fn chosen(context: &str, docker: &Path) -> Option<Endpoint> {
        if context == "default" {
            return Some(Endpoint {
                address: Self::address_of(default_host()),
                context: Some("default".to_owned()),
                source: "docker.context".to_owned(),
            });
        }
        let host = context_host(context, docker)?;
        Some(Endpoint {
            address: Self::address_of(&host),
            context: Some(context.to_owned()),
            source: "docker.context".to_owned(),
        })
    }
}

fn read_json(path: &Path) -> Option<serde_json::Map<String, Value>> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn endpoint_host(json: &serde_json::Map<String, Value>) -> Option<String> {
    json.get("Endpoints")?.get("docker")?.get("Host")?.as_str().map(str::to_owned)
}

/// A context's endpoint, from its record.
pub fn context_host(context: &str, docker: &Path) -> Option<String> {
    let meta =
        docker.join("contexts").join("meta").join(Endpoint::meta_folder(context)).join("meta.json");
    endpoint_host(&read_json(&meta)?)
}

/// Every context there is, by name, for the switcher; the default first.
pub fn contexts(docker: &Path) -> Vec<(String, String)> {
    let folder = docker.join("contexts").join("meta");
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .map(|entries| entries.filter_map(|it| it.ok()?.file_name().into_string().ok()).collect())
        .unwrap_or_default();
    names.sort();
    let mut out = vec![("default".to_owned(), default_host().to_owned())];
    for name in names {
        let Some(json) = read_json(&folder.join(name).join("meta.json")) else { continue };
        let (Some(context), Some(host)) =
            (json.get("Name").and_then(Value::as_str), endpoint_host(&json))
        else {
            continue;
        };
        out.push((context.to_owned(), host));
    }
    out
}
