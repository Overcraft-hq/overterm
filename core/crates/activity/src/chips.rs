//! What a row says in small words behind its name.

use jiff::Timestamp;

use crate::list::Line;
use crate::owner::PaneRole;
use crate::role::Role;
use crate::row::Calendar;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub text: String,
    /// More of it, for who rests on it.
    pub help: Option<String>,
    pub tone: Tone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Tone {
    /// What it is.
    Plain,
    /// What happened.
    Told,
    /// What happened and should be looked at.
    Warns,
}

impl Chip {
    fn plain(text: impl Into<String>) -> Self {
        Self { text: text.into(), help: None, tone: Tone::Plain }
    }
}

impl Line {
    pub fn chips(&self, now: Timestamp, calendar: &Calendar) -> Vec<Chip> {
        let row = &self.row;
        let mut said: Vec<String> = Vec::new();
        let mut say = |is_so: bool, words: &str| said.extend(is_so.then(|| words.to_owned()));
        say(row.is_stopped_here, "suspended here");
        say(row.is_backgrounded, "background");
        say(!self.under.is_empty(), &self.under);
        if let Some(owner) = &row.owner {
            let role = owner.pane_role;
            let is_below = role == Some(PaneRole::AgentChild);
            if role != Some(PaneRole::Agent) {
                say(owner.role == Role::Mcp, "MCP");
                say(owner.role == Role::Shell && is_below, "tool shell");
                say(owner.role == Role::Build, "build");
            }
            say(owner.marks.detached, "detached on purpose");
            say(owner.marks.left_terminal, "left its terminal");
            say(owner.marks.nohup, "nohup");
            say(owner.marks.setsid && !is_below, "setsid");
        }
        let notes = row.notes.iter().map(|note| Chip {
            text: note.text(now, calendar),
            help: Some(note.help()),
            tone: if note.warns() { Tone::Warns } else { Tone::Told },
        });
        let ended = row.is_ended.then(|| Chip::plain("ended"));
        said.into_iter().map(Chip::plain).chain(notes).chain(ended).collect()
    }
}
