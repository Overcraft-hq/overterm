//! Where an agent's CLI is, and what the setup check finds (Swift's
//! `AgentFinder`, `SetupProbe.facts`): it looks, it never runs. A file's
//! existence or whether it may be run, and the login shell's PATH as the
//! app was told it — none until the shell has answered. Nothing inside
//! `~/.claude` or `~/.codex` is read, only whether the two folders exist;
//! nothing under Desktop, Documents, Downloads or iCloud Drive is looked at
//! — macOS asks the person before an app looks there — so a PATH folder
//! there is passed over; and nothing is written.
//!
//! The disk is asked only through the two functions given (`exists`,
//! `is_executable`); [`on_disk`] are the real ones.

use crate::Agent;
use crate::setup_check::{Found, SetupFacts};

/// Where Claude Code's installers put it, tried before the PATH by the
/// usage command too. Other agents have none.
pub fn known_paths(agent: Agent, home: &str) -> Vec<String> {
    if agent != Agent::Claude {
        return Vec::new();
    }
    vec![
        // ~/.local/bin is the native installer's.
        format!("{home}/.local/bin/claude"),
        format!("{home}/.claude/local/claude"),
        "/opt/homebrew/bin/claude".into(),
        "/usr/local/bin/claude".into(),
        format!("{home}/.bun/bin/claude"),
    ]
}

/// The first folder of `path` (a PATH's value) holding `tool` that may be
/// run. A relative folder is passed over: what it means depends on where
/// one stands.
pub fn executable(
    tool: &str,
    path: &str,
    is_executable: &mut dyn FnMut(&str) -> bool,
) -> Option<String> {
    if tool.is_empty() || tool.contains('/') {
        return None;
    }
    for folder in path.split(':').filter(|it| it.starts_with('/')) {
        let folder = folder.trim_end_matches('/');
        let candidate = format!("{folder}/{tool}");
        if is_executable(&candidate) {
            return Some(candidate);
        }
    }
    None
}

/// `agent`'s CLI on `path` (none: the shell hasn't answered), else in
/// `known`.
pub fn find(
    agent: Agent,
    path: Option<&str>,
    known: &[String],
    is_executable: &mut dyn FnMut(&str) -> bool,
) -> Found {
    let Some(path) = path else { return Found::Unknown };
    if let Some(found) = executable(agent.name(), path, is_executable) {
        return Found::Found { path: found, on_path: true };
    }
    match known.iter().find(|it| is_executable(it)) {
        Some(found) => Found::Found { path: found.clone(), on_path: false },
        None => Found::Missing,
    }
}

/// The same with the probes' rule: nothing in a folder macOS guards
/// ([`is_protected`]) is looked at.
pub fn find_guarded(
    agent: Agent,
    path: Option<&str>,
    home: &str,
    is_executable: &mut dyn FnMut(&str) -> bool,
) -> Found {
    let mut looks = |candidate: &str| !is_protected(candidate, home) && is_executable(candidate);
    find(agent, path, &known_paths(agent, home), &mut looks)
}

/// Neither the PATH nor a known place has it: the only answer an agent's
/// tab warns about and New Task starts on Shell only for. Found off the
/// PATH is not — an alias may well reach it.
pub fn is_not_found(found: &Found) -> bool {
    *found == Found::Missing
}

/// What New Task's picker says beside the agent's name.
pub fn picker_note(found: &Found) -> Option<&'static str> {
    match found {
        Found::Missing => Some("not found"),
        Found::Found { on_path: false, .. } => Some("not on PATH"),
        Found::Found { .. } | Found::Unknown => None,
    }
}

/// The warning before an agent's tab types its command (title, detail);
/// none when the command goes as before. "Not found", never "not
/// installed": an alias or a function never shows in a PATH lookup.
pub fn warning(agent: Agent, found: &Found) -> Option<(String, String)> {
    is_not_found(found).then(|| {
        (
            format!("{} isn’t on your PATH.", agent.product_name()),
            "Overterm looked where a new tab’s shell looks.".to_string(),
        )
    })
}

