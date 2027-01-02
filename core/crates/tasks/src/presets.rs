//! A kind of task under a name: what New Task's sheet is filled with, so that it isn't
//! typed again. The person's own, for each repository, as its setup is.

use std::io;
use std::path::{Path, PathBuf};

use overterm_activity::agent::Agent;
use serde_json::{Map, Value, json};

use crate::file::Kept;
use crate::ports::texts;
use crate::setup::{ends_line, has_lines};

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Preset {
    pub name: String,
    /// What the branch begins at. Empty: what the sheet has by itself.
    pub base: String,
    /// None: a shell alone.
    pub agent: Option<Agent>,
    /// After those that the agent has in the settings.
    pub arguments: String,
    pub copy: Vec<String>,
    /// Typed before the agent starts.
    pub command: String,
    pub starts_stack: bool,
    /// None: the person's current one.
    pub kube_context: Option<String>,
    /// What the agent is asked, with places for the branch and the base.
    pub text: String,
    /// A saved layout, opened beside the task's tab.
    pub layout: Option<String>,
    /// Whether the agent runs in its own sandbox. None: it says nothing of that, as one that
    /// the shipped app wrote, or it is another way.
    pub is_isolated: Option<bool>,
    /// The agent runs in a container, with this network. Empty: the one in the settings.
    pub container: Option<String>,
    rest: Map<String, Value>,
}

/// What a sheet can offer where it is opened.
#[derive(Debug, Clone, Copy, Default)]
pub struct Offered<'a> {
    pub base: &'a str,
    pub has_compose_file: bool,
    /// None: they aren't read yet, and the preset's is taken once they are.
    pub contexts: Option<&'a [String]>,
    pub layouts: &'a [String],
}

impl Preset {
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), ..Self::default() }
    }

    /// Why it can't be called so. One of the same name is replaced.
    pub fn name_problem(name: &str) -> Option<&'static str> {
        let name = name.trim();
        if name.is_empty() {
            Some("A preset needs a name.")
        } else if name.chars().count() > 60 {
            Some("A preset’s name is at most 60 characters.")
        } else if has_lines(name) {
            Some("A preset’s name is one line.")
        } else {
            None
        }
    }

    /// The preset as the sheet can have it here, and what of it isn't, for the person.
    pub fn on(&self, sheet: Offered<'_>) -> (Self, Vec<String>) {
        let (mut it, mut notes) = (self.clone(), Vec::new());
        if it.base.is_empty() {
            sheet.base.clone_into(&mut it.base);
        }
        let is_offered = |all: &[String], one: &String| all.contains(one);
        if let Some(context) = &self.kube_context
            && !sheet.contexts.is_some_and(|all| is_offered(all, context))
        {
            it.kube_context = None;
            if sheet.contexts.is_some() {
                notes.push(format!(
                    "Its Kubernetes context “{context}” isn’t offered here: your current context \
                     is used."
                ));
            }
        }
        if let Some(layout) = &self.layout
            && !is_offered(sheet.layouts, layout)
        {
            it.layout = None;
            notes.push(format!("Its layout “{layout}” is no longer saved."));
        }
        if it.starts_stack && !sheet.has_compose_file {
            it.starts_stack = false;
            let note = "It starts a compose stack, and this repository has no compose file.";
            notes.push(note.to_owned());
        }
        (it, notes)
    }

    /// What this version has no way for yet, for the person who picks it. It stays in the
    /// preset, whatever else of it is saved again.
    pub fn not_here(&self) -> Vec<String> {
        let mut notes = Vec::new();
        if let Some(agent) = self.rest.get("agent").and_then(Value::as_str) {
            notes.push(format!("Its agent “{agent}” isn’t known here: only a shell is started."));
        }
        if let Some(way) = self.rest.get(ISOLATION).and_then(Value::as_str)
            && self.is_isolated.is_none()
            && self.container.is_none()
        {
            notes.push(format!(
                "It isolates its agent by “{way}”, which isn’t there here: nothing isolates it \
                 unless you choose so."
            ));
        }
        if self.starts_stack {
            notes.push("Its compose stack isn’t started here yet.".to_owned());
        }
        if let Some(layout) = &self.layout {
            notes.push(format!("Its layout “{layout}” isn’t opened here yet."));
        }
        notes
    }

    /// This one as the fields say it now, and all that they have no place for as `before`
    /// has it.
    #[must_use]
    pub fn over(self, before: &Self) -> Self {
        let mut rest = before.rest.clone();
        if self.container.is_some() {
            rest.remove(ISOLATION);
        }
        // An agent was chosen in place of one that isn't known.
        if self.agent.is_some() {
            rest.remove("agent");
        }
        Self {
            starts_stack: before.starts_stack,
            kube_context: before.kube_context.clone(),
            layout: before.layout.clone(),
            rest,
            ..self
        }
    }

    /// What it starts, in short.
    pub fn summary(&self) -> String {
        let mut parts = vec![self.agent.map_or("Shell only", Agent::name).to_owned()];
        if !self.base.is_empty() {
            parts.push(format!("from {}", self.base));
        }
        if !self.command.is_empty() {
            parts.push(format!("runs {}", self.command));
        }
        if self.starts_stack {
            parts.push("compose".to_owned());
        }
        parts.extend(self.kube_context.iter().map(|context| format!("⎈ {context}")));
        parts.extend(self.layout.clone());
        parts.join(" · ")
    }

    fn read(found: &Value) -> Option<Self> {
        let text = |name: &str| found[name].as_str().map(str::to_owned);
        let agent =
            Agent::ALL.into_iter().find(|agent| Some(agent.command()) == found["agent"].as_str());
        let mut rest = found.as_object()?.clone();
        let is_isolated = match found[ISOLATION].as_str() {
            Some("sandbox") => Some(true),
            Some("none") => Some(false),
            _ => None,
        };
        let container = found[ISOLATION].as_str().and_then(|it| {
            let (way, network) = it.split_once(':').unwrap_or((it, ""));
            (way == CONTAINER).then(|| network.to_owned())
        });
        // An agent that this version doesn't know is a shell here, and stays what it is; so
        // does a way to isolate one.
        let is_known = |name: &str| {
            NAMES.contains(&name)
                || name == "agent" && agent.is_some()
                || name == ISOLATION && (is_isolated.is_some() || container.is_some())
        };
        rest.retain(|name, value| !is_known(name) && !value.is_null());
        Some(Self {
            name: text("name")?,
            base: text("base").unwrap_or_default(),
            agent,
            arguments: text("arguments").unwrap_or_default(),
            copy: texts(&found["copy"]),
            command: text("setupCommand").unwrap_or_default(),
            starts_stack: found["startStack"].as_bool().unwrap_or_default(),
            kube_context: text("kubeContext"),
            text: text("task").unwrap_or_default(),
            layout: text("layout"),
            is_isolated,
            container,
            rest,
        })
    }

    fn written(&self) -> Value {
        let mut all = self.rest.clone();
        let isolation = match &self.container {
            Some(network) if network.is_empty() => Some(CONTAINER.to_owned()),
            Some(network) => Some(format!("{CONTAINER}:{network}")),
            None => self.is_isolated.map(|it| if it { "sandbox" } else { "none" }.to_owned()),
        };
        let known = json!({
            "agent": self.agent.map(Agent::command),
            "arguments": self.arguments,
            "base": self.base,
            "copy": self.copy,
            "isolation": isolation,
            "kubeContext": self.kube_context,
            "layout": self.layout,
            "name": self.name,
            "setupCommand": self.command,
            "startStack": self.starts_stack,
            "task": self.text,
        });
        let known = known.as_object().cloned().unwrap_or_default();
        all.extend(known.into_iter().filter(|(_, value)| !value.is_null()));
        Value::Object(all)
    }
}

