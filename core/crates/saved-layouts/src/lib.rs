//! Saved layouts (Swift's `SavedLayout` and `SavedLayouts`): an island kept by
//! name — its tabs, each one's panes as they were split, every pane's folder
//! relative to the checkout it was saved from, its agent or startup command,
//! its Kubernetes pin by name — opened again in any checkout as a new island.
//! One file in the app's support folder, `layouts.json`, read and written as
//! the Swift app writes it; never in a repository. Beside them, what a
//! checkout is worked with — its pages, API environment, database, compose
//! project — kept by the checkout in `working-sets.json` ([`working_set`]).

pub mod working_set;

use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use overterm_platform::{Folder, Folders};
use serde_json::{Map, Value, json};

/// The agents a pane may have been saved with, by the names the file uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Agent {
    Claude,
    Codex,
    Opencode,
    Pi,
    Gemini,
}

impl Agent {
    pub const ALL: [Agent; 5] =
        [Agent::Claude, Agent::Codex, Agent::Opencode, Agent::Pi, Agent::Gemini];

    pub fn name(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
            Agent::Opencode => "opencode",
            Agent::Pi => "pi",
            Agent::Gemini => "gemini",
        }
    }

    pub fn from_name(name: &str) -> Option<Agent> {
        Self::ALL.into_iter().find(|it| it.name() == name)
    }
}

/// How an agent's pane was kept apart (Swift's `AgentIsolation`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Isolation {
    None,
    /// The agent CLI's own sandbox.
    Sandbox,
    /// A Linux container for the task's worktree.
    Container,
}

impl Isolation {
    pub const ALL: [Isolation; 3] = [Isolation::None, Isolation::Sandbox, Isolation::Container];

    pub fn name(self) -> &'static str {
        match self {
            Isolation::None => "none",
            Isolation::Sandbox => "sandbox",
            Isolation::Container => "container",
        }
    }

    pub fn from_name(name: &str) -> Option<Isolation> {
        Self::ALL.into_iter().find(|it| it.name() == name)
    }
}

/// One pane of a saved tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Leaf {
    /// Relative to the checkout ("" its root); a folder outside it absolute.
    pub folder: String,
    pub agent: Option<Agent>,
    /// Typed as the pane's shell starts; ignored for an agent's pane.
    pub command: Option<String>,
    /// The Kubernetes context it was pinned to, by name, and its namespace.
    pub kube_context: Option<String>,
    pub kube_namespace: Option<String>,
    /// Its agent's isolation; none in layouts saved before it.
    pub isolation: Option<Isolation>,
}

impl Leaf {
    /// A pane as the save sheet makes one: a blank command is none, and only
    /// an agent's pane has an isolation.
    pub fn new(
        folder: impl Into<String>,
        agent: Option<Agent>,
        command: Option<String>,
        kube_context: Option<String>,
        kube_namespace: Option<String>,
        isolation: Option<Isolation>,
    ) -> Leaf {
        Leaf {
            folder: folder.into(),
            agent,
            command: command.filter(|it| !it.trim().is_empty()),
            kube_context,
            kube_namespace,
            isolation: agent.and(isolation),
        }
    }

    /// A shell's pane at the checkout's root.
    pub fn root() -> Leaf {
        Leaf::new("", None, None, None, None, None)
    }
}

/// A tab's split tree.
#[derive(Clone, Debug, PartialEq)]
pub enum Pane {
    Pane(Leaf),
    /// `axis` as the file says it: `horizontal` or `vertical`.
    Split {
        axis: String,
        ratio: f64,
        first: Box<Pane>,
        second: Box<Pane>,
    },
}

impl Pane {
    /// Every pane, in reading order.
    pub fn leaves(&self) -> Vec<&Leaf> {
        match self {
            Pane::Pane(leaf) => vec![leaf],
            Pane::Split { first, second, .. } => {
                let mut leaves = first.leaves();
                leaves.extend(second.leaves());
                leaves
            }
        }
    }

