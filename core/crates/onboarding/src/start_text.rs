//! Every sentence and button of the Start card and its tips (Swift's
//! `StartText`), from the state, what the window knows, and the keys bound
//! now: no key is written into a sentence — each comes from `keys`, and a
//! command left unbound is said by its name instead.

use std::collections::BTreeMap;

use crate::setup_check::{RowId, SetupFacts, SetupRow, rows};
use crate::start_state::{Banner, Mark, Production, StartState, Step};
use crate::{Agent, LONG_COMMAND_SECONDS, NotificationPermission, Section};

/// What the card's words depend on besides the steps.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    /// The selected tab is in a checkout.
    pub in_repository: bool,
    /// What the probe found; none before it was asked.
    pub setup: Option<SetupFacts>,
    /// `agents.newTaskAgent`: an agent's name, or "shell".
    pub task_agent: String,
    /// Some tab needs you now.
    pub any_needs_you: bool,
}

impl Facts {
    /// New Task starts a shell: chosen so, or no agent was found.
    pub fn shell_only(&self) -> bool {
        if self.task_agent == SHELL_CHOICE {
            return true;
        }
        match &self.setup {
            Some(setup) if setup.shell_answered => setup.agents_found().is_empty(),
            _ => false,
        }
    }
}

/// A button under the current step: what the menu item of the same command
/// does, never more.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StepButton {
    pub title: String,
    pub command: String,
    /// The key bound to it now.
    pub key: Option<String>,
    /// Why it can't be pressed.
    pub disabled_reason: Option<String>,
}

impl StepButton {
    /// What a screen reader says: the title with its key.
    pub fn accessibility_label(&self) -> String {
        match &self.key {
            Some(key) => format!("{}, {key}", self.title),
            None => self.title.clone(),
        }
    }
}

/// New Task's agent, as the card offers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub value: String,
    pub title: String,
}

/// The second step's body.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AgentStep {
    Asking,
    NoAnswer,
    Choose(Vec<Choice>),
    NoneFound,
}

/// The terminal's theme as Settings has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    /// `appearance.theme`.
    pub dark: String,
    /// `appearance.themeLight`.
    pub light: String,
    /// `appearance.followSystemAppearance`.
    pub follows: bool,
    /// The person's Ghostty config names a theme.
    pub ghostty_config: bool,
}

/// What a tip's button does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TipAction {
    OpenInbox,
    AllowNotifications,
    Settings(Section, Option<String>),
    Dismiss,
    TurnOffTips,
}

/// A banner tip's button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TipButton {
    pub title: String,
    pub action: TipAction,
    /// Its accessibility identifier.
    pub id: String,
}

/// The commands whose keys the card says.
pub const COMMANDS: [&str; 7] = [
    "file.openFolder",
    "tasks.new",
    "inbox.show",
    "tabs.nextAttention",
    "changes.toggle",
    "review.branch",
    "palette.show",
];
/// The commands the tips name.
pub const TIP_COMMANDS: [&str; 3] = ["inbox.show", "tabs.nextAttention", "terminal.clear"];

pub const TITLE: &str = "Overterm";
pub const PITCH: &str = "Several checkouts at once, each with an agent in it.";
pub const PRIVACY: &str = "No account. Overterm sends no telemetry.";
pub const TURN_OFF_TIPS: &str = "Turn Off Tips";
pub const CLOSE: &str = "Close Getting Started";
pub const DONE_TITLE: &str = "That's the loop.";
pub const WHAT_YOU_USE: &str = "What you use:";
pub const DONE: &str = "Done";
pub const SHELL_CHOICE: &str = "shell";
pub const SHELL_ONLY: &str = "A shell only";
pub const NEW_TASK_STARTS: &str = "New Task starts:";
pub const ASKING: &str = "Asking your shell…";
pub const NO_AGENT: &str = "No agent found on your PATH.";
pub const NO_ANSWER: &str = "Your login shell didn't answer, so its PATH is unknown.";
pub const PROBE_NOTE: &str =
    "Asked your login shell for its PATH and looked at files. No tool was run.";
pub const CHECK_AGAIN: &str = "Check Again";
pub const CHECK_SETUP: &str = "Check Setup";
pub const NEEDS_REPOSITORY: &str = "Open a repository first";
pub const CHANGE_THEME: &str = "Change…";
pub const NOTIFICATION_OFFER: &str =
    "Want a notification when this happens while you're in another app?";
pub const ALLOW_NOTIFICATIONS: &str = "Allow Notifications…";
pub const OPEN_INBOX: &str = "Open Inbox";
pub const CLOSE_TIP: &str = "Close Tip";

