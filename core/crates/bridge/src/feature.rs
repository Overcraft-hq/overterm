//! What a feature gives agents, and all of them together.

use std::collections::HashSet;
use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::Value;

use crate::aliases;
use crate::tool::Tool;

/// Said to an agent in a container of a tool it isn't given.
fn not_in_containers(tool: &str) -> String {
    format!(
        "{tool} isn't available to an agent in a container: it gets Overterm's browser and API client tools only."
    )
}

type On = Box<dyn Fn() -> bool + Send + Sync>;
type Withheld = Box<dyn Fn(&str) -> bool + Send + Sync>;
type Says = Box<dyn Fn() -> String + Send + Sync>;
type Explains = Box<dyn Fn(&str) -> Option<String> + Send + Sync>;

/// A mark of the person's that a feature goes by.
struct Mark {
    setting: &'static str,
    is_read: On,
}

/// One feature's tools, with its switch.
pub struct Feature {
    title: &'static str,
    on: On,
    off: String,
    withheld: Withheld,
    /// What a pane reads that it is withheld from; else what anybody does while it is off.
    why_withheld: Option<String>,
    marks: Vec<Mark>,
    in_containers: bool,
    instructions: Says,
    also: &'static str,
    explains: Explains,
    tools: Vec<Tool>,
}

impl Feature {
    /// `title` is what the server's introduction calls it. `on` is its setting,
    /// asked at every list and call; it answers at once. A call that comes while
    /// it is off reads `off`.
    pub fn new(
        title: &'static str,
        on: impl Fn() -> bool + Send + Sync + 'static,
        off: impl Into<String>,
    ) -> Self {
        Self {
            title,
            on: Box::new(on),
            off: off.into(),
            withheld: Box::new(|_| false),
            why_withheld: None,
            marks: Vec::new(),
            in_containers: false,
            instructions: Box::new(String::new),
            also: "",
            explains: Box::new(|_| None),
            tools: Vec::new(),
        }
    }

    /// What an agent is told about its tools when it connects.
    #[must_use]
    pub fn instructions(self, says: impl Into<String>) -> Self {
        let says = says.into();
        self.instructions_now(move || says.clone())
    }

    /// The same where it depends on what is set now.
    #[must_use]
    pub fn instructions_now(self, says: impl Fn() -> String + Send + Sync + 'static) -> Self {
        Self { instructions: Box::new(says), ..self }
    }

    /// A sentence for the server's introduction, where its tools' names don't
    /// say whose they are.
    #[must_use]
    pub fn introduced(self, also: &'static str) -> Self {
        Self { also, ..self }
    }

    /// An agent in a container gets it too. Without this it doesn't: a container
    /// is there to keep the agent from what most features reach.
    #[must_use]
    pub fn in_containers(self) -> Self {
        Self { in_containers: true, ..self }
    }

    /// The panes whose agent is given none of it, whatever its switch says.
    #[must_use]
    pub fn withheld_from(self, pane: impl Fn(&str) -> bool + Send + Sync + 'static) -> Self {
        Self { withheld: Box::new(pane), ..self }
    }

    /// What such a pane's agent reads that calls one all the same.
    #[must_use]
    pub fn withheld_because(self, why: impl Into<String>) -> Self {
        Self { why_withheld: Some(why.into()), ..self }
    }

    /// What keeps its tools from doing harm is a mark that the person makes, in
    /// `setting`: which of his things are production. While `is_read` says that the
    /// app doesn't know the marks, since it doesn't read them yet or couldn't,
    /// nothing would be marked and everything allowed. So the feature is off then,
    /// whatever its switch says, and an agent reads why.
    #[must_use]
    pub fn guarded_by(
        mut self,
        setting: &'static str,
        is_read: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Self {
        self.marks.push(Mark { setting, is_read: Box::new(is_read) });
        self
    }

    /// What is said of a name that nobody has, where an agent may guess one.
    #[must_use]
    pub fn explains(self, name: impl Fn(&str) -> Option<String> + Send + Sync + 'static) -> Self {
        Self { explains: Box::new(name), ..self }
    }

    #[must_use]
    pub fn tool(mut self, tool: Tool) -> Self {
        self.tools.push(tool);
        self
    }

    pub fn tools(&self) -> &[Tool] {
        &self.tools
    }

    /// The setting whose marks the app doesn't know.
    fn unread(&self) -> Option<&'static str> {
        self.marks.iter().find(|mark| !(mark.is_read)()).map(|mark| mark.setting)
    }

    fn is_on(&self) -> bool {
        (self.on)() && self.unread().is_none()
    }

    fn is_for(&self, whom: Whom<'_>) -> bool {
        self.is_on() && !(self.withheld)(whom.pane) && (self.in_containers || !whom.in_container)
    }

    /// What an agent reads that calls it in vain.
    fn why_off(&self, whom: Whom<'_>) -> String {
        if let Some(why) = self.why_withheld.as_ref().filter(|_| self.is_on())
            && (self.withheld)(whom.pane)
        {
            return why.clone();
        }
        match self.unread() {
            Some(setting) if (self.on)() => format!(
                "{} is off for agents: Overterm doesn't know what the person marked as production ({setting}), so no agent gets near it.",
                self.title
            ),
            _ => self.off.clone(),
        }
    }
}