    /// The same tree with each pane changed, with its place in reading order.
    pub fn map_leaves(&self, change: &mut impl FnMut(usize, &Leaf) -> Leaf) -> Pane {
        fn walk(
            pane: &Pane,
            index: &mut usize,
            change: &mut impl FnMut(usize, &Leaf) -> Leaf,
        ) -> Pane {
            match pane {
                Pane::Pane(leaf) => {
                    let changed = change(*index, leaf);
                    *index += 1;
                    Pane::Pane(changed)
                }
                Pane::Split { axis, ratio, first, second } => {
                    let first = walk(first, index, change);
                    let second = walk(second, index, change);
                    Pane::Split {
                        axis: axis.clone(),
                        ratio: *ratio,
                        first: Box::new(first),
                        second: Box::new(second),
                    }
                }
            }
        }
        walk(self, &mut 0, change)
    }

    /// Whether a split's panes are one above the other: an axis the file
    /// doesn't know is side by side.
    pub fn is_vertical(axis: &str) -> bool {
        axis == "vertical"
    }

    /// A split's share as it is opened again: within 0.05 and 0.95.
    pub fn opened_ratio(ratio: f64) -> f64 {
        ratio.clamp(0.05, 0.95)
    }
}

/// One saved tab.
#[derive(Clone, Debug, PartialEq)]
pub struct Tab {
    pub title: Option<String>,
    pub color: Option<String>,
    pub panes: Pane,
    /// Which pane, in reading order, has the keyboard.
    pub focused_pane: Option<i64>,
}

/// An island kept by name.
#[derive(Clone, Debug, PartialEq)]
pub struct SavedLayout {
    pub name: String,
    /// The island's colour, as a tab colour's name.
    pub color: Option<String>,
    pub tabs: Vec<Tab>,
}

impl SavedLayout {
    /// A layout's name trimmed; none when there is none.
    pub fn clean_name(name: &str) -> Option<&str> {
        let trimmed = name.trim();
        (!trimmed.is_empty()).then_some(trimmed)
    }

    /// The menu's and ⌘K's line: "3 tabs, 5 panes · 2 agents".
    pub fn summary(&self) -> String {
        let panes: usize = self.tabs.iter().map(|tab| tab.panes.leaves().len()).sum();
        let agents: usize = self
            .tabs
            .iter()
            .map(|tab| tab.panes.leaves().iter().filter(|leaf| leaf.agent.is_some()).count())
            .sum();
        let count = self.tabs.len();
        let mut first = format!("{count} tab{}", if count == 1 { "" } else { "s" });
        if panes > count {
            first += &format!(", {panes} panes");
        }
        let mut parts = vec![first];
        if agents > 0 {
            parts.push(format!("{agents} agent{}", if agents == 1 { "" } else { "s" }));
        }
        parts.join(" · ")
    }

    /// A pane's folder as saved: relative to `checkout` when inside it ("" its
    /// root), else absolute; no folder at all, the checkout's root.
    pub fn folder(path: Option<&str>, checkout: &str) -> String {
        let Some(path) = path.filter(|it| !it.is_empty()) else { return String::new() };
        let root = standardized(checkout);
        let standard = standardized(path);
        if standard == root {
            return String::new();
        }
        let prefix = if root.ends_with('/') { root } else { format!("{root}/") };
        match standard.strip_prefix(&prefix) {
            Some(inside) => inside.to_string(),
            None => standard,
        }
    }

    /// Where a saved folder is in `checkout`: an absolute one as it is, a
    /// relative one under the checkout — never above it — and the checkout's
    /// root for one that isn't there.
    pub fn resolve(folder: &str, checkout: &str, exists: impl Fn(&str) -> bool) -> String {
        let root = standardized(checkout);
        let candidate = if folder.starts_with('/') {
            standardized(folder)
        } else {
            if folder.split('/').any(|part| part == "..") {
                return root;
            }
            if folder.is_empty() { root.clone() } else { appending(&root, folder) }
        };
        if exists(&candidate) { candidate } else { root }
    }

    /// What a pane types as its shell starts: the agent's command, run; else its
    /// startup command on one line, run — or, on a production pin, typed and
    /// left for the person's Return.
    pub fn start_input(
        agent_command: Option<&str>,
        command: Option<&str>,
        hold_return: bool,
    ) -> Option<String> {
        if let Some(agent_command) = agent_command {
            return Some(format!("{agent_command}\n"));
        }
        let command = command.map(str::trim).filter(|it| !it.is_empty())?;
        let line = command.replace('\n', " ");
        Some(if hold_return { line } else { line + "\n" })
    }
}

