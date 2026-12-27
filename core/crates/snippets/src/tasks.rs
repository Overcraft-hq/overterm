//! A repository's own entry points, as Run… on a file offers them (Swift's
//! `RepoTask`, `RepoTasks`, `MakefileTargets`, `PackageScripts`,
//! `JustRecipes`): a Makefile's targets, package.json's scripts, a justfile's
//! recipes. Read from the checkout's files only — nothing is run to list
//! them (no `make -p`, no `just --list`), and an `include` or a `mod` is
//! never followed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read as _;
use std::path::Path;

use overterm_command_line::quote::quoted_path;
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::files::open_no_follow;
use crate::is_space;

/// What runs a task.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Tool {
    Make,
    Npm,
    Pnpm,
    Yarn,
    Bun,
    Just,
}

impl Tool {
    pub const ALL: [Tool; 6] =
        [Tool::Make, Tool::Npm, Tool::Pnpm, Tool::Yarn, Tool::Bun, Tool::Just];

    /// Its command's name, as Swift's raw value.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Make => "make",
            Tool::Npm => "npm",
            Tool::Pnpm => "pnpm",
            Tool::Yarn => "yarn",
            Tool::Bun => "bun",
            Tool::Just => "just",
        }
    }

    pub fn from_name(name: &str) -> Option<Tool> {
        Tool::ALL.into_iter().find(|it| it.name() == name)
    }

    /// The file it was read from, as the sheet names its group.
    pub fn label(self) -> String {
        match self {
            Tool::Make => "Makefile".into(),
            Tool::Just => "justfile".into(),
            tool => format!("package.json ({})", tool.name()),
        }
    }
}

/// One entry point.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct RepoTask {
    pub tool: Tool,
    pub name: String,
    /// What the list says beside it: a script's body, a recipe's parameters,
    /// a target's `##` comment; none when there is nothing.
    pub detail: Option<String>,
}

impl RepoTask {
    pub fn new(tool: Tool, name: impl Into<String>, detail: Option<String>) -> RepoTask {
        RepoTask { tool, name: name.into(), detail }
    }

    /// The line typed for it, relative to the checkout: the name quoted for
    /// the shell where it needs to be.
    pub fn command(&self) -> String {
        let word = quoted_path(&self.name);
        match self.tool {
            Tool::Make => format!("make {word}"),
            Tool::Just => format!("just {word}"),
            tool => format!("{} run {word}", tool.name()),
        }
    }
}

/// A file larger than this is not read: no build file is this big, and a
/// generated one would only fill the list.
pub const MAX_BYTES: u64 = 512 * 1024;

/// GNU make's order: the first of these that is there.
pub const MAKEFILE_NAMES: [&str; 3] = ["GNUmakefile", "makefile", "Makefile"];
pub const JUSTFILE_NAMES: [&str; 4] = ["justfile", "Justfile", ".justfile", "JUSTFILE"];

/// Everything the checkout at `root` declares, in the order Make,
/// package.json, just. Reads at most three files of [`MAX_BYTES`] each.
pub fn read(root: &Path) -> Vec<RepoTask> {
    let mut tasks = Vec::new();
    if let Some(text) = first_text(&MAKEFILE_NAMES, root) {
        tasks.extend(
            make_targets(&text)
                .into_iter()
                .map(|it| RepoTask::new(Tool::Make, it.name, it.comment)),
        );
    }
    if let Some(bytes) = contents(&root.join("package.json")) {
        let names: BTreeSet<String> = fs::read_dir(root)
            .map(|it| {
                it.flatten().map(|it| it.file_name().to_string_lossy().into_owned()).collect()
            })
            .unwrap_or_default();
        let tool = package_runner(&names, Some(&bytes));
        tasks.extend(
            package_scripts(&bytes)
                .into_iter()
                .map(|(name, body)| RepoTask::new(tool, name, Some(body))),
        );
    }
    if let Some(text) = first_text(&JUSTFILE_NAMES, root) {
        tasks.extend(just_recipes(&text).into_iter().map(|it| {
            let parts = [it.parameters.join(" "), it.comment.unwrap_or_default()];
            let detail: Vec<&str> =
                parts.iter().map(String::as_str).filter(|it| !it.is_empty()).collect();
            let detail = detail.join(" — ");
            RepoTask::new(Tool::Just, it.name, (!detail.is_empty()).then_some(detail))
        }));
    }
    tasks
}