impl fmt::Debug for Feature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Feature").field("title", &self.title).field("tools", &self.tools).finish()
    }
}

/// The agent that a list or a call is for.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Whom<'a> {
    pub(crate) pane: &'a str,
    pub(crate) in_container: bool,
}

/// A tool that can't be given to agents. It is the feature's code that is wrong.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RegistryError {
    pub tool: String,
    pub why: &'static str,
}

impl fmt::Display for RegistryError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "the agents' tool “{}” can't be registered: {}", self.tool, self.why)
    }
}

impl std::error::Error for RegistryError {}

/// What a name is, for one agent.
pub(crate) enum Found<'a> {
    Tool(&'a Tool),
    /// It has the name and isn't for this agent now, or something can be said of
    /// the name: what the agent reads.
    Says(String),
    Nothing,
}

/// Whose tools reach what the person may have marked as production, by how their
/// names begin, and the setting that holds the marks. Such a feature says that it goes
/// by them ([`Feature::guarded_by`]), or it is no feature.
const GUARDED: [(&str, &str); 2] = [("tf_", "terraform.roots"), ("k8s_", "kubernetes.contexts")];

/// Every feature's tools, in the order they were given.
#[derive(Debug)]
pub(crate) struct Registry(Vec<Feature>);

impl Registry {
    pub(crate) fn new(features: Vec<Feature>) -> Result<Self, RegistryError> {
        let mut names = HashSet::new();
        for tool in features.iter().flat_map(|feature| &feature.tools) {
            let twice = (!names.insert(tool.name)).then_some("another tool has its name");
            if let Some(why) = twice.or_else(|| tool.problem()) {
                return Err(RegistryError { tool: tool.name.to_owned(), why });
            }
        }
        for feature in &features {
            let is_bare = |tool: &&Tool| {
                GUARDED.iter().any(|(start, setting)| {
                    let has_it = || feature.marks.iter().any(|mark| mark.setting == *setting);
                    tool.name.starts_with(start) && !has_it()
                })
            };
            if let Some(tool) = feature.tools.iter().find(is_bare) {
                let why = "it doesn't say that it goes by the person's marks";
                return Err(RegistryError { tool: tool.name.to_owned(), why });
            }
        }
        Ok(Self(features))
    }

    pub(crate) fn is_any_on(&self) -> bool {
        self.0.iter().any(Feature::is_on)
    }

    fn given<'a>(&'a self, whom: Whom<'a>) -> impl Iterator<Item = &'a Feature> {
        self.0.iter().filter(move |feature| feature.is_for(whom))
    }

    /// What `tools/list` gives this agent now.
    pub(crate) fn list(&self, whom: Whom<'_>) -> Vec<Value> {
        let tools = self.given(whom).flat_map(|feature| &feature.tools);
        let shown = |tool: &&Tool| tool.when.as_ref().is_none_or(|(when, _)| when());
        tools.filter(shown).map(Tool::described).collect()
    }

    pub(crate) fn find(&self, name: &str, whom: Whom<'_>) -> Found<'_> {
        for feature in &self.0 {
            let Some(tool) = feature.tools.iter().find(|tool| tool.name == name) else { continue };
            if whom.in_container && !feature.in_containers {
                return Found::Says(not_in_containers(name));
            }
            if !feature.is_for(whom) {
                return Found::Says(feature.why_off(whom));
            }
            return match &tool.when {
                Some((when, otherwise)) if !when() => Found::Says(otherwise.clone()),
                _ => Found::Tool(tool),
            };
        }
        match self.0.iter().find_map(|feature| (feature.explains)(name)) {
            Some(says) => Found::Says(says),
            None => Found::Nothing,
        }
    }

    /// What the server says of itself to this agent.
    pub(crate) fn instructions(&self, whom: Whom<'_>) -> String {
        let mut titles: Vec<&str> = Vec::new();
        for feature in self.given(whom) {
            if !titles.contains(&feature.title) {
                titles.push(feature.title);
            }
        }
        if titles.is_empty() {
            return String::new();
        }
        let mut parts = vec![format!(
            "This server is Overterm, the terminal you run in — named overterm-browser for history, it carries every tool Overterm gives agents, for this pane: {}.",
            titles.join(", ")
        )];
        parts.extend(self.given(whom).map(|feature| feature.also.to_owned()));
        parts.extend(self.given(whom).map(|feature| (feature.instructions)()));
        parts.push(aliases::SAID.to_owned());
        parts.retain(|part| !part.is_empty());
        parts.join(" ")
    }
}

/// Which list it is: two that are alike have the same.
pub(crate) fn fingerprint(tools: &[Value]) -> u64 {
    let mut hasher = DefaultHasher::new();
    for tool in tools {
        tool.to_string().hash(&mut hasher);
    }
    hasher.finish()
}