/// `NSString.standardizingPath` as far as text goes: no empty or `.` parts,
/// `..` taken back in an absolute path, no slash at the end. The Swift one
/// also follows links for `..` and drops a `/private` that exists; nothing
/// here touches the disk.
fn standardized(path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if absolute => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    let joined = parts.join("/");
    if absolute { format!("/{joined}") } else { joined }
}

/// `NSString.appendingPathComponent`: one slash between, none doubled, none
/// at the end.
fn appending(root: &str, part: &str) -> String {
    let mut joined = format!("{}/{part}", root.trim_end_matches('/'));
    while joined.contains("//") {
        joined = joined.replace("//", "/");
    }
    if joined.len() > 1 && joined.ends_with('/') {
        joined.pop();
    }
    joined
}

// The file.

/// Where they are kept: `layouts.json` in the support folder.
pub fn file(folders: &Folders) -> PathBuf {
    folders.path(Folder::Support).join("layouts.json")
}

/// The layouts in `text`, as Swift's `JSONDecoder` reads them; why not.
pub fn decode(text: &str) -> Result<Vec<SavedLayout>, String> {
    let value: Value = serde_json::from_str(text).map_err(|error| error.to_string())?;
    let list = value.as_array().ok_or("not a list")?;
    list.iter().map(layout_from).collect()
}

fn field<'a>(object: &'a Map<String, Value>, key: &str) -> Option<&'a Value> {
    object.get(key).filter(|it| !it.is_null())
}

fn text_field(object: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match field(object, key) {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("{key}: not a string")),
    }
}

fn required_text(object: &Map<String, Value>, key: &str) -> Result<String, String> {
    text_field(object, key)?.ok_or_else(|| format!("{key}: missing"))
}

fn object(value: &Value) -> Result<&Map<String, Value>, String> {
    value.as_object().ok_or_else(|| "not an object".into())
}

fn layout_from(value: &Value) -> Result<SavedLayout, String> {
    let object = object(value)?;
    let tabs = field(object, "tabs").and_then(Value::as_array).ok_or("tabs: missing")?;
    Ok(SavedLayout {
        name: required_text(object, "name")?,
        color: text_field(object, "color")?,
        tabs: tabs.iter().map(tab_from).collect::<Result<_, _>>()?,
    })
}

fn tab_from(value: &Value) -> Result<Tab, String> {
    let object = object(value)?;
    let focused_pane = match field(object, "focusedPane") {
        None => None,
        Some(Value::Number(number)) => {
            Some(whole(number).ok_or("focusedPane: not a whole number")?)
        }
        Some(_) => return Err("focusedPane: not a number".into()),
    };
    Ok(Tab {
        title: text_field(object, "title")?,
        color: text_field(object, "color")?,
        panes: pane_from(field(object, "panes").ok_or("panes: missing")?)?,
        focused_pane,
    })
}

/// An integer as `JSONDecoder` takes one for an `Int`: written whole, or a
/// double with nothing after its point.
fn whole(number: &serde_json::Number) -> Option<i64> {
    number.as_i64().or_else(|| {
        number.as_f64().filter(|it| it.fract() == 0.0 && it.abs() < 9.2e18).map(|it| it as i64)
    })
}

fn pane_from(value: &Value) -> Result<Pane, String> {
    let object = object(value)?;
    if object.len() != 1 {
        return Err("a pane is one of pane or split".into());
    }
    if let Some(inner) = object.get("pane") {
        let inner = self::object(inner)?;
        return Ok(Pane::Pane(leaf_from(field(inner, "_0").ok_or("pane: missing")?)?));
    }
    if let Some(inner) = object.get("split") {
        let inner = self::object(inner)?;
        let ratio = field(inner, "ratio").and_then(Value::as_f64).ok_or("ratio: missing")?;
        return Ok(Pane::Split {
            axis: required_text(inner, "axis")?,
            ratio,
            first: Box::new(pane_from(field(inner, "first").ok_or("first: missing")?)?),
            second: Box::new(pane_from(field(inner, "second").ok_or("second: missing")?)?),
        });
    }
    Err("a pane is one of pane or split".into())
}