fn first_text(names: &[&str], root: &Path) -> Option<String> {
    names
        .iter()
        .find_map(|name| contents(&root.join(name)))
        .map(|bytes| String::from_utf8_lossy(&bytes).into_owned())
}

/// A plain file's bytes; none when it isn't one or is over [`MAX_BYTES`].
/// Opened without following a link at its last name: a link out of the
/// checkout is not read.
pub fn contents(path: &Path) -> Option<Vec<u8>> {
    let file = open_no_follow(path).ok()?;
    let facts = file.metadata().ok()?;
    if !facts.is_file() || facts.len() > MAX_BYTES {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(MAX_BYTES).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

fn trimmed(text: &str) -> &str {
    text.trim_matches(is_space)
}

fn words(text: &str) -> Vec<&str> {
    text.split(char::is_whitespace).filter(|it| !it.is_empty()).collect()
}

// MARK: Makefile

/// A Makefile's target a person would run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub name: String,
    /// The rule line's trailing `## …`, the self-documenting Makefile's.
    pub comment: Option<String>,
    pub phony: bool,
}

const DIRECTIVES: [&str; 15] = [
    "include", "-include", "sinclude", "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif",
    "export", "unexport", "override", "vpath", "undefine", "private",
];

/// A Makefile's targets, read from the text alone. Left out: special targets
/// (any name starting with a dot), pattern rules (`%`), names made of a
/// variable (`$(BIN)`, which only make can expand), files in folders, and a
/// dotted file name unless `.PHONY` says it is no file. Variable
/// assignments, target-specific ones, `define` blocks, conditionals and
/// `include` lines are skipped; an included file is never read.
pub fn make_targets(text: &str) -> Vec<Target> {
    let mut rules: Vec<(String, Option<String>)> = Vec::new();
    let mut phony: BTreeSet<String> = BTreeSet::new();
    let mut in_define = 0usize;
    for line in logical_lines(text) {
        // A recipe line (or one of a `define`): never a rule.
        if line.starts_with('\t') {
            continue;
        }
        let trimmed = trimmed(&line);
        let first_word = trimmed.split(char::is_whitespace).next().unwrap_or("");
        if in_define > 0 {
            if first_word == "endef" {
                in_define -= 1;
            } else if is_define(trimmed) {
                in_define += 1;
            }
            continue;
        }
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if is_define(trimmed) {
            in_define += 1;
            continue;
        }
        if DIRECTIVES.contains(&first_word) {
            continue;
        }
        let (code, comment) = split_comment(trimmed);
        let Some(colon) = rule_colon(code) else { continue };
        let head = &code[..colon];
        // `NAME = value` / `NAME ?= value`: an assignment, its `=` before any colon.
        if head.contains('=') {
            continue;
        }
        let mut rest = &code[colon + 1..];
        if let Some(after) = rest.strip_prefix(':') {
            rest = after;
        }
        // `:=`, `::=`: an assignment; `target: VAR = x`: a target-specific variable.
        if rest.starts_with('=')
            || rest.contains('=')
                && !rest.contains(';')
                && !rest.contains('$')
                && is_target_variable(rest)
        {
            continue;
        }
        let names = words(head);
        if names.contains(&".PHONY") {
            phony.extend(words(rest).into_iter().map(str::to_string));
            continue;
        }
        let doc = comment
            .and_then(|it| it.strip_prefix("##"))
            .map(self::trimmed)
            .filter(|it| !it.is_empty())
            .map(str::to_string);
        for name in names {
            if !rules.iter().any(|(known, _)| known == name) {
                rules.push((name.to_string(), doc.clone()));
            }
        }
    }
    rules
        .into_iter()
        .filter_map(|(name, comment)| {
            let is_phony = phony.contains(&name);
            runnable(&name, is_phony).then_some(Target { name, comment, phony: is_phony })
        })
        .collect()
}

fn runnable(name: &str, phony: bool) -> bool {
    if name.starts_with('.') || name.contains(['%', '$', '/', '=', '(', ')']) {
        return false;
    }
    // `index.html`, `main.o`: a file the rule makes, unless declared phony.
    !(name.contains('.') && !phony)
}

fn is_define(line: &str) -> bool {
    let words = words(line);
    match words.first() {
        Some(&"define") => true,
        // `override define`, `export define`.
        Some(&("override" | "export")) => words.get(1) == Some(&"define"),
        _ => false,
    }
}

/// `target: VAR = value` (a target-specific variable): the first word after
/// the colon followed by an assignment operator.
fn is_target_variable(rest: &str) -> bool {
    let trimmed = rest.trim_start_matches(char::is_whitespace);
    let Some(equal) = trimmed.find('=') else { return false };
    let mut before = &trimmed[..equal];
    if let Some(last) = before.chars().last()
        && "?+:!".contains(last)
    {
        before = &before[..before.len() - last.len_utf8()];
    }
    let words = words(before);
    words.len() == 1 || words.len() == 2 && ["export", "override", "private"].contains(&words[0])
}

/// The colon that ends a rule's targets: the first outside `$(…)`/`${…}`.
fn rule_colon(code: &str) -> Option<usize> {
    let mut depth = 0usize;
    for (at, c) in code.char_indices() {
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' => depth = depth.saturating_sub(1),
            ':' if depth == 0 => return Some(at),
            _ => {}
        }
    }
    None
}

