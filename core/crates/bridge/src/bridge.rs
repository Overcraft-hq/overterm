//! What the app has of the bridge.

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::approvals::{AnswerError, Reply, Request};
use crate::asker::Who;
use crate::config::{self, Configs, PaneEnvironment, PaneError, PaneOptions};
use crate::core::Core;
use crate::feature::{Feature, Registry, RegistryError};
use crate::lock;
use crate::log::Logged;
use crate::server::{Limits, Server};

/// What the bridge asks the app and tells it. It is called on the bridge's own
/// threads, never with a lock of the bridge's held, and answers from what the
/// app keeps for it: what waits for the window's thread here keeps an agent's
/// call waiting.
pub trait Host: Send + Sync {
    /// Who works in `pane` now. `None`: it has closed.
    fn who(&self, pane: &str) -> Option<Who>;

    /// What the setting `agents.alwaysAllowedTools` holds in effect: while an
    /// edit from outside is held, what was there before it.
    fn always_allowed(&self) -> Vec<String>;

    /// The person answered Always Allow: `tool` goes into that setting.
    fn allow_always(&self, tool: &str);

    /// A question came or went: [`Bridge::questions`].
    fn questions_changed(&self);

    /// A pane's agent called something, or a call went on: [`Bridge::calls`].
    fn calls_changed(&self, _pane: &str) {}

    /// Whether the app listens to what the agents' hooks say.
    fn takes_hooks(&self) -> bool {
        false
    }

    /// A sentence for the agent of `pane` alone, after what every agent is told of the
    /// tools. `None`: there is none.
    fn told(&self, _pane: &str) -> Option<String> {
        None
    }

    /// What a hook of `pane`'s agent said, unread: at most a megabyte, from a
    /// program that has the pane's key.
    fn hook(&self, _pane: &str, _event: &[u8]) {}
}

/// Where the bridge keeps its files, and what it says of itself.
#[derive(Debug, Clone)]
pub struct Options {
    /// A folder of its own for the panes' config files. What an earlier run left
    /// there goes.
    pub folder: PathBuf,
    /// The app's version.
    pub version: String,
}

/// Why there is no bridge.
#[derive(Debug)]
pub enum BridgeError {
    Tool(RegistryError),
    Folder(io::Error),
    Listen(io::Error),
}

impl fmt::Display for BridgeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Tool(why) => write!(f, "{why}"),
            Self::Folder(why) => write!(f, "the folder of the agents' config: {why}"),
            Self::Listen(why) => write!(f, "the agents' server can't listen: {why}"),
        }
    }
}

impl std::error::Error for BridgeError {}

/// The server, its panes, and the questions its agents ask. Dropped, all that
/// goes on in it ends, and nothing of it keeps the app from quitting.
pub struct Bridge {
    core: Arc<Core>,
    configs: Configs,
    limits: Limits,
    server: Mutex<Serving>,
}

#[derive(Default)]
struct Serving {
    now: Option<Server>,
    /// Where it listened: the running panes look there for it.
    port: Option<u16>,
}

impl Bridge {
    /// How long a question waits for its answer.
    pub const WAITS: Duration = Duration::from_secs(600);

    /// With every feature's tools, whether they are on or not. It listens once
    /// there is something to serve ([`update`](Self::update)).
    pub fn new(
        options: Options,
        features: Vec<Feature>,
        host: Arc<dyn Host>,
    ) -> Result<Self, BridgeError> {
        Self::with(options, features, host, Self::WAITS, Limits::default())
    }

    pub(crate) fn with(
        options: Options,
        features: Vec<Feature>,
        host: Arc<dyn Host>,
        waits: Duration,
        limits: Limits,
    ) -> Result<Self, BridgeError> {
        let registry = Registry::new(features).map_err(BridgeError::Tool)?;
        let configs = Configs::new(options.folder).map_err(BridgeError::Folder)?;
        let core = Arc::new(Core::new(registry, host, options.version, waits));
        let bridge = Self { core, configs, limits, server: Mutex::default() };
        bridge.update()?;
        Ok(bridge)
    }

