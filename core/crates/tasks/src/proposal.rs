//! A second agent that an agent proposes (`task_start`): a branch, where it starts, which
//! agent, and what it is to do. Nothing else.
//!
//! It starts nothing. A card shows it and opens New Task filled in, where the person
//! changes what he likes and presses Create: New Task's own way, with every check it has.
//! What isn't an argument here — the permission mode, more arguments, a setup, folders, the
//! isolation, the context, a layout, the repository — is the person's alone, and naming one
//! is refused rather than ignored.
//!
//! - [`Proposal`]: what a call gives, or what is wrong with it.
//! - [`Proposed`]: New Task as it is opened from one.
//! - [`Holds`]: what a No holds.

mod holds;

use std::path::PathBuf;

use overterm_activity::agent::Agent;
use overterm_masking::{names, scrub, tokens};
use overterm_settings::visible::{displayed, displayed_lines};
use serde_json::{Map, Value};

use crate::fields::branch_problem;

pub use holds::Holds;

/// The tool.
pub const TOOL: &str = "task_start";

/// How long a task's text may be, in characters: the person reads all of it.
pub const LONGEST: usize = 4_000;

/// How many tasks that were proposed from one pane may be open at once.
pub const MOST_OPEN: usize = 3;

const ARGUMENTS: [&str; 4] = ["branch", "base", "agent", "task"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    /// A new branch, or one that is there and is checked out as it is.
    pub branch: String,
    /// Where a new one starts. None: where New Task would.
    pub base: Option<String>,
    /// None: New Task's own.
    pub agent: Option<Agent>,
    /// The agent's words as the person reads them ([`shown`]), which is what is sent:
    /// nothing in it is out of sight.
    pub text: String,
}

impl Proposal {
    /// What a call's arguments propose, or what is wrong with them.
    pub fn parse(given: &Map<String, Value>) -> Result<Self, String> {
        let mut extra: Vec<&String> =
            given.keys().filter(|it| !ARGUMENTS.contains(&it.as_str())).collect();
        extra.sort();
        if let Some(extra) = extra.first() {
            let extra: String = extra.chars().take(60).collect();
            return Err(format!(
                "{TOOL} takes branch, base, agent and task only — not “{}”: how the task runs is the person's to choose in New Task.",
                displayed(&extra)
            ));
        }
        // What is null is as good as not there, but for what is needed.
        let optional = |name: &str| given.get(name).filter(|it| !it.is_null());
        let branch = given.get("branch").and_then(Value::as_str).filter(|it| !it.is_empty());
        let Some(branch) = branch else {
            return Err(format!("{TOOL} needs “branch”: the task's branch name."));
        };
        if !is_ref(branch) || branch_problem(branch).is_some() {
            return Err(format!(
                "{TOOL}'s “branch” isn't a branch name git takes — fix/login-timeout, for one."
            ));
        }
        let base = match optional("base") {
            None => None,
            Some(base) => match base.as_str().filter(|it| is_base(it)) {
                Some(base) => Some(base.to_owned()),
                None => {
                    return Err(format!(
                        "{TOOL}'s “base” is a branch, a tag or a commit by its name — not HEAD, which would be the main checkout's, not yours."
                    ));
                }
            },
        };
        let named = |name: &str| Agent::ALL.into_iter().find(|it| it.command() == name);
        let agent = match optional("agent") {
            None => None,
            Some(agent) => match agent.as_str().and_then(named) {
                Some(agent) => Some(agent),
                None => {
                    let all = Agent::ALL.map(Agent::command).join(", ");
                    return Err(format!("{TOOL}'s “agent” is one of: {all}."));
                }
            },
        };
        let Some(words) = given.get("task").and_then(Value::as_str) else {
            return Err(format!("{TOOL} needs “task”: what the agent is to do."));
        };
        let is_long = |text: &str| text.chars().count() > LONGEST;
        let text = if is_long(words) { String::new() } else { shown(words) };
        if is_long(words) || is_long(&text) {
            return Err(format!(
                "{TOOL}'s “task” is over {LONGEST} characters: the person reads all of it, so say it shorter."
            ));
        }
        if text.is_empty() {
            return Err(format!("{TOOL}'s “task” is empty."));
        }
        Ok(Self { branch: branch.to_owned(), base, agent, text })
    }
}