/// The line without its comment (a `#` not escaped by a backslash), and the comment.
fn split_comment(line: &str) -> (&str, Option<&str>) {
    let mut previous = None;
    for (at, c) in line.char_indices() {
        if c == '#' && previous != Some('\\') {
            return (&line[..at], Some(&line[at..]));
        }
        previous = Some(c);
    }
    (line, None)
}

/// Lines with their backslash continuations joined, as make reads them.
fn logical_lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut pending: Option<String> = None;
    for raw in text.split('\n') {
        let mut line = raw.strip_suffix('\r').unwrap_or(raw);
        let continued = line.ends_with('\\') && !line.ends_with("\\\\");
        if continued {
            line = &line[..line.len() - 1];
        }
        pending = Some(match pending {
            Some(start) => format!("{start} {}", trimmed(line)),
            None => line.to_string(),
        });
        if !continued && let Some(whole) = pending.take() {
            lines.push(whole);
        }
    }
    lines.extend(pending);
    lines
}

// MARK: package.json

/// package.json's scripts by name, sorted; a `preX`/`postX` hook of a script
/// `X` left out — it runs with `X`. Nothing when the file doesn't decode.
pub fn package_scripts(bytes: &[u8]) -> Vec<(String, String)> {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(bytes) else { return vec![] };
    let Some(Value::Object(scripts)) = object.get("scripts") else { return vec![] };
    let all: BTreeMap<&str, &str> =
        scripts.iter().filter_map(|(name, it)| Some((name.as_str(), it.as_str()?))).collect();
    let is_hook = |name: &str| {
        ["pre", "post"]
            .iter()
            .any(|prefix| name.strip_prefix(prefix).is_some_and(|it| all.contains_key(it)))
    };
    all.iter()
        .filter(|(name, _)| !name.is_empty() && !is_hook(name))
        .map(|(name, body)| (name.to_string(), body.to_string()))
        .collect()
}

/// Which package manager runs them: by the lockfile beside package.json —
/// pnpm's, yarn's, bun's, npm's — else its `packageManager` field, else npm.
pub fn package_runner(files: &BTreeSet<String>, package_json: Option<&[u8]>) -> Tool {
    let has = |name: &str| files.contains(name);
    if has("pnpm-lock.yaml") {
        return Tool::Pnpm;
    }
    if has("yarn.lock") {
        return Tool::Yarn;
    }
    if has("bun.lockb") || has("bun.lock") {
        return Tool::Bun;
    }
    if has("package-lock.json") || has("npm-shrinkwrap.json") {
        return Tool::Npm;
    }
    let manager = package_json
        .and_then(|it| serde_json::from_slice::<Value>(it).ok())
        .and_then(|it| it.get("packageManager")?.as_str().map(str::to_string));
    if let Some(manager) = manager {
        let name = manager.split('@').next().unwrap_or("");
        if let Some(tool) =
            Tool::from_name(name).filter(|it| !matches!(it, Tool::Make | Tool::Just))
        {
            return tool;
        }
    }
    Tool::Npm
}