/// "Theme: Catppuccin Mocha / Catppuccin Latte, following macOS".
pub fn theme_line(theme: &Theme) -> String {
    let names = if theme.follows && !theme.dark.is_empty() && !theme.light.is_empty() {
        format!("{} / {}, following macOS", theme.dark, theme.light)
    } else if !theme.dark.is_empty() {
        theme.dark.clone()
    } else if theme.ghostty_config {
        "your Ghostty config's".into()
    } else {
        "Ghostty's default".into()
    };
    format!("Theme: {names}")
}

/// The collapsed row: "Getting started · 2 of 5".
pub fn collapsed(state: &StartState) -> String {
    format!("Getting started · {} of {}", state.done_count(), Step::ALL.len())
}

pub fn title(step: Step) -> &'static str {
    match step {
        Step::Repository => "Open a repository",
        Step::Agent => "Pick what works on it",
        Step::Task => "Start a task",
        Step::Answered => "Answer a tab that needs you",
        Step::Changes => "See what it changed",
    }
}

/// The second step: what New Task can start, as the probe found it.
pub fn agent_step(setup: Option<&SetupFacts>) -> AgentStep {
    let Some(setup) = setup else { return AgentStep::Asking };
    if !setup.shell_answered {
        return AgentStep::NoAnswer;
    }
    let found = setup.agents_found();
    if found.is_empty() {
        return AgentStep::NoneFound;
    }
    let mut choices: Vec<Choice> = found
        .into_iter()
        .map(|agent| Choice {
            value: agent.name().into(),
            title: format!(
                "{}{}",
                agent.product_name(),
                if setup.used_before.contains(&agent) { " · used here before" } else { "" }
            ),
        })
        .collect();
    choices.push(Choice { value: SHELL_CHOICE.into(), title: SHELL_ONLY.into() });
    AgentStep::Choose(choices)
}

/// The menu's label: the choice made now, by its name.
pub fn choice_title(value: &str) -> &'static str {
    Agent::from_name(value).map_or(SHELL_ONLY, Agent::product_name)
}

/// The setup rows the second step shows: only what is wrong with git or the
/// GitHub CLI.
pub fn problems(setup: Option<&SetupFacts>, home: &str) -> Vec<SetupRow> {
    let Some(setup) = setup else { return Vec::new() };
    rows(setup, home)
        .into_iter()
        .filter(|row| matches!(row.id, RowId::Git | RowId::Gh) && row.is_problem)
        .collect()
}

/// A screen reader's value for a step.
pub fn accessibility_value(done: bool) -> &'static str {
    if done { "done" } else { "not done" }
}

/// "Settings ▸ Kubernetes".
pub fn settings_name(section: Section) -> String {
    format!("Settings ▸ {}", section.title())
}

/// The second line, if any: T1's offer while notifications are not asked.
pub fn tip_offer(
    banner: &Banner,
    permission: Option<NotificationPermission>,
) -> Option<&'static str> {
    (matches!(banner, Banner::NeedsYou { .. })
        && permission == Some(NotificationPermission::NotAsked))
    .then_some(NOTIFICATION_OFFER)
}

/// A banner tip's buttons before its ×.
pub fn tip_buttons(banner: &Banner, permission: Option<NotificationPermission>) -> Vec<TipButton> {
    let button =
        |title: String, action: TipAction, id: &str| TipButton { title, action, id: id.into() };
    match banner {
        Banner::NeedsYou { .. } => {
            let mut buttons =
                vec![button(OPEN_INBOX.into(), TipAction::OpenInbox, "tip.openInbox")];
            if permission == Some(NotificationPermission::NotAsked) {
                buttons.push(button(
                    ALLOW_NOTIFICATIONS.into(),
                    TipAction::AllowNotifications,
                    "tip.allowNotifications",
                ));
            }
            buttons
        }
        Banner::Production(Production::Kubernetes { .. }) => vec![button(
            settings_name(Section::Kubernetes),
            TipAction::Settings(Section::Kubernetes, Some("kubernetes.contexts".into())),
            "tip.settings",
        )],
        Banner::Production(Production::Terraform { .. }) => vec![button(
            settings_name(Section::Terraform),
            TipAction::Settings(Section::Terraform, Some("terraform.roots".into())),
            "tip.settings",
        )],
        Banner::AgentTools => {
            vec![button(
                settings_name(Section::Agents),
                TipAction::Settings(Section::Agents, None),
                "tip.settings",
            )]
        }
    }
}

/// The card's words with the keys bound now, by command.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StartText {
    pub keys: BTreeMap<String, String>,
}

