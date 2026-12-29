//! An agent whose commands reach its own checkout and little more: the sandbox that
//! its program has, turned on for one start.
//!
//! Which of them can hold what is asked, on which system, and what is said where it
//! can't. An agent that was to be held and can't be is started by nobody but the
//! person ([`NotIsolated`]), and its pane says so for as long as it lives
//! ([`Isolation`]): an agent that everybody takes for held is worse than one that
//! nobody does.
//!
//! No system is looked at here: who asks hands in what it lacks.

use std::fmt;
use std::hash::{DefaultHasher, Hash, Hasher};

use overterm_activity::agent::Agent;
use serde_json::{Map, Value, json};

/// The system that the agent runs on: WSL's is Linux.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum System {
    Mac,
    Linux,
    Windows,
}

/// What the commands of an agent may not reach, though the person may.
#[derive(Debug, Clone, Copy, Default)]
pub struct Walls<'a> {
    pub repository: Option<Repository<'a>>,
    /// Those of [`credentials`] that are there.
    pub credentials: &'a [String],
    /// The repository's other worktrees, without the main one: another task's files,
    /// and the `.env` in them. The shared git folder is in the main one, and nothing is
    /// written beside it.
    pub others: &'a [String],
    /// Servers of its own may listen on this computer, which opens the person's to it
    /// too: neither program tells them apart.
    pub has_ports: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Repository<'a> {
    /// The git folder that all its worktrees share.
    pub shared: &'a str,
    /// This worktree's own, below that one. The main worktree has none.
    pub own: Option<&'a str>,
}

/// That the person wants an agent isolated.
#[derive(Debug, Clone, Copy)]
pub struct Asked<'a> {
    pub walls: Walls<'a>,
    pub system: System,
    /// What this computer hasn't got for it ([`linux_lacks`]).
    pub lacks: Option<Lack>,
    /// He pressed Start Anyway: for this one start, and remembered by nobody.
    pub anyway: bool,
}

/// Why the sandbox can't be had here, and what would help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lack {
    pub why: &'static str,
    pub help: &'static str,
}

/// How far a started agent is held. The pane shows it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Isolation {
    NotAsked,
    Held(Held),
    /// It was asked for and can't be had, and the person started it all the same.
    Not(NotIsolated),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Held {
    /// The sandbox that he chose with the agent's mode, or the one that there is on this
    /// system, keeps it from writing, and from reading nothing.
    pub reads_credentials: bool,
    pub has_ports: bool,
}

/// Why an agent that was to be isolated can't be.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotIsolated {
    pub why: String,
    pub help: Option<String>,
}

impl fmt::Display for NotIsolated {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "not isolated: {}", self.why)
    }
}

impl std::error::Error for NotIsolated {}

impl Isolation {
    /// On the pane, in a few words.
    pub fn label(&self) -> Option<&'static str> {
        match self {
            Self::NotAsked => None,
            Self::Held(Held { reads_credentials: true, .. }) => {
                Some("Isolated, but credentials can be read")
            }
            Self::Held(_) => Some("Isolated"),
            Self::Not(_) => Some("Not isolated"),
        }
    }

    /// What it means, where the person asks.
    pub fn help(&self) -> Option<String> {
        match self {
            Self::NotAsked => None,
            Self::Held(held) => {
                let mut says = String::from("Its commands write only in this checkout.");
                says += match held.reads_credentials {
                    true => " They can read your credentials and other worktrees.",
                    false => " They can't read your credentials or other worktrees.",
                };
                if held.has_ports {
                    says += " They reach every server on this computer and the network.";
                }
                Some(says + " The agent itself isn't held, nor are its other tools.")
            }
            Self::Not(why) => {
                let help = why.help.iter().map(|help| format!(" {help}"));
                Some(format!(
                    "You asked for it to be isolated, and it isn't: {}. Its commands can do what you can.{}",
                    why.why,
                    help.collect::<String>()
                ))
            }
        }
    }

    /// What the agent itself is told, with Overterm's tools. One that is isolated is
    /// told nothing: it would look for a way out.
    pub fn told(&self) -> Option<&'static str> {
        matches!(self, Self::Not(_)).then_some(
            "The user asked for this agent to be isolated, and this computer can't do that.",
        )
    }
}

/// Whether a new task offers it for `agent`, or why it doesn't.
pub fn offered(agent: Agent) -> Result<(), &'static str> {
    match agent {
        Agent::Claude | Agent::Codex => Ok(()),
        Agent::Opencode => Err("opencode has no sandbox of its own"),
        Agent::Pi => Err("pi has no sandbox of its own"),
        Agent::Gemini => Err("Gemini CLI's sandbox hasn't been tried yet"),
    }
}