/// A ref as git takes one on a command line and nothing else: never an option, a range or
/// a path.
fn is_ref(text: &str) -> bool {
    let is_allowed = |it: char| it.is_ascii_alphanumeric() || "._/-~^@+".contains(it);
    (1..=200).contains(&text.len())
        && !text.starts_with('-')
        && !text.contains("..")
        && !text.ends_with(".lock")
        && !text.ends_with('/')
        && text.chars().all(is_allowed)
}

/// One that means the same in every worktree: `HEAD`, `@` and git's other `*HEAD`s are
/// each checkout's own.
fn is_base(text: &str) -> bool {
    let name = text.split(['~', '^']).next().unwrap_or_default();
    is_ref(text) && !name.is_empty() && name != "@" && !name.ends_with("HEAD")
}

/// An agent's words with the credentials in them masked and every character in sight, its
/// lines kept.
pub fn shown(words: &str) -> String {
    let words = scrub(words);
    let (words, _) = tokens::mask_tokens(&words);
    displayed_lines(&names::mask_urls(&words))
}

/// What the task's agent is given: whose words they are first, for they come as a person's
/// would.
pub fn sent(text: &str, by: &str) -> String {
    format!("Proposed by {by} in another worktree and approved by the person:\n\n{text}")
}

// The card: the app's words all of them. The agent's stand under it, said to be its own.

pub const BUTTON: &str = "Open New Task…";
pub const NOT_NOW: &str = "Not Now";

pub fn title(by: &str, branch: &str) -> String {
    format!("{by} proposes a task on {branch}")
}

/// What pressing its button does. `from`: where the branch starts, none for one that is
/// there.
pub fn detail(branch: &str, from: Option<&str>, repository: &str, starts: Agent) -> String {
    let what = match from {
        Some(from) => format!("{branch}, a new branch from {from}, in {repository}"),
        None => format!("{branch}, an existing branch checked out as it is, in {repository}"),
    };
    format!(
        "{what}, with {} started on it.\nOpens New Task filled in: you change what you like and press Create. Nothing starts from this card.",
        starts.product()
    )
}

// What the agent reads.

/// What was made of it: several where the person tried several agents.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Made {
    /// The branch and the folder of each.
    pub tasks: Vec<(String, PathBuf)>,
    /// What isn't as it was proposed: names, never what stands there now.
    pub changed: Vec<&'static str>,
    pub has_agent: bool,
}

impl Made {
    pub fn told(&self) -> String {
        let many = match self.tasks.len() {
            1 => "the task".to_owned(),
            many => format!("{many} tasks"),
        };
        let one = |(branch, folder): &(String, PathBuf)| {
            format!("branch {branch} in {}", folder.display())
        };
        let all: Vec<String> = self.tasks.iter().map(one).collect();
        let shell = if self.has_agent { "" } else { ", with a shell and no agent" };
        let changed = match &*self.changed {
            [] => String::new(),
            all => format!(" They changed {} first.", together(all)),
        };
        format!(
            "Started: the person created {many} — {}{shell}.{changed} It is theirs from here: you can't read it, type into it or stop it, and you won't hear when it ends.",
            all.join("; ")
        )
    }
}

/// `a, b, and c`.
fn together(all: &[&str]) -> String {
    match all {
        [] => String::new(),
        [one] => (*one).to_owned(),
        [one, two] => format!("{one} and {two}"),
        [first @ .., last] => format!("{}, and {last}", first.join(", ")),
    }
}

pub const DECLINED: &str = "The person chose not to: nothing was started. Don't propose the same task again — go on without it, or say what you wanted in your answer.";
pub const OFF: &str = "Proposing a task is off — Settings ▸ Agents.";
pub const NO_CHAINS: &str = "An agent started from another agent's proposal can't propose tasks: this one is the person's to start. Say what you wanted in your answer.";
pub const NO_AGENT: &str =
    "task_start answers to an agent running in an Overterm pane, and none was found in this one.";