/// The folders macOS asks the person about before an app looks inside.
pub fn protected_folders(home: &str) -> Vec<String> {
    ["Desktop", "Documents", "Downloads", "Library/Mobile Documents"]
        .iter()
        .map(|folder| format!("{home}/{folder}"))
        .collect()
}

/// `path` without empty and `.` names, and — an absolute one — with `..`
/// taken back (`NSString.standardizingPath`, links left as they are).
fn standardized(path: &str) -> String {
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
    if absolute { format!("/{}", parts.join("/")) } else { parts.join("/") }
}

/// Whether `path` is one of [`protected_folders`] or inside one.
pub fn is_protected(path: &str, home: &str) -> bool {
    let path = standardized(path);
    protected_folders(home)
        .iter()
        .any(|folder| path == *folder || path.starts_with(&format!("{folder}/")))
}

/// Command Line Tools, or Xcode: git is there to run. Only their existence.
/// Last, the developer folder `xcode-select -s` picked, through the link it
/// keeps, which exists only while what it points at does.
pub const DEVELOPER_TOOLS_PATHS: [&str; 3] =
    ["/Library/Developer/CommandLineTools", "/Applications/Xcode.app", "/var/db/xcode_select_link"];

/// Gemini CLI's system defaults, which take its settings over.
pub const GEMINI_SYSTEM_DEFAULTS: &str =
    "/Library/Application Support/GeminiCli/system-defaults.json";

/// Where the two agents that keep a folder of their sessions keep it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Places {
    pub home: String,
    pub claude_projects: String,
    pub codex_sessions: String,
}

/// The facts from the shell's PATH (none: not answered) and the file checks
/// — Gemini CLI's system defaults by its variable in the app's environment
/// too. The disk is touched only through `exists` and `is_executable`, and
/// neither is asked about a path in [`protected_folders`]. What the Setup
/// page adds — notifications, the bridge, the tool groups — stays as
/// [`SetupFacts::new`] sets it.
pub fn facts(
    path: Option<&str>,
    gh: Option<String>,
    places: &Places,
    exists: &mut dyn FnMut(&str) -> bool,
    is_executable: &mut dyn FnMut(&str) -> bool,
    gemini_variable: bool,
) -> SetupFacts {
    let home = places.home.as_str();
    let mut looks = |candidate: &str| !is_protected(candidate, home) && is_executable(candidate);
    let mut facts = SetupFacts::new(path.is_some());
    for agent in Agent::ALL {
        let found = find(agent, path, &known_paths(agent, home), &mut looks);
        facts.agents.insert(agent, found);
    }
    if exists(&places.claude_projects) {
        facts.used_before.insert(Agent::Claude);
    }
    if exists(&places.codex_sessions) {
        facts.used_before.insert(Agent::Codex);
    }
    facts.gh_on_path = path.and_then(|path| executable("gh", path, &mut looks));
    facts.developer_tools = DEVELOPER_TOOLS_PATHS.iter().any(|it| exists(it));
    facts.gh = gh;
    facts.gemini_system_defaults = gemini_variable || exists(GEMINI_SYSTEM_DEFAULTS);
    facts
}

/// The real disk, for [`facts`] and [`find_guarded`].
pub mod on_disk {
    use std::path::Path;

    /// Whether anything is there, a link followed.
    pub fn exists(path: &str) -> bool {
        Path::new(path).exists()
    }

    /// A file that may be run, a link followed: on Unix, one with a bit to
    /// run it by; elsewhere, a file.
    pub fn is_executable(path: &str) -> bool {
        let Ok(facts) = std::fs::metadata(path) else { return false };
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            facts.is_file() && facts.permissions().mode() & 0o111 != 0
        }
        #[cfg(not(unix))]
        facts.is_file()
    }
}