/// Why `agent` can't be isolated on this computer, before one is started. `his` are the
/// person's own words for it. What only a checkout says is found out at the start.
pub fn refused(
    agent: Agent,
    system: System,
    lacks: Option<Lack>,
    his: &[String],
) -> Option<NotIsolated> {
    let walls = Walls { repository: None, credentials: &[], others: &[], has_ports: false };
    of(&Asked { walls, system, lacks, anyway: false }, agent, &[], his).err()
}

/// Whether somebody saw there, once, that a credential and another worktree are refused
/// to its commands. Until then nothing says that an agent is isolated. Codex's are held
/// by `tests/isolation.rs`, which asks the real one wherever `OVERTERM_CODEX` names it.
fn was_seen(agent: Agent, system: System) -> bool {
    matches!((agent, system), (Agent::Codex, System::Mac | System::Linux))
}

/// What a start of `agent` gets, whose own words are `his`.
pub(crate) fn of(
    asked: &Asked<'_>,
    agent: Agent,
    mode: &[&str],
    his: &[String],
) -> Result<Held, NotIsolated> {
    let not =
        |why: String, help: Option<&str>| Err(NotIsolated { why, help: help.map(str::to_owned) });
    if let Err(why) = offered(agent) {
        return not(why.into(), None);
    }
    if let Some(word) = own_sandbox(agent, his) {
        let why = format!("your own words for {} have {word}, which decides it", agent.name());
        return not(why, Some("Without it in Settings and in the task, Overterm's counts."));
    }
    if let Some(lack) = asked.lacks {
        return not(lack.why.into(), Some(lack.help));
    }
    if !was_seen(agent, asked.system) {
        let system = match asked.system {
            System::Mac => "macOS",
            System::Linux => "Linux",
            System::Windows => "Windows",
        };
        let why = match (agent, asked.system) {
            (Agent::Claude, System::Windows) => "Claude Code has no sandbox on Windows".into(),
            _ => format!("{}'s sandbox hasn't been tried on {system} yet", agent.name()),
        };
        let help = (asked.system == System::Windows).then_some("In WSL it runs as on Linux.");
        return not(why, help);
    }
    let is_read_only = agent == Agent::Codex && has_pair(mode, READ_ONLY);
    // A sandbox that only reads has no network either.
    let has_ports = asked.walls.has_ports && !is_read_only;
    let reads_credentials = is_read_only || !reads_are_held(asked.system);
    Ok(Held { reads_credentials, has_ports })
}

/// What Linux hasn't got for the sandbox of `agent`. Codex brings bubblewrap with it.
pub fn linux_lacks(
    agent: Agent,
    has_bubblewrap: bool,
    has_socat: bool,
    may_make_namespaces: bool,
) -> Option<Lack> {
    let is_claude = agent == Agent::Claude;
    if is_claude && !has_bubblewrap {
        let help = "Install the package bubblewrap.";
        return Some(Lack { why: "bubblewrap isn't installed", help });
    }
    if is_claude && !has_socat {
        return Some(Lack { why: "socat isn't installed", help: "Install the package socat." });
    }
    (!may_make_namespaces).then_some(Lack {
        why: "this system doesn't let programs make namespaces",
        help: "Ubuntu needs an AppArmor profile for bubblewrap.",
    })
}