/// By the names that saved layouts have for it. The shipped app doesn't read it.
const ISOLATION: &str = "isolation";
/// Before its network, as a session's file has it: `container:allowed`.
const CONTAINER: &str = "container";

const NAMES: [&str; 9] = [
    "arguments",
    "base",
    "copy",
    "kubeContext",
    "layout",
    "name",
    "setupCommand",
    "startStack",
    "task",
];

/// `{{branch}}` and `{{base}}` in what the agent is asked. Nothing else is filled in, nor what
/// they bring.
pub fn filled(text: &str, branch: &str, base: &str) -> String {
    let mut filled = String::new();
    let mut rest = text;
    while let Some(at) = rest.find("{{") {
        filled.push_str(&rest[..at]);
        rest = &rest[at..];
        let place = [("{{branch}}", branch), ("{{base}}", base)];
        let place = place.into_iter().find(|(name, _)| rest.starts_with(name));
        let (name, value) = place.unwrap_or(("{", "{"));
        filled.push_str(value);
        rest = &rest[name.len()..];
    }
    filled + rest
}

/// What was typed as arguments, over however many lines, as one.
pub fn arguments_line(typed: &str) -> String {
    let lines = typed.split(ends_line).map(str::trim).filter(|line| !line.is_empty());
    lines.collect::<Vec<_>>().join(" ")
}

/// The presets of each repository, in a file.
#[derive(Debug)]
pub struct Presets {
    file: Kept,
    all: Map<String, Value>,
}

impl Presets {
    pub fn open(file: impl Into<PathBuf>) -> Self {
        let (file, found) = Kept::open(file.into(), "presets", Value::is_object);
        let all = match found {
            Some(Value::Object(all)) => all,
            _ => Map::new(),
        };
        Self { file, all }
    }

    pub fn note(&self) -> Option<&str> {
        self.file.note()
    }

    /// In no order: how names are sorted is the person's language's.
    pub fn of(&self, repository: &Path) -> Vec<Preset> {
        self.list(repository).iter().filter_map(Preset::read).collect()
    }

    /// Under its name, in the place of one that has it already.
    pub fn save(&mut self, repository: &Path, preset: &Preset) -> io::Result<()> {
        let mut preset = preset.clone();
        preset.name = preset.name.trim().to_owned();
        if let Some(problem) = Preset::name_problem(&preset.name) {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, problem));
        }
        self.change(repository, &preset.name, Some(preset.written()))
    }

    pub fn remove(&mut self, repository: &Path, name: &str) -> io::Result<()> {
        self.change(repository, name, None)
    }

    fn change(&mut self, repository: &Path, name: &str, new: Option<Value>) -> io::Result<()> {
        let mut list = self.list(repository).to_vec();
        list.retain(|it| it["name"] != name);
        list.extend(new);
        let repository = repository.to_string_lossy().into_owned();
        if list.is_empty() {
            self.all.remove(&repository);
        } else {
            self.all.insert(repository, Value::Array(list));
        }
        self.file.write(&Value::Object(self.all.clone()))
    }

    fn list(&self, repository: &Path) -> &[Value] {
        let found = self.all.get(&*repository.to_string_lossy());
        found.and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default()
    }
}
