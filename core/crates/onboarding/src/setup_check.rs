//! The setup check (Swift's `SetupFacts`, `SetupRow`, `SetupCheck`): what the
//! computer has of what Overterm leans on — paths, flags and counts, never a
//! value of the shell's environment or anything read inside a file — and the
//! rows the Setup page and the Start card say it in. Its words are "found"
//! and "used here before", never "signed in" or "installed": nothing was run.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use crate::start_state::Step;
use crate::{Agent, NotificationPermission, Panel, SHELL_TIMEOUT_SECONDS, Section};

/// Where an agent's CLI was found, if it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// An executable at this path: on the PATH, or only in a known place.
    Found { path: String, on_path: bool },
    /// The shell answered, and nothing has it.
    Missing,
    /// The login shell hasn't answered.
    Unknown,
}

/// What the probe found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupFacts {
    /// The login shell has said its PATH.
    pub shell_answered: bool,
    pub agents: BTreeMap<Agent, Found>,
    /// Their own folders exist (never read).
    pub used_before: BTreeSet<Agent>,
    /// Command Line Tools or Xcode is there.
    pub developer_tools: bool,
    /// `gh` where Overterm runs it from.
    pub gh: Option<String>,
    /// `gh` on the login shell's PATH.
    pub gh_on_path: Option<String>,
    /// Gemini CLI's system defaults file is set.
    pub gemini_system_defaults: bool,
    /// None: not read.
    pub notifications: Option<NotificationPermission>,
    /// The agents' tool groups Settings turns on.
    pub tool_groups: usize,
    /// The bridge is listening.
    pub bridge_serving: bool,
}

impl SetupFacts {
    pub fn new(shell_answered: bool) -> SetupFacts {
        SetupFacts {
            shell_answered,
            agents: BTreeMap::new(),
            used_before: BTreeSet::new(),
            developer_tools: true,
            gh: None,
            gh_on_path: None,
            gemini_system_defaults: false,
            notifications: None,
            tool_groups: 0,
            bridge_serving: false,
        }
    }

    /// The agents a new tab's shell would find, used-here-before first, then
    /// in their order.
    pub fn agents_found(&self) -> Vec<Agent> {
        let found: Vec<Agent> = Agent::ALL
            .into_iter()
            .filter(|it| matches!(self.agents.get(it), Some(Found::Found { on_path: true, .. })))
            .collect();
        let (before, rest): (Vec<Agent>, Vec<Agent>) =
            found.into_iter().partition(|it| self.used_before.contains(it));
        before.into_iter().chain(rest).collect()
    }
}

/// What a row is about.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum RowId {
    Shell,
    Git,
    Gh,
    Agent(Agent),
    Notifications,
    Bridge,
    Docker,
    DockerEngine,
    DockerPlugin(String),
    Kubectl,
    Kubeconfig,
    KubePlugins,
    Helm,
    Terraform,
    Tofu,
    LanguageServers,
    Simulator,
    GhosttyConfig,
    Gcloud,
    Protoc,
    /// A panel a fresh install hid.
    PanelHidden(Panel),
}

impl RowId {
    /// Its accessibility identifier's last part.
    pub fn key(&self) -> String {
        match self {
            RowId::Shell => "shell".into(),
            RowId::Git => "git".into(),
            RowId::Gh => "gh".into(),
            RowId::Agent(agent) => format!("agent.{}", agent.name()),
            RowId::Notifications => "notifications".into(),
            RowId::Bridge => "bridge".into(),
            RowId::Docker => "docker".into(),
            RowId::DockerEngine => "dockerEngine".into(),
            RowId::DockerPlugin(name) => format!("dockerPlugin.{name}"),
            RowId::Kubectl => "kubectl".into(),
            RowId::Kubeconfig => "kubeconfig".into(),
            RowId::KubePlugins => "kubePlugins".into(),
            RowId::Helm => "helm".into(),
            RowId::Terraform => "terraform".into(),
            RowId::Tofu => "tofu".into(),
            RowId::LanguageServers => "languageServers".into(),
            RowId::Simulator => "simulator".into(),
            RowId::GhosttyConfig => "ghosttyConfig".into(),
            RowId::Gcloud => "gcloud".into(),
            RowId::Protoc => "protoc".into(),
            RowId::PanelHidden(panel) => format!("panelHidden.{}", panel.name()),
        }
    }
}