fn leaf_from(value: &Value) -> Result<Leaf, String> {
    let object = object(value)?;
    let agent = match text_field(object, "agent")? {
        None => None,
        Some(name) => Some(Agent::from_name(&name).ok_or("agent: unknown")?),
    };
    let isolation = match text_field(object, "isolation")? {
        None => None,
        Some(name) => Some(Isolation::from_name(&name).ok_or("isolation: unknown")?),
    };
    Ok(Leaf {
        folder: required_text(object, "folder")?,
        agent,
        command: text_field(object, "command")?,
        kube_context: text_field(object, "kubeContext")?,
        kube_namespace: text_field(object, "kubeNamespace")?,
        isolation,
    })
}

fn put(object: &mut Map<String, Value>, key: &str, value: Option<Value>) {
    if let Some(value) = value {
        object.insert(key.into(), value);
    }
}

fn leaf_json(leaf: &Leaf) -> Value {
    let mut object = Map::new();
    object.insert("folder".into(), json!(leaf.folder));
    put(&mut object, "agent", leaf.agent.map(|it| json!(it.name())));
    put(&mut object, "command", leaf.command.as_ref().map(|it| json!(it)));
    put(&mut object, "kubeContext", leaf.kube_context.as_ref().map(|it| json!(it)));
    put(&mut object, "kubeNamespace", leaf.kube_namespace.as_ref().map(|it| json!(it)));
    put(&mut object, "isolation", leaf.isolation.map(|it| json!(it.name())));
    Value::Object(object)
}

fn pane_json(pane: &Pane) -> Value {
    match pane {
        Pane::Pane(leaf) => json!({ "pane": { "_0": leaf_json(leaf) } }),
        Pane::Split { axis, ratio, first, second } => json!({
            "split": { "axis": axis, "ratio": ratio, "first": pane_json(first), "second": pane_json(second) }
        }),
    }
}

/// A layout as the file holds it.
pub fn layout_json(layout: &SavedLayout) -> Value {
    let tabs: Vec<Value> = layout
        .tabs
        .iter()
        .map(|tab| {
            let mut object = Map::new();
            object.insert("panes".into(), pane_json(&tab.panes));
            put(&mut object, "title", tab.title.as_ref().map(|it| json!(it)));
            put(&mut object, "color", tab.color.as_ref().map(|it| json!(it)));
            put(&mut object, "focusedPane", tab.focused_pane.map(|it| json!(it)));
            Value::Object(object)
        })
        .collect();
    let mut object = Map::new();
    object.insert("name".into(), json!(layout.name));
    put(&mut object, "color", layout.color.as_ref().map(|it| json!(it)));
    object.insert("tabs".into(), Value::Array(tabs));
    Value::Object(object)
}

fn by_name(a: &SavedLayout, b: &SavedLayout) -> Ordering {
    overterm_git::order::standard(&a.name, &b.name)
}

/// The file's text for `layouts`, ordered by name, as `JSONEncoder` writes it.
pub fn encode(layouts: &[SavedLayout]) -> String {
    let mut sorted = layouts.to_vec();
    sorted.sort_by(by_name);
    overterm_foundation::encoder_pretty(&Value::Array(sorted.iter().map(layout_json).collect()))
}

/// The layouts in the file, ordered by name: none when there is no file, and
/// none when it can't be read — that one is set aside, never written over.
pub fn load(file: &Path) -> Vec<SavedLayout> {
    let Ok(bytes) = fs::read(file) else { return Vec::new() };
    let decoded = std::str::from_utf8(&bytes).map_err(|error| error.to_string()).and_then(decode);
    match decoded {
        Ok(mut layouts) => {
            layouts.sort_by(by_name);
            layouts
        }
        Err(_) => {
            overterm_foundation::set_aside(file);
            Vec::new()
        }
    }
}

/// Kept under its name: one of that name already there is replaced.
pub fn save(layout: &SavedLayout, file: &Path) -> io::Result<()> {
    let mut layouts: Vec<SavedLayout> =
        load(file).into_iter().filter(|it| it.name != layout.name).collect();
    layouts.push(layout.clone());
    write(&layouts, file)
}

pub fn remove(name: &str, file: &Path) -> io::Result<()> {
    let layouts: Vec<SavedLayout> = load(file).into_iter().filter(|it| it.name != name).collect();
    write(&layouts, file)
}

/// Startup commands are the person's own lines: readable by them alone.
fn write(layouts: &[SavedLayout], file: &Path) -> io::Result<()> {
    overterm_foundation::write_whole(file, encode(layouts).as_bytes(), true)
}
