//! What a repository's new worktrees begin with: files that git doesn't have, copied; a
//! command, typed before the agent starts; its ports. And two commands of the repository
//! for its menus. All of it is the person's own, in the support folder: a command that
//! came with the repository would be somebody else's, run on every computer that has it.

use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::file::Kept;
use crate::ports::{Ports, texts};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Setup {
    /// In the repository, as they were typed.
    pub copy: Vec<String>,
    /// Typed in the task's tab; its agent starts once it has ended well. Each of these is
    /// one line.
    pub command: String,
    /// What Run types in a new tab.
    pub run: String,
    /// What is typed before a worktree goes.
    pub archive: String,
    pub ports: Ports,
}

impl Setup {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    /// Why it can't be kept as it is.
    pub fn problem(&self) -> Option<String> {
        let lines = [("setup", &self.command), ("run", &self.run), ("archive", &self.archive)];
        let long = lines.into_iter().find(|(_, line)| has_lines(line));
        let long = long.map(|(name, _)| {
            format!("The {name} command is one line; join commands with && or ;.")
        });
        long.or_else(|| self.ports.problem())
    }

    fn read(found: &Value) -> Self {
        let text = |name: &str| found[name].as_str().unwrap_or_default().to_owned();
        Self {
            copy: texts(&found["copy"]),
            command: text("command"),
            run: text("run"),
            archive: text("archive"),
            ports: Ports::read(&found["ports"]),
        }
    }

    fn written(&self) -> Value {
        json!({
            "archive": self.archive,
            "command": self.command,
            "copy": self.copy,
            "ports": self.ports.written(),
            "run": self.run,
        })
    }
}

pub(crate) fn has_lines(text: &str) -> bool {
    text.contains(ends_line)
}

/// Whatever a terminal or a program may take for the end of a line.
pub(crate) fn ends_line(letter: char) -> bool {
    matches!(letter, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The paths in what somebody typed, with commas or lines between them, each once.
pub fn paths(typed: &str) -> Vec<String> {
    let mut paths: Vec<String> = Vec::new();
    for path in typed.split(|it| it == ',' || ends_line(it)).map(str::trim) {
        if !path.is_empty() && !paths.iter().any(|it| it == path) {
            paths.push(path.to_owned());
        }
    }
    paths
}

/// `Run “npm run dev”`, for a menu.
pub fn run_title(command: &str) -> String {
    let command = command.trim();
    let is_long = command.chars().count() > 40;
    let short: String = command.chars().take(39).collect();
    if is_long { format!("Run “{short}…”") } else { format!("Run “{command}”") }
}

/// The setup of each repository, in a file.
#[derive(Debug)]
pub struct Setups {
    file: Kept,
    all: Map<String, Value>,
}

impl Setups {
    pub fn open(file: impl Into<PathBuf>) -> Self {
        let (file, found) = Kept::open(file.into(), "setups", Value::is_object);
        let all = match found {
            Some(Value::Object(all)) => all,
            _ => Map::new(),
        };
        Self { file, all }
    }

    pub fn note(&self) -> Option<&str> {
        self.file.note()
    }

    pub fn of(&self, repository: &Path) -> Setup {
        self.all.get(&*repository.to_string_lossy()).map(Setup::read).unwrap_or_default()
    }

    /// What a newer version has besides stays.
    pub fn set(&mut self, repository: &Path, setup: &Setup) -> io::Result<()> {
        let name = repository.to_string_lossy().into_owned();
        let Value::Object(new) = setup.written() else { unreachable!("an object is written") };
        let mut there = match self.all.remove(&name) {
            Some(Value::Object(there)) => there,
            _ => Map::new(),
        };
        let is_more = there.keys().any(|part| !new.contains_key(part));
        if is_more || !setup.is_empty() {
            there.extend(new);
            self.all.insert(name, Value::Object(there));
        }
        self.file.write(&Value::Object(self.all.clone()))
    }
}