/// Where the person's keys and tokens are, below his `home`.
pub fn credentials(system: System, home: &str) -> Vec<String> {
    let common = [".ssh", ".aws", ".kube", ".azure", ".docker/config.json", ".git-credentials"];
    let others: &[&str] = match system {
        System::Mac => &[".netrc", ".config/gh", ".config/gcloud", "Library/Keychains"],
        System::Linux => &[".netrc", ".config/gh", ".config/gcloud", ".local/share/keyrings"],
        System::Windows => &["_netrc", "AppData/Roaming/GitHub CLI", "AppData/Roaming/gcloud"],
    };
    let all = common.iter().chain(others);
    match system {
        System::Windows => all.map(|it| format!(r"{home}\{}", it.replace('/', r"\"))).collect(),
        System::Mac | System::Linux => all.map(|it| format!("{home}/{it}")).collect(),
    }
}

/// The word of his that leaves no room for Overterm's sandbox.
fn own_sandbox(agent: Agent, his: &[String]) -> Option<String> {
    let mut before = "";
    for word in his {
        let name = word.split('=').next().unwrap_or_default();
        match agent {
            Agent::Claude if name == "--settings" => return Some(name.into()),
            Agent::Codex => {
                let flags = [
                    "--sandbox",
                    "--full-auto",
                    "--yolo",
                    "--dangerously-bypass-approvals-and-sandbox",
                    "--permission-profile",
                    // A profile of his configuration may set any of them.
                    "--profile",
                ];
                let is_short = ["-s", "-p"].iter().any(|flag| word.starts_with(flag));
                if flags.contains(&name) || (is_short && !word.starts_with("--")) {
                    return Some(name.into());
                }
                let value = match before {
                    "-c" | "--config" => Some(word.as_str()),
                    _ => word
                        .strip_prefix("--config=")
                        .or_else(|| word.strip_prefix("-c").filter(|_| !word.starts_with("--"))),
                };
                let key = value.unwrap_or_default().trim_start_matches('=');
                let key = key.split('=').next().unwrap_or_default().trim();
                let first = key.split('.').next().unwrap_or_default().trim_matches(['"', '\'']);
                let keys = [
                    "sandbox_mode",
                    "sandbox_workspace_write",
                    "default_permissions",
                    "permissions",
                ];
                if keys.contains(&first) {
                    return Some(format!("-c {key}"));
                }
            }
            _ => {}
        }
        before = word;
    }
    None
}

const READ_ONLY: [&str; 2] = ["--sandbox", "read-only"];

fn has_pair(words: &[&str], pair: [&str; 2]) -> bool {
    words.windows(2).any(|it| it == pair)
}

/// The words of Codex's `mode` beside Overterm's profile: a sandbox to write in the
/// workspace is what that is. One that only reads stays as it is, and no profile is
/// added.
pub(crate) fn codex_mode<'a>(mode: &[&'a str]) -> (Vec<&'a str>, bool) {
    if has_pair(mode, READ_ONLY) {
        return (mode.to_vec(), false);
    }
    let mut left = Vec::new();
    let mut words = mode.iter();
    while let Some(word) = words.next() {
        match *word {
            "--sandbox" => _ = words.next(),
            word => left.push(word),
        }
    }
    (left, true)
}

/// Whether Codex's sandbox there keeps its commands from reading a file.
fn reads_are_held(system: System) -> bool {
    system != System::Windows
}

/// The name of Overterm's profile, in the words of one start alone.
pub const PROFILE: &str = "overterm";

/// Codex's settings that hold its commands behind `walls`, for a `-c` each: a profile
/// that begins as Codex's own for a workspace.
///
/// On Windows it is Codex's `unelevated` sandbox, which needs no administrator. It keeps
/// commands from writing and not from reading, so nothing is said to be denied there.
///
/// What git needs of the shared folder is written, but not what git runs or believes:
/// `config`, `hooks` and `info`.
pub fn codex(walls: &Walls<'_>, system: System) -> Vec<String> {
    let mut files: Vec<(String, &str)> = Vec::new();
    if let Some(git) = walls.repository {
        files.push((git.shared.into(), "write"));
        files.extend(git.own.map(|own| (own.into(), "write")));
        let line = if git.shared.contains('\\') { '\\' } else { '/' };
        let kept = ["config", "hooks", "info"];
        files.extend(kept.map(|it| (format!("{}{line}{it}", git.shared), "read")));
    }
    if reads_are_held(system) {
        let denied = walls.credentials.iter().chain(walls.others);
        files.extend(denied.map(|it| (it.clone(), "deny")));
    }
    // A string of JSON's is one of TOML's.
    let files = files.iter().map(|(path, may)| format!("{}={}", json!(path), json!(may)));
    let files = files.collect::<Vec<_>>().join(",");
    let mut settings = vec![format!("permissions.{PROFILE}.extends=\":workspace\"")];
    if system == System::Windows {
        settings.push("windows.sandbox=\"unelevated\"".into());
    }
    if !files.is_empty() {
        settings.push(format!("permissions.{PROFILE}.filesystem={{{files}}}"));
    }
    settings.push(format!("permissions.{PROFILE}.network.enabled={}", walls.has_ports));
    settings.push(format!("default_permissions=\"{PROFILE}\""));
    settings
}

/// Claude Code's settings with its sandbox in them, beside the hooks of `settings`, and
/// a name for their file that no other checkout's have.
pub(crate) fn claude(
    walls: &Walls<'_>,
    settings: Option<&str>,
    key: &str,
    asks_nobody: bool,
) -> (String, String) {
    let hooks = settings.and_then(|text| serde_json::from_str::<Map<String, Value>>(text).ok());
    let mut all = hooks.unwrap_or_default();
    let info = walls.repository.map(|git| format!("{}/info", git.shared));
    let writes: Vec<String> = info.into_iter().chain(walls.others.iter().cloned()).collect();
    let reads: Vec<&String> = walls.credentials.iter().chain(walls.others).collect();
    let mut sandbox = json!({
        "enabled": true,
        // Else a command runs outside where the sandbox can't start, and nothing says so.
        "failIfUnavailable": true,
        "network": {"allowLocalBinding": walls.has_ports},
        "filesystem": {"denyWrite": writes, "denyRead": reads},
        "credentials": {"envVars": [{"name": key, "mode": "deny"}]},
    });
    // It may try a command again outside, and asks for that. Where it asks for nothing,
    // it would simply do it.
    if asks_nobody {
        sandbox["allowUnsandboxedCommands"] = false.into();
    }
    all.insert("sandbox".into(), sandbox);
    let text = Value::Object(all).to_string();
    let mut hasher = DefaultHasher::new();
    text.hash(&mut hasher);
    (format!("claude-sandbox-{:016x}.json", hasher.finish()), text)
}

/// Whether Claude Code was told to do all without asking.
pub(crate) fn asks_nobody(his: &[String]) -> bool {
    let is_bypass = |pair: &[String]| matches!(pair, [flag, mode] if flag == "--permission-mode" && mode == "bypassPermissions");
    his.windows(2).any(is_bypass)
        || his.iter().any(|word| {
            word.starts_with("--dangerously-skip-permissions")
                || word == "--permission-mode=bypassPermissions"
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What Claude Code will be given, once it was seen to hold (`was_seen`).
    #[test]
    fn claude_codes_sandbox_is_beside_its_hooks() {
        let (keys, others) = (["/home/a/.ssh".to_owned()], ["/r/shop-web".to_owned()]);
        let repository = Some(Repository { shared: "/r/shop/.git", own: None });
        let walls = Walls { repository, credentials: &keys, others: &others, has_ports: false };
        let hooks = r#"{"hooks":{"Stop":[]}}"#;
        let (name, text) = claude(&walls, Some(hooks), "KEY", false);
        let settings: Value = serde_json::from_str(&text).unwrap();
        let sandbox = json!({
            "enabled": true,
            "failIfUnavailable": true,
            "network": {"allowLocalBinding": false},
            "filesystem": {
                "denyWrite": ["/r/shop/.git/info", "/r/shop-web"],
                "denyRead": ["/home/a/.ssh", "/r/shop-web"],
            },
            "credentials": {"envVars": [{"name": "KEY", "mode": "deny"}]},
        });
        assert_eq!(settings, json!({"hooks": {"Stop": []}, "sandbox": sandbox}));
        assert_eq!(claude(&walls, Some(hooks), "KEY", false).0, name);
        let other = Walls { others: &[], ..walls };
        assert_ne!(claude(&other, Some(hooks), "KEY", false).0, name, "another checkout's file");
        // Where nobody is asked, no command goes on outside.
        let settings: Value = serde_json::from_str(&claude(&walls, None, "KEY", true).1).unwrap();
        assert_eq!(settings["sandbox"]["allowUnsandboxedCommands"], false);
    }

    /// What Codex will be given on Windows, once it was seen to hold there.
    #[test]
    fn codex_on_windows_has_the_sandbox_without_an_administrator() {
        let keys = [r"C:\Users\a\.ssh".to_owned()];
        let repository = Some(Repository { shared: r"C:\r\shop\.git", own: None });
        let walls = Walls { repository, credentials: &keys, others: &[], has_ports: false };
        let settings = codex(&walls, System::Windows);
        assert!(settings.contains(&"windows.sandbox=\"unelevated\"".to_owned()), "{settings:?}");
        assert!(!settings.iter().any(|it| it.contains("deny")), "it would hold no reading");
        let elsewhere = codex(&walls, System::Linux);
        assert!(!elsewhere.iter().any(|it| it.contains("unelevated")));
        assert!(elsewhere.iter().any(|it| it.contains("deny")));
    }

    #[test]
    fn who_asks_nobody_is_known() {
        let asks_nobody =
            |his: &str| asks_nobody(&his.split(' ').map(str::to_owned).collect::<Vec<_>>());
        for his in [
            "--dangerously-skip-permissions",
            "--model opus --permission-mode bypassPermissions",
            "--permission-mode=bypassPermissions",
        ] {
            assert!(asks_nobody(his), "{his}");
        }
        for his in ["", "--permission-mode plan", "--model bypassPermissions"] {
            assert!(!asks_nobody(his), "{his}");
        }
    }
}