impl StartText {
    pub fn new(keys: BTreeMap<String, String>) -> StartText {
        StartText { keys }
    }

    fn key(&self, command: &str) -> Option<&str> {
        self.keys.get(command).map(String::as_str)
    }

    /// The done state's line.
    pub fn done_line(&self) -> String {
        let palette = self
            .key("palette.show")
            .map_or("The command palette finds".to_string(), |key| format!("{key} finds"));
        format!(
            "{palette} everything else. Tabs come back at the next launch; agents resume their conversation."
        )
    }

    /// The one line under the current step.
    pub fn line(&self, step: Step, facts: &Facts) -> String {
        match step {
            Step::Repository => "Everything follows the tab's folder.".into(),
            Step::Agent => NEW_TASK_STARTS.into(),
            Step::Task => "A worktree on its own branch, with a tab in it.".into(),
            Step::Answered => {
                if facts.shell_only() {
                    return format!(
                        "Run something that takes over {LONG_COMMAND_SECONDS} seconds and switch away. Its tab says when it ends."
                    );
                }
                let inbox = self
                    .key("inbox.show")
                    .map_or("View ▸ Inbox opens the Inbox".to_string(), |key| {
                        format!("{key} opens the Inbox")
                    });
                let next = self
                    .key("tabs.nextAttention")
                    .map_or(String::new(), |key| format!(", {key} goes to it"));
                format!("Go back to your own tab. This one says when it needs you: {inbox}{next}.")
            }
            Step::Changes => {
                let changes = self.key("changes.toggle").unwrap_or("View ▸ Changes");
                let review = self
                    .key("review.branch")
                    .map_or("Review Branch reviews".to_string(), |key| format!("{key} reviews"));
                format!("{changes} shows the changes. {review} the whole branch.")
            }
        }
    }

    /// The current step's button; none where it has none.
    pub fn button(&self, step: Step, facts: &Facts) -> Option<StepButton> {
        let make = |title: &str, command: &str, disabled: Option<&str>| StepButton {
            title: title.into(),
            command: command.into(),
            key: self.key(command).map(str::to_string),
            disabled_reason: disabled.map(str::to_string),
        };
        match step {
            Step::Repository => Some(make("Open Folder…", "file.openFolder", None)),
            Step::Agent => None,
            Step::Task => Some(make(
                "New Task…",
                "tasks.new",
                (!facts.in_repository).then_some(NEEDS_REPOSITORY),
            )),
            Step::Answered => facts.any_needs_you.then(|| make(OPEN_INBOX, "inbox.show", None)),
            Step::Changes => Some(make("Show Changes", "changes.toggle", None)),
        }
    }

    /// A banner tip's words.
    pub fn tip(&self, banner: &Banner) -> String {
        match banner {
            Banner::NeedsYou { tab, mark, .. } => {
                let inbox = self
                    .key("inbox.show")
                    .map_or("View ▸ Inbox opens the Inbox".to_string(), |key| {
                        format!("{key} opens the Inbox")
                    });
                let next = self
                    .key("tabs.nextAttention")
                    .map_or(String::new(), |key| format!(" {key} goes to the tab."));
                match mark {
                    Mark::Waiting => {
                        format!("“{tab}” needs you. {inbox}: answer from there.{next}")
                    }
                    Mark::Done => format!(
                        "“{tab}” has finished. {inbox}: every tab with something to say.{next}"
                    ),
                    Mark::Failed => {
                        format!("“{tab}” failed. {inbox}: every tab with something to say.{next}")
                    }
                }
            }
            Banner::Production(Production::Kubernetes { context }) => format!(
                "This pane's kubectl points at production ({context}). Its header says so while it does. You marked it so in {}.",
                settings_name(Section::Kubernetes)
            ),
            Banner::Production(Production::Terraform { root }) => format!(
                "This pane's terraform runs in a production root ({root}). Its header says so while it does. {} holds what you marked.",
                settings_name(Section::Terraform)
            ),
            Banner::AgentTools => format!(
                "Agents started from Overterm get its tools: the browser, databases, Docker… {} chooses which. One typed by hand gets none.",
                settings_name(Section::Agents)
            ),
        }
    }

    /// T3, the palette's hint row on its first three showings.
    pub fn palette_tip(&self, ghostty_config: bool) -> String {
        let clear = self
            .key("terminal.clear")
            .map_or("Clear the screen is a row here: type “clear”.".to_string(), |key| {
                format!("Clear the screen is {key} here.")
            });
        if ghostty_config {
            format!("Your Ghostty config applies as it is. {clear}")
        } else {
            clear
        }
    }
}