/// What a row offers. Nothing fixes anything.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Copy, and Put in a New Tab.
    Command(String),
    /// The tool's own install page.
    Page(String),
    /// A Settings page, at a setting.
    Settings(Section, Option<String>),
    /// The system's question, by this click.
    AllowNotifications,
}

/// One row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupRow {
    pub id: RowId,
    pub title: String,
    pub detail: String,
    pub found: bool,
    /// Something Overterm leans on is missing or not where it looks.
    pub is_problem: bool,
    /// Where Overterm looked.
    pub looked: Option<String>,
    pub action: Option<Action>,
    pub more: Vec<String>,
}

impl SetupRow {
    pub(crate) fn new(id: RowId, title: &str, detail: impl Into<String>, found: bool) -> SetupRow {
        SetupRow {
            id,
            title: title.into(),
            detail: detail.into(),
            found,
            is_problem: false,
            looked: None,
            action: None,
            more: Vec::new(),
        }
    }

    pub(crate) fn problem(mut self, is_problem: bool) -> SetupRow {
        self.is_problem = is_problem;
        self
    }

    pub(crate) fn looked(mut self, looked: &str) -> SetupRow {
        self.looked = Some(looked.into());
        self
    }

    pub(crate) fn action(mut self, action: Option<Action>) -> SetupRow {
        self.action = action;
        self
    }
}

pub const TITLE: &str = "Setup";
pub const NOTE: &str =
    "Found by asking your login shell for its PATH and looking at files. No tool was run.";
pub const ASKING: &str = "Asking your shell…";
pub const CHECK_AGAIN: &str = "Check Again";
pub const RUNS_BY_ITSELF_TITLE: &str = "What runs by itself";
pub const USAGE_TITLE: &str = "Ask the agents for fresh usage numbers";
pub const USAGE_DETAIL: &str = "Runs the agent's own usage command (claude -p \"/usage\") every ten minutes while Overterm is in front. Off, the usage pane shows the last figures the agent wrote down.";
pub const GETTING_STARTED_TITLE: &str = "Getting started";
pub const KEPT_HERE: &str = "Kept on this Mac only.";
pub const NO_STEPS_YET: &str = "No step of Getting Started done yet.";
pub const RESET_TIPS: &str = "Reset Tips";
pub const COPY: &str = "Copy";
pub const PUT_IN_NEW_TAB: &str = "Put in a New Tab";
pub const INSTALL_PAGE: &str = "Its install page";
pub const ALLOW_NOTIFICATIONS: &str = "Allow…";
/// GitHub CLI's own words for signing in; never checked here.
pub const GH_LOGIN: &str = "gh auth login";
/// The commands rows offer, by row.
pub const GIT_INSTALL: &str = "xcode-select --install";
pub const GH_INSTALL: &str = "brew install gh";

/// Each agent's own install page.
pub fn install_page(agent: Agent) -> &'static str {
    match agent {
        Agent::Claude => "https://docs.anthropic.com/en/docs/claude-code/setup",
        Agent::Codex => "https://github.com/openai/codex",
        Agent::Opencode => "https://opencode.ai",
        Agent::Pi => "https://github.com/badlogic/pi-mono",
        Agent::Gemini => "https://github.com/google-gemini/gemini-cli",
    }
}

/// The core rows: the shell, git, the GitHub CLI, one per agent,
/// notifications, the bridge.
pub fn rows(facts: &SetupFacts, home: &str) -> Vec<SetupRow> {
    let mut rows = vec![shell_row(facts), git_row(facts), gh_row(facts, home)];
    rows.extend(Agent::ALL.into_iter().map(|agent| agent_row(agent, facts, home)));
    rows.push(notifications_row(facts));
    rows.push(bridge_row(facts));
    rows
}