    #[cfg(test)]
    pub(crate) fn core(&self) -> &Arc<Core> {
        &self.core
    }

    /// To be called when a setting changed: the server listens exactly while an
    /// agent is given something, and every agent whose tools are others now is
    /// told.
    pub fn update(&self) -> Result<(), BridgeError> {
        let is_wanted = self.core.registry.is_any_on() || self.core.host.takes_hooks();
        let mut serving = lock(&self.server);
        match (&serving.now, is_wanted) {
            (Some(server), true) => server.lists_changed(),
            (None, true) => {
                let server = Server::start(self.core.clone(), serving.port, self.limits.clone());
                let server = server.map_err(BridgeError::Listen)?;
                serving.port = Some(server.port());
                serving.now = Some(server);
            }
            (_, false) => {
                let ended = serving.now.take();
                drop(serving);
                drop(ended);
            }
        }
        Ok(())
    }

    /// Where it listens, while it does.
    pub fn port(&self) -> Option<u16> {
        lock(&self.server).now.as_ref().map(Server::port)
    }

    /// What `pane`'s shell is started with, for its agent to find the bridge by:
    /// empty while agents are given nothing. `pane` is a name nobody had before.
    pub fn enter(&self, pane: &str, options: PaneOptions) -> Result<PaneEnvironment, PaneError> {
        let mut environment = PaneEnvironment::default();
        if !config::is_name(pane) {
            return Err(PaneError::Name);
        }
        let Some(port) = self.port() else { return Ok(environment) };
        let inside = options
            .container
            .map(|inside| format!("{}:{}", inside.host, inside.port.unwrap_or(port)));
        let hosts: Vec<_> = inside.iter().cloned().collect();
        let key = self.core.panes.enter(pane, hosts, inside.is_some()).map_err(PaneError::Key)?;
        let host = inside.clone().unwrap_or_else(|| format!("127.0.0.1:{port}"));
        if self.core.registry.is_any_on() {
            let address = config::address(&host, pane);
            // A container has a folder of its own (`PaneEnvironment::config`).
            if inside.is_none() {
                let file = self.configs.write(pane, &config::config(&address));
                let file = file.map_err(PaneError::File)?;
                environment.add(config::CONFIG, file.to_string_lossy());
            }
            environment.add(config::ADDRESS, address);
        }
        if self.core.host.takes_hooks() {
            environment.add(config::HOOKS, config::hook_address(&host, pane));
        }
        if !environment.is_empty() {
            environment.add(config::KEY, key.told());
        }
        Ok(environment)
    }

    /// The pane is gone: its key opens nothing any more, its calls are given up,
    /// and what it asked isn't shown.
    pub fn leave(&self, pane: &str) {
        self.core.remove(pane);
        if config::is_name(pane) {
            self.configs.remove(pane);
        }
    }

    /// The tab of `pane` was closed and may come back: what it asks is refused,
    /// for there is nowhere to show it.
    pub fn tab_closed(&self, pane: &str) {
        self.core.approvals.closed(pane);
    }

    pub fn tab_is_back(&self, pane: &str) {
        self.core.approvals.back(pane);
    }

    /// What the agents ask, the oldest first.
    pub fn questions(&self) -> Vec<Request> {
        self.core.approvals.waiting()
    }

    /// The person's answer. An error leaves the question open.
    pub fn answer(&self, question: u64, reply: &Reply) -> Result<(), AnswerError> {
        self.core.approvals.answer(question, reply)
    }

    /// What the agents of `pane` called, the newest first.
    pub fn calls(&self, pane: &str) -> Vec<Logged> {
        self.core.log.of(pane)
    }

    /// The panes with an agent that has read another list of tools than it would
    /// get now. Most read it again when they are told; a few only when they
    /// connect anew.
    pub fn behind(&self) -> Vec<String> {
        self.core.behind()
    }
}

impl fmt::Debug for Bridge {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Bridge(at {:?})", self.port())
    }
}
