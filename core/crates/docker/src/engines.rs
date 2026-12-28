//! What kind of engine Overterm talks to, and so what it asks before a write
//! there (Swift's `DockerEngineClass`, `DockerEngineGuard`). A class set by
//! hand in `docker.engines` only ever raises the one its address gives —
//! local or remote; production is only ever set by hand, never read from a
//! name. `writable: false` makes Overterm change nothing there, production
//! included; nothing is locked otherwise. Pure.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::endpoint::Endpoint;
use crate::engine::ContainerAction;
use crate::runtime::Runtime;

/// What production's questions put before what they reach.
pub const PRODUCTION_MARK: &str = "PRODUCTION · ";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum EngineClass {
    Local,
    Remote,
    Production,
}

impl EngineClass {
    pub fn raw(self) -> &'static str {
        match self {
            EngineClass::Local => "local",
            EngineClass::Remote => "remote",
            EngineClass::Production => "production",
        }
    }

    pub fn from_raw(raw: &str) -> Option<EngineClass> {
        [EngineClass::Local, EngineClass::Remote, EngineClass::Production]
            .into_iter()
            .find(|it| it.raw() == raw)
    }

    pub fn title(self) -> &'static str {
        match self {
            EngineClass::Local => "Local",
            EngineClass::Remote => "Remote",
            EngineClass::Production => "Production",
        }
    }
}

/// An engine's own settings: its entry in `docker.engines`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EngineSettings {
    /// Set by hand; only raises. None: the address decides.
    pub class: Option<EngineClass>,
    /// None: writable, on every class.
    pub writable: Option<bool>,
    /// Agents' writes on a remote or production engine: off unless true.
    pub agent_writes: Option<bool>,
}

impl EngineSettings {
    /// One entry's fields; a class Overterm doesn't know is none.
    pub fn of(fields: &Value) -> EngineSettings {
        EngineSettings {
            class: fields.get("class").and_then(Value::as_str).and_then(EngineClass::from_raw),
            writable: fields.get("writable").and_then(Value::as_bool),
            agent_writes: fields.get("agentWrites").and_then(Value::as_bool),
        }
    }

    /// Every engine's, from the setting's value: an object of entries.
    pub fn all(value: Option<&Value>) -> BTreeMap<String, EngineSettings> {
        let entries = value.and_then(Value::as_object).into_iter().flatten();
        entries.map(|(key, fields)| (key.clone(), EngineSettings::of(fields))).collect()
    }
}

/// Where it is, before any setting.
pub fn located(endpoint: &Endpoint) -> EngineClass {
    if endpoint.remote_host().is_none() { EngineClass::Local } else { EngineClass::Remote }
}

/// The class in force: where it is, raised by a class set by hand.
pub fn classify(endpoint: &Endpoint, set: Option<EngineClass>) -> EngineClass {
    located(endpoint).max(set.unwrap_or(EngineClass::Local))
}

/// Its entry: by its context's name, else its host as written, else its
/// address as `DOCKER_HOST` spells it.
pub fn settings_of(endpoint: &Endpoint, all: &BTreeMap<String, EngineSettings>) -> EngineSettings {
    let keys = [
        endpoint.context.clone(),
        endpoint.remote_host().map(str::to_owned),
        Some(endpoint.host()),
    ];
    keys.into_iter().flatten().find_map(|key| all.get(&key).cloned()).unwrap_or_default()
}

/// A write Overterm, or an agent, is about to make on the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Write {
    /// A container, image, volume, network, build record or model removed.
    Remove,
    /// `docker compose down`.
    Down,
    /// Clean Up's prunes.
    Prune,
    /// A shell or a command inside a container.
    Exec,
    Stop,
    Restart,
    /// What makes something new from outside it: Run, an image pulled, tagged
    /// or built. A plain question on production.
    Change,
    /// Anything else: start, pause, compose up, settings, a rename.
    Other,
}

