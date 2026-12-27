//! What a pane's shell is started with, so that the agent in it finds the
//! bridge.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::core::NAME;
use crate::keys::NoKey;

/// The file that Claude Code is started with (`--mcp-config`).
pub(crate) const CONFIG: &str = "OVERTERM_MCP_CONFIG";
/// The key. In the environment and nowhere else.
pub(crate) const KEY: &str = "OVERTERM_MCP_TOKEN";
/// The pane's own address.
pub(crate) const ADDRESS: &str = "OVERTERM_MCP_URL";
/// Where its agent's hooks go.
pub(crate) const HOOKS: &str = "OVERTERM_HOOK_URL";

/// How a pane reaches the bridge, where it isn't an ordinary one.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PaneOptions {
    /// Its agent runs in a container, and is given only what is for containers
    /// ([`Feature::in_containers`](crate::Feature::in_containers)).
    pub container: Option<Container>,
}

/// Where the bridge is from inside a container.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    /// This computer's name there: `host.docker.internal`, or a proxy's.
    pub host: String,
    /// The port there, where it isn't the bridge's own.
    pub port: Option<u16>,
}

/// What goes into the environment of a pane's shell, the key among it.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct PaneEnvironment(Vec<(&'static str, Zeroizing<String>)>);

impl PaneEnvironment {
    pub(crate) fn add(&mut self, name: &'static str, value: impl Into<String>) {
        self.0.push((name, Zeroizing::new(value.into())));
    }

    pub fn iter(&self) -> impl Iterator<Item = (&'static str, &str)> {
        self.0.iter().map(|(name, value)| (*name, value.as_str()))
    }

    pub fn get(&self, name: &str) -> Option<&str> {
        self.iter().find(|(other, _)| *other == name).map(|(_, value)| value)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// What Claude Code's config file for this pane holds, for the folder of a
    /// container, where the bridge writes none.
    pub fn config(&self) -> Option<Value> {
        self.get(ADDRESS).map(config)
    }
}

impl fmt::Debug for PaneEnvironment {
    /// The names alone.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_list().entries(self.0.iter().map(|(name, _)| name)).finish()
    }
}

/// Why a pane starts without the bridge.
#[derive(Debug)]
pub enum PaneError {
    /// There is no key for it.
    Key(NoKey),
    /// Its config file can't be written.
    File(io::Error),
    /// Its name is none that may stand in an address and a file's name.
    Name,
}

impl fmt::Display for PaneError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Key(why) => write!(f, "{why}"),
            Self::File(why) => write!(f, "the pane's config for its agent can't be written: {why}"),
            Self::Name => f.write_str("a pane's name is letters, digits, “-” and “_”"),
        }
    }
}

impl std::error::Error for PaneError {}

pub(crate) fn is_name(tag: &str) -> bool {
    (1..=64).contains(&tag.len())
        && tag.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"-_".contains(&byte))
}

pub(crate) fn address(host: &str, tag: &str) -> String {
    format!("http://{host}/mcp/{tag}")
}

pub(crate) fn hook_address(host: &str, tag: &str) -> String {
    format!("http://{host}/hook/{tag}")
}

/// Claude Code's config: the key by its name alone, which Claude Code reads from
/// the environment it was started in.
pub(crate) fn config(address: &str) -> Value {
    json!({"mcpServers": {NAME: {
        "type": "http", "url": address,
        "headers": {"Authorization": format!("Bearer ${{{KEY}}}")},
    }}})
}

/// The folder of the panes' config files.
pub(crate) struct Configs(PathBuf);

impl Configs {
    /// What an earlier run left there goes, its own files alone.
    pub(crate) fn new(folder: PathBuf) -> io::Result<Self> {
        std::fs::create_dir_all(&folder)?;
        for entry in std::fs::read_dir(&folder)?.flatten() {
            let name = entry.file_name();
            let is_ours = name.to_str().and_then(|name| name.strip_suffix(".json"));
            if is_ours.is_some_and(is_name) && entry.file_type().is_ok_and(|kind| kind.is_file()) {
                let _ = std::fs::remove_file(entry.path());
            }
        }
        Ok(Self(folder))
    }

    /// There is no secret in it, but where a pane's tools are: it is its user's
    /// alone, as `tempfile` makes them.
    pub(crate) fn write(&self, tag: &str, config: &Value) -> io::Result<PathBuf> {
        let mut file = tempfile::Builder::new().prefix(".mcp-").tempfile_in(&self.0)?;
        serde_json::to_writer_pretty(&mut file, config)?;
        let path = self.path(tag);
        file.persist(&path)?;
        Ok(path)
    }

    pub(crate) fn remove(&self, tag: &str) {
        let _ = std::fs::remove_file(self.path(tag));
    }

    fn path(&self, tag: &str) -> PathBuf {
        Path::new(&self.0).join(format!("{tag}.json"))
    }
}