fn shell_row(facts: &SetupFacts) -> SetupRow {
    let detail = if facts.shell_answered {
        "answered".to_string()
    } else {
        format!("didn't answer in {SHELL_TIMEOUT_SECONDS} s")
    };
    SetupRow::new(RowId::Shell, "Shell", detail, facts.shell_answered)
        .problem(!facts.shell_answered)
        .looked("Your login shell, asked once for its PATH. No value is shown.")
}

fn git_row(facts: &SetupFacts) -> SetupRow {
    let looked = "Only whether /Library/Developer/CommandLineTools or /Applications/Xcode.app is there: git isn't run to find out.";
    if facts.developer_tools {
        SetupRow::new(RowId::Git, "git", "Command Line Tools found", true).looked(looked)
    } else {
        SetupRow::new(RowId::Git, "git", "Command Line Tools not found", false)
            .problem(true)
            .looked(looked)
            .action(Some(Action::Command(GIT_INSTALL.into())))
    }
}

fn gh_row(facts: &SetupFacts, home: &str) -> SetupRow {
    let looked = "Overterm runs gh from /opt/homebrew/bin, /usr/local/bin or /usr/bin.";
    if let Some(gh) = &facts.gh {
        return SetupRow::new(
            RowId::Gh,
            "GitHub CLI",
            format!("{} · whether you're logged in isn't checked", tilde(gh, home)),
            true,
        )
        .looked(looked)
        .action(Some(Action::Command(GH_LOGIN.into())));
    }
    let command = Some(Action::Command(GH_INSTALL.into()));
    if let Some(on_path) = &facts.gh_on_path {
        return SetupRow::new(
            RowId::Gh,
            "GitHub CLI",
            format!(
                "on your PATH at {}, but Overterm looks in three folders",
                tilde(on_path, home)
            ),
            false,
        )
        .problem(true)
        .looked(looked)
        .action(command);
    }
    SetupRow::new(
        RowId::Gh,
        "GitHub CLI",
        "not found · pull requests, CI and update checks need it",
        false,
    )
    .problem(true)
    .looked(looked)
    .action(command)
}

fn agent_row(agent: Agent, facts: &SetupFacts, home: &str) -> SetupRow {
    let id = RowId::Agent(agent);
    let looked = if agent == Agent::Claude {
        "Your login shell's PATH, where its tab looks, then Claude Code's installers' places. Never run."
    } else {
        "Your login shell's PATH, where its tab looks. Never run."
    };
    // pi has no MCP, by design: said whether it is found or not.
    let suffix = if agent == Agent::Pi { " · gets no Overterm tools" } else { "" };
    let page = Some(Action::Page(install_page(agent).into()));
    let title = agent.product_name();
    if !facts.shell_answered {
        return SetupRow::new(
            id,
            title,
            format!("not looked for: the shell didn't answer{suffix}"),
            false,
        )
        .looked(looked);
    }
    match facts.agents.get(&agent).unwrap_or(&Found::Unknown) {
        Found::Found { path, on_path } => {
            let mut detail = tilde(path, home);
            if !on_path {
                detail = format!(
                    "at {detail}, not on your PATH: its tab won't find it unless an alias names it"
                );
            }
            if facts.used_before.contains(&agent) {
                detail += " · used here before";
            }
            if agent == Agent::Gemini && facts.gemini_system_defaults {
                detail +=
                    " · a system defaults file is set, so Overterm's tools aren't handed to it";
            }
            SetupRow::new(id, title, detail + suffix, *on_path).looked(looked).action(if *on_path {
                None
            } else {
                page
            })
        }
        Found::Missing | Found::Unknown => {
            SetupRow::new(id, title, format!("not on your PATH{suffix}"), false)
                .looked(looked)
                .action(page)
        }
    }
}