impl Write {
    pub fn of(action: ContainerAction) -> Write {
        match action {
            ContainerAction::Stop | ContainerAction::Kill => Write::Stop,
            ContainerAction::Restart => Write::Restart,
            _ => Write::Other,
        }
    }
}

/// What a write asks first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Gate {
    /// Nothing more than usual: an engine that isn't production.
    None,
    /// A plain question naming the engine: stop and restart on production.
    Plain,
    /// The engine's name typed: remove, down, prune and exec on production.
    Typed(String),
    /// Not done: the engine is set `writable: false`.
    Refused(String),
}

/// The engine connected now, as its writes see it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EngineGuard {
    pub class: EngineClass,
    pub writable: bool,
    /// Its entry's `agentWrites`.
    pub agent_writes_set: Option<bool>,
    /// The name a production write is typed with: its host, else its context,
    /// else the runtime's name.
    pub name: String,
    /// What a question says it reaches.
    pub scope: String,
}

impl EngineGuard {
    pub fn new(
        endpoint: &Endpoint,
        runtime: Runtime,
        all: &BTreeMap<String, EngineSettings>,
    ) -> EngineGuard {
        let settings = settings_of(endpoint, all);
        let context = endpoint.context.clone().filter(|it| it != "default");
        let name = endpoint.remote_host().map(str::to_owned).or(context);
        EngineGuard {
            class: classify(endpoint, settings.class),
            writable: settings.writable.unwrap_or(true),
            agent_writes_set: settings.agent_writes,
            name: name.unwrap_or_else(|| runtime.name().to_owned()),
            scope: endpoint.confirmation_scope(runtime),
        }
    }

    pub fn is_production(&self) -> bool {
        self.class == EngineClass::Production
    }

    /// What a question about a write says it reaches: production's mark first.
    pub fn question_scope(&self) -> String {
        if self.is_production() {
            format!("{PRODUCTION_MARK}{}", self.scope)
        } else {
            self.scope.clone()
        }
    }

    /// Why nothing may be written here; None when it may.
    pub fn read_only_reason(&self) -> Option<String> {
        (!self.writable).then(|| {
            format!(
                "{} is read-only in Settings ▸ Docker ▸ Engines (writable: false): nothing was changed.",
                self.name
            )
        })
    }

    /// What `write` asks first.
    pub fn gate(&self, write: Write) -> Gate {
        if let Some(why) = self.read_only_reason() {
            return Gate::Refused(why);
        }
        if !self.is_production() {
            return Gate::None;
        }
        match write {
            Write::Remove | Write::Down | Write::Prune | Write::Exec => {
                Gate::Typed(self.name.clone())
            }
            Write::Stop | Write::Restart | Write::Change => Gate::Plain,
            Write::Other => Gate::None,
        }
    }

    /// Why agents may not ask to change it: `docker.agentWrites` off, the
    /// engine read-only, or a remote or production engine without its entry's
    /// `agentWrites: true`. None when they may.
    pub fn agent_refusal(&self, agent_writes: bool) -> Option<String> {
        if !agent_writes {
            return Some(
                "Agents only read Docker here. The user can let agents act in Settings ▸ Docker."
                    .into(),
            );
        }
        if let Some(why) = self.read_only_reason() {
            return Some(why);
        }
        if self.class != EngineClass::Local && self.agent_writes_set != Some(true) {
            let kind = if self.is_production() { "production" } else { "remote" };
            return Some(format!(
                "Agents don't change the {kind} engine {}: nothing was changed. The user can allow it with agentWrites: true in its docker.engines entry.",
                self.name
            ));
        }
        None
    }

    /// What the engine's card shows; None for a local writable one.
    pub fn label(&self) -> Option<&'static str> {
        match (self.class, self.writable) {
            (EngineClass::Production, true) => Some("Production"),
            (EngineClass::Production, false) => Some("Production · Read-only"),
            (_, false) => Some("Read-only"),
            _ => None,
        }
    }
}