// MARK: justfile

/// A justfile's public recipe.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recipe {
    pub name: String,
    /// As written: `env`, `target='debug'`, `+files`, `*args`.
    pub parameters: Vec<String>,
    /// The `#` comment right above it, its doc comment.
    pub comment: Option<String>,
}

/// A justfile's public recipes, read from the text alone. Private ones — a
/// name starting with `_`, or marked `[private]` — are left out, as `just
/// --list` leaves them; `import` and `mod` are never followed.
pub fn just_recipes(text: &str) -> Vec<Recipe> {
    let mut recipes: Vec<Recipe> = Vec::new();
    let mut private_next = false;
    let mut comment: Option<String> = None;
    for raw in text.split('\n') {
        let line = raw.strip_suffix('\r').unwrap_or(raw);
        // A recipe's body, indented.
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let trimmed = trimmed(line);
        if trimmed.is_empty() {
            comment = None;
            private_next = false;
            continue;
        }
        if let Some(after) = trimmed.strip_prefix('#') {
            comment = (!trimmed.starts_with("#!")).then(|| self::trimmed(after).to_string());
            continue;
        }
        if trimmed.starts_with('[') {
            if attributes(trimmed).iter().any(|it| it == "private") {
                private_next = true;
            }
            continue;
        }
        let doc = comment.take().filter(|it| !it.is_empty());
        let private = std::mem::take(&mut private_next);
        let Some((name, parameters)) = recipe(trimmed) else { continue };
        if private || name.starts_with('_') || recipes.iter().any(|it| it.name == name) {
            continue;
        }
        recipes.push(Recipe { name, parameters, comment: doc });
    }
    recipes
}

/// `[private]`, `[group('x'), private]`: the attributes' names.
fn attributes(line: &str) -> Vec<String> {
    line.trim_matches(['[', ']', ' '])
        .split(',')
        .map(|it| {
            let it = trimmed(it);
            let end = it.find(['(', ':']).unwrap_or(it.len());
            trimmed(&it[..end]).to_string()
        })
        .collect()
}

const KEYWORDS: [&str; 6] = ["set", "alias", "export", "import", "mod", "unexport"];

/// `[@]name params… : deps`, or none for anything else (an assignment
/// `name := value`, a setting, an alias).
fn recipe(line: &str) -> Option<(String, Vec<String>)> {
    let rest = line.strip_prefix('@').unwrap_or(line);
    let name_length: usize = rest
        .graphemes(true)
        .take_while(|it| {
            it.chars()
                .next()
                .is_some_and(|c| c.is_alphabetic() || c.is_numeric() || c == '_' || c == '-')
        })
        .map(str::len)
        .sum();
    let name = &rest[..name_length];
    let first = name.chars().next()?;
    if !(first.is_alphabetic() || first == '_') {
        return None;
    }
    let mut rest = &rest[name_length..];
    if KEYWORDS.contains(&name) && rest.chars().next().is_some_and(char::is_whitespace) {
        return None;
    }
    // The header ends at a colon outside quotes and parentheses, not `:=`.
    let mut parameters: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut quote: Option<char> = None;
    let mut depth = 0usize;
    while let Some(c) = rest.chars().next() {
        rest = &rest[c.len_utf8()..];
        if let Some(open) = quote {
            word.push(c);
            if c == open {
                quote = None;
            }
        } else if c == '\'' || c == '"' {
            quote = Some(c);
            word.push(c);
        } else if c == '(' {
            depth += 1;
            word.push(c);
        } else if c == ')' {
            depth = depth.saturating_sub(1);
            word.push(c);
        } else if c == ':' && depth == 0 {
            if rest.starts_with('=') {
                return None;
            }
            if !word.is_empty() {
                parameters.push(word);
            }
            return Some((name.to_string(), parameters));
        } else if c.is_whitespace() && depth == 0 {
            if !word.is_empty() {
                parameters.push(std::mem::take(&mut word));
            }
        } else if c == '=' && depth == 0 && word.is_empty() && parameters.is_empty() {
            // `name = value`: an old-style assignment.
            return None;
        } else {
            word.push(c);
        }
    }
    None
}
