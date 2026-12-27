//! What an agent's own hooks say of it: that a turn begins, which tool runs, what it
//! asks to run, that it is done. Said and not guessed, so that it counts for more than
//! what is on the screen.
//!
//! Claude Code alone has them for one start: a file of Overterm's beside the person's
//! own hooks ([`settings`]). Each posts what it was told to the pane's own address and
//! decides nothing. What has no hooks is read off its screen.

use std::fmt;
use std::time::Instant;

use serde_json::{Map, Value, json};

use crate::attention::{Attention, Mark, Source};
use crate::shown;

/// More than this isn't read: a hook has all that its tool is given.
const MOST: usize = 1 << 20;
/// So many letters of what a tool acts on are kept, and so many of its name.
const LONGEST: usize = 200;
const LONGEST_NAME: usize = 60;

/// Claude Code's hooks for one start, as its `--settings` has them.
///
/// Its line is one for `sh`. `None` on Windows, where Claude Code runs a hook in Git's
/// shell or in PowerShell, and `curl` has no `/dev/fd`: there the screen is read.
pub fn settings(is_windows: bool) -> Option<String> {
    if is_windows {
        return None;
    }
    // It never holds the agent up, and never ends with the 2 that would forbid a tool.
    // The key is no argument, which everybody could read who lists what runs: `curl`
    // has it from its own input, and the hook's words from another.
    const LINE: &str = "[ -n \"$OVERTERM_HOOK_URL\" ] && [ -n \"$OVERTERM_MCP_TOKEN\" ] && \
        { exec 3<&0; printf 'header = \"Authorization: Bearer %s\"\\n' \"$OVERTERM_MCP_TOKEN\" | \
        curl -s -m 2 -o /dev/null -K - -H 'Content-Type: application/json' -H 'Expect:' \
        --data-binary @/dev/fd/3 \"$OVERTERM_HOOK_URL\"; }; exit 0";
    let hook = json!({"type": "command", "command": LINE, "async": true, "timeout": 5});
    let of_a_turn = json!([{"hooks": [hook]}]);
    let of_a_tool = json!([{"matcher": "*", "hooks": [hook]}]);
    let hooks = json!({"hooks": {
        "Notification": of_a_turn,
        "PermissionRequest": of_a_tool,
        "PreToolUse": of_a_tool,
        "Stop": of_a_turn,
        "UserPromptSubmit": of_a_turn,
    }});
    Some(format!("{hooks:#}\n"))
}

/// What one of them says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    /// Something was asked of it.
    TurnBegan,
    /// Asked for and allowed, or allowed without asking.
    ToolRuns(Tool),
    Asks(Tool),
    /// It waits, for a yes or for the next prompt, in its own words.
    Waits {
        is_asking: bool,
        words: String,
    },
    /// With the first line of what it said last.
    TurnEnded(Option<String>),
}

/// What an agent does, as a card says it: `Bash: npm test`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    pub name: String,
    /// The command, the file, the address: the one thing that it acts on, without its
    /// passwords. Nothing else that it was given.
    pub on: Option<String>,
}

impl fmt::Display for Tool {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.name)?;
        self.on.iter().try_for_each(|it| write!(f, ": {it}"))
    }
}

impl Event {
    /// Claude Code's words. `None` for what says nothing here, and what can't be read.
    pub fn read(posted: &[u8]) -> Option<Self> {
        if posted.len() > MOST {
            return None;
        }
        let posted: Map<String, Value> = serde_json::from_slice(posted).ok()?;
        let text = |name: &str| posted.get(name).and_then(Value::as_str).unwrap_or_default();
        let tool = || {
            let name = shown(text("tool_name"), LONGEST_NAME)?;
            let input = posted.get("tool_input").and_then(Value::as_object);
            Some(Tool { name, on: input.and_then(acts_on) })
        };
        match text("hook_event_name") {
            "UserPromptSubmit" => Some(Self::TurnBegan),
            "PreToolUse" => tool().map(Self::ToolRuns),
            "PermissionRequest" => tool().map(Self::Asks),
            "Notification" => {
                let is_asking = match text("notification_type") {
                    "permission_prompt" | "elicitation_dialog" => true,
                    "idle_prompt" => false,
                    _ => return None,
                };
                let words = shown(text("message"), LONGEST).unwrap_or_default();
                Some(Self::Waits { is_asking, words })
            }
            "Stop" => {
                let last = text("last_assistant_message").lines();
                Some(Self::TurnEnded(last.into_iter().find_map(|it| shown(it, LONGEST))))
            }
            _ => None,
        }
    }
}