pub const WAITING: &str =
    "This pane already has a task proposed and waiting for the person: wait for its answer.";
pub const TOO_MANY: &str = "3 tasks proposed from here are still open: nothing more is proposed until the person finishes or archives one.";

/// New Task is still open after `minutes`.
pub fn still_open(minutes: u64) -> String {
    format!(
        "New Task is open in front of the person, who hasn't pressed Create in {minutes} minutes: nothing has started. Go on without it — you won't be told if they create it later."
    )
}

/// Which agent the task starts with: the one that was asked for, else New Task's own, else
/// one of the caller's kind. Never one that can't be held as the caller is, nor one that
/// isn't there. `has_sandbox`: whether an agent takes one.
pub fn starting(
    asked: Option<Agent>,
    preferred: Option<Agent>,
    (caller, is_isolated): (Agent, bool),
    has_sandbox: impl Fn(Agent) -> bool,
    is_found: impl Fn(Agent) -> bool,
) -> Result<Agent, String> {
    let fits = |agent: Agent| !is_isolated || has_sandbox(agent);
    if let Some(asked) = asked {
        if !fits(asked) {
            return Err(format!(
                "You run in a sandbox and {} has none: a task you propose starts with an agent that takes one.",
                asked.product()
            ));
        }
        if !is_found(asked) {
            return Err(format!("{} isn't on the person's PATH.", asked.product()));
        }
        return Ok(asked);
    }
    let mut all = preferred.into_iter().chain([caller]);
    all.find(|it| fits(*it) && is_found(*it))
        .ok_or_else(|| "No agent was found that the task could start with.".to_owned())
}

/// New Task as it is opened from a proposal: what its fields begin with, and what it says
/// of where they come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposed {
    pub branch: String,
    pub base: String,
    pub agent: Agent,
    pub text: String,
    /// Who proposed it: the agent's full name, and the title of its tab.
    pub by: String,
    pub tab: String,
    /// Whether that agent runs in its sandbox itself: the task's begins no weaker.
    pub is_isolated: bool,
}

/// What of a new task a proposal speaks of, as the person leaves it.
#[derive(Debug, Clone, Copy)]
pub struct Left<'a> {
    pub branch: &'a str,
    pub base: &'a str,
    /// None: a shell, or several agents.
    pub agent: Option<Agent>,
    pub text: &'a str,
}

impl Proposed {
    /// The line over the fields.
    pub fn note(&self) -> String {
        format!(
            "From {} in “{}”. Everything here can be changed; nothing starts until you press Create.",
            self.by, self.tab
        )
    }

    /// Whose words the text is, over it. `to`: the agents that they are sent to.
    pub fn words_note(&self, text: &str, to: &str, is_read: bool) -> String {
        if text != self.text {
            "Changed by you.".to_owned()
        } else if is_read {
            format!("{}’s words, sent to {to} as they are.", self.by)
        } else {
            format!("{}’s words. Scroll to the end to create the task.", self.by)
        }
    }

    /// Where the task would be held less than who proposed it. `is_held`: whether all of
    /// its agents are, in a sandbox or a container.
    pub fn weaker_note(&self, is_held: bool) -> Option<String> {
        (self.is_isolated && !is_held)
            .then(|| format!("{} runs in a sandbox; this task’s agent wouldn’t.", self.by))
    }

    /// Create waits for the text to be read to its end: only while it is the agent's own,
    /// untouched, and would be sent.
    pub fn holds_create(&self, text: &str, starts_agent: bool, is_read: bool) -> bool {
        starts_agent && text == self.text && !is_read
    }

    /// Which of its parts the person changed.
    pub fn changes(&self, left: &Left<'_>) -> Vec<&'static str> {
        [
            (left.branch != self.branch, "the branch"),
            (left.base != self.base, "where it starts"),
            (left.agent != Some(self.agent), "the agent"),
            (left.text.trim() != self.text.trim(), "the task's text"),
        ]
        .into_iter()
        .filter_map(|(is_changed, what)| is_changed.then_some(what))
        .collect()
    }
}