fn notifications_row(facts: &SetupFacts) -> SetupRow {
    let looked = "As macOS says now; nothing kept.";
    let row = |detail: &str, found: bool| {
        SetupRow::new(RowId::Notifications, "Notifications", detail, found).looked(looked)
    };
    match facts.notifications {
        Some(NotificationPermission::NotAsked) => {
            row("not asked yet", false).action(Some(Action::AllowNotifications))
        }
        Some(NotificationPermission::Allowed) => row("allowed", true),
        Some(NotificationPermission::Denied) => {
            row("turned off in System Settings ▸ Notifications", false)
        }
        None => row("not read", false),
    }
}

fn bridge_row(facts: &SetupFacts) -> SetupRow {
    let looked = "On this Mac only (loopback), a token per pane. Nothing was sent.";
    let settings = Some(Action::Settings(Section::Agents, None));
    if facts.tool_groups == 0 {
        return SetupRow::new(
            RowId::Bridge,
            "Agents' tools",
            "off · no agent gets Overterm's tools",
            false,
        )
        .looked(looked)
        .action(settings);
    }
    let groups = if facts.tool_groups == 1 {
        "1 tool group".to_string()
    } else {
        format!("{} tool groups", facts.tool_groups)
    };
    if !facts.bridge_serving {
        return SetupRow::new(
            RowId::Bridge,
            "Agents' tools",
            format!("not serving: its listener didn't start ({groups} on)"),
            false,
        )
        .problem(true)
        .looked(looked)
        .action(settings);
    }
    SetupRow::new(
        RowId::Bridge,
        "Agents' tools",
        format!("serving {groups} · Settings ▸ Agents"),
        true,
    )
    .looked(looked)
    .action(settings)
}

/// The person's own step times, from the first launch when it is known,
/// else from the first step done. None when no step is done.
pub fn step_times(
    steps: &BTreeMap<Step, SystemTime>,
    first_launch: Option<SystemTime>,
) -> Option<String> {
    let done: Vec<(Step, SystemTime)> =
        Step::ALL.into_iter().filter_map(|step| Some((step, *steps.get(&step)?))).collect();
    let first = done.first()?;
    let origin = first_launch.or_else(|| done.iter().map(|it| it.1).min()).unwrap_or(first.1);
    let mut parts = Vec::new();
    for (index, (step, date)) in done.iter().enumerate() {
        let after = duration(seconds_between(origin, *date));
        let phrase = step_phrase(*step);
        if index == 0 {
            let capital = phrase[..1].to_uppercase() + &phrase[1..];
            parts.push(if first_launch.is_none() {
                capital
            } else {
                format!("{capital} {after} after the first launch")
            });
        } else {
            parts.push(format!("{phrase} after {after}"));
        }
    }
    Some(parts.join(" · "))
}

fn seconds_between(from: SystemTime, to: SystemTime) -> f64 {
    match to.duration_since(from) {
        Ok(it) => it.as_secs_f64(),
        Err(it) => -it.duration().as_secs_f64(),
    }
}

pub fn step_phrase(step: Step) -> &'static str {
    match step {
        Step::Repository => "opened a repository",
        Step::Agent => "picked what works on it",
        Step::Task => "first task",
        Step::Answered => "answered a tab",
        Step::Changes => "saw the changes",
    }
}

/// "under a minute", "6 min", "3 h", "2 days".
pub fn duration(seconds: f64) -> String {
    let seconds = seconds.max(0.0);
    if seconds < 60.0 {
        return "under a minute".into();
    }
    if seconds < 3600.0 {
        return format!("{} min", (seconds / 60.0) as i64);
    }
    if seconds < 48.0 * 3600.0 {
        return format!("{} h", (seconds / 3600.0) as i64);
    }
    format!("{} days", (seconds / 86400.0) as i64)
}

/// A path with the home folder as `~`.
pub fn tilde(path: &str, home: &str) -> String {
    match path.strip_prefix(&format!("{home}/")) {
        Some(rest) => format!("~/{rest}"),
        None => path.to_string(),
    }
}