/// The one of a tool's fields that says what it does.
fn acts_on(input: &Map<String, Value>) -> Option<String> {
    ["command", "file_path", "notebook_path", "path", "url", "pattern", "description"]
        .iter()
        .find_map(|name| shown(input.get(*name)?.as_str()?, LONGEST))
}

/// `text` on one line, as it may be drawn. Its passwords go before it is cut: half of
/// one looks like nothing. `None` where nothing is left.
fn shown(text: &str, most: usize) -> Option<String> {
    let lines: Vec<String> = text.lines().map(str::to_owned).collect();
    let lines = shown::lines(&lines, |_| false);
    let line = lines.iter().map(|it| it.trim()).collect::<Vec<_>>().join(" ");
    let line = line.trim();
    let line = match line.char_indices().nth(most) {
        Some(_) => line.chars().take(most - 1).chain(['…']).collect(),
        None => line.to_owned(),
    };
    (!line.is_empty()).then_some(line)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phase {
    Working,
    Asking,
    /// Its turn is over: what is typed now is the next prompt.
    Idle,
}

/// One pane's agent, as its hooks have it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent {
    pub phase: Phase,
    /// The tool that it runs, or asks about.
    pub tool: Option<Tool>,
    /// What it said as it began to wait, or last in its turn.
    pub words: Option<String>,
    pub since: Instant,
}

impl Agent {
    /// How it is after `event`. `before`: `None` while nothing was heard of it.
    pub fn after(before: Option<Self>, event: Event, now: Instant) -> Self {
        let since = |phase| {
            before.as_ref().filter(|it| it.phase == phase).map_or(now, |before| before.since)
        };
        let (phase, tool, words) = match event {
            Event::TurnBegan => {
                return Self { phase: Phase::Working, tool: None, words: None, since: now };
            }
            Event::TurnEnded(words) => {
                return Self { phase: Phase::Idle, tool: None, words, since: now };
            }
            Event::ToolRuns(tool) => (Phase::Working, Some(tool), None),
            Event::Asks(tool) => (Phase::Asking, Some(tool), None),
            // The dialog says itself after its request did, which named the tool.
            Event::Waits { is_asking: true, words } => {
                let tool = before.as_ref().filter(|it| it.phase != Phase::Idle);
                (Phase::Asking, tool.and_then(|it| it.tool.clone()), Some(words))
            }
            Event::Waits { is_asking: false, words } => {
                let words = Some(words).filter(|it| !it.is_empty());
                (Phase::Idle, None, words.or_else(|| before.as_ref()?.words.clone()))
            }
        };
        let words = words.filter(|it| !it.is_empty());
        Self { phase, tool, words, since: since(phase) }
    }

    /// What it asks for, while it does: `Claude asks to run Bash: make deploy`.
    pub fn asks(&self, name: &str) -> Option<String> {
        if self.phase != Phase::Asking {
            return None;
        }
        Some(match (&self.tool, &self.words) {
            (Some(tool), _) => format!("{name} asks to run {tool}"),
            (None, Some(words)) => words.clone(),
            (None, None) => format!("{name} asks for permission"),
        })
    }

    /// Gives its tab the word that it has now, or takes it back. Whether that is news.
    pub fn tell(&self, tab: &mut Attention, name: &str, is_visible: bool, now: Instant) -> bool {
        match self.asks(name) {
            Some(words) => tab.tell(Source::Hook, Mark::Waiting, &words, is_visible, now),
            None => {
                tab.over(Source::Hook);
                false
            }
        }
    }
}
