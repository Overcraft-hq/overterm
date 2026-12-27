//! What the agents called, for the person to look at. In memory alone, and gone
//! with its pane.

use std::collections::{HashMap, VecDeque};
use std::sync::Mutex;
use std::time::SystemTime;

use overterm_masking::names::is_secret;
use overterm_masking::{MASK, excerpt};
use overterm_settings::visible::displayed;
use serde_json::{Map, Value};

use crate::approvals::Why;
use crate::lock;

/// How many of a pane's calls are kept.
const KEPT: usize = 50;
/// How much of one argument.
const LONGEST: usize = 160;

/// Where a call stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Running,
    /// A person was asked, and hasn't answered.
    Asking,
    Done,
    Failed,
    Declined,
    Unanswered,
    /// Its agent gave it up, or its pane was closed.
    GivenUp,
}

impl Outcome {
    pub fn words(self) -> &'static str {
        match self {
            Self::Running => "running",
            Self::Asking => "asked, waiting",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Declined => "declined",
            Self::Unanswered => "unanswered",
            Self::GivenUp => "given up",
        }
    }
}

/// One call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Logged {
    pub id: u64,
    pub at: SystemTime,
    pub tool: String,
    /// `name: value, …`, without what is secret, each value cut short.
    pub arguments: String,
    pub outcome: Outcome,
    /// A person was asked and said yes.
    pub was_allowed: bool,
    /// The size of the answer, once it is there.
    pub bytes: Option<usize>,
    /// By the `overterm` command, not by an agent's own client.
    pub by_command: bool,
}

#[derive(Default)]
pub(crate) struct Log(Mutex<State>);

#[derive(Default)]
struct State {
    count: u64,
    /// The newest first.
    panes: HashMap<String, VecDeque<Logged>>,
}

impl Log {
    pub(crate) fn begin(
        &self,
        pane: &str,
        tool: &str,
        arguments: &Map<String, Value>,
        by_command: bool,
    ) -> u64 {
        let (tool, arguments) = (displayed(&excerpt(tool, 64)), masked(arguments));
        let mut state = lock(&self.0);
        state.count += 1;
        let id = state.count;
        let calls = state.panes.entry(pane.to_owned()).or_default();
        calls.truncate(KEPT - 1);
        calls.push_front(Logged {
            id,
            at: SystemTime::now(),
            tool,
            arguments,
            outcome: Outcome::Running,
            was_allowed: false,
            bytes: None,
            by_command,
        });
        id
    }

    pub(crate) fn asked(&self, pane: &str, id: u64) {
        self.change(pane, id, |call| call.outcome = Outcome::Asking);
    }

    /// `why` there was no yes, or `None`: there was.
    pub(crate) fn answered(&self, pane: &str, id: u64, why: Option<Why>) {
        self.change(pane, id, |call| {
            call.outcome = match why {
                None => Outcome::Running,
                Some(Why::Unanswered) => Outcome::Unanswered,
                Some(Why::GivenUp) => Outcome::GivenUp,
                Some(Why::Declined | Why::Closed | Why::TooMany) => Outcome::Declined,
            };
            call.was_allowed |= why.is_none();
        });
    }

    pub(crate) fn end(&self, pane: &str, id: u64, has_failed: bool, bytes: usize) {
        self.change(pane, id, |call| {
            call.bytes = Some(bytes);
            // Why there was no yes says more than that it failed.
            if matches!(call.outcome, Outcome::Running | Outcome::Asking) {
                call.outcome = if has_failed { Outcome::Failed } else { Outcome::Done };
            }
        });
    }

    pub(crate) fn given_up(&self, pane: &str, id: u64) {
        self.change(pane, id, |call| call.outcome = Outcome::GivenUp);
    }

    pub(crate) fn of(&self, pane: &str) -> Vec<Logged> {
        lock(&self.0).panes.get(pane).into_iter().flatten().cloned().collect()
    }

    pub(crate) fn forget(&self, pane: &str) {
        lock(&self.0).panes.remove(pane);
    }

    fn change(&self, pane: &str, id: u64, change: impl FnOnce(&mut Logged)) {
        let mut state = lock(&self.0);
        let calls = state.panes.get_mut(pane);
        if let Some(call) = calls.and_then(|calls| calls.iter_mut().find(|call| call.id == id)) {
            change(call);
        }
    }
}

fn masked(arguments: &Map<String, Value>) -> String {
    let shown = |(name, value): (&String, &Value)| {
        let text = match value {
            _ if is_secret(name) => MASK.to_owned(),
            Value::String(text) => excerpt(text, LONGEST),
            other => excerpt(&other.to_string(), LONGEST),
        };
        format!("{}: {}", displayed(&excerpt(name, 64)), text.replace('\n', " "))
    };
    // As many as a tool may have, and more than any does.
    arguments.iter().take(50).map(shown).collect::<Vec<_>>().join(", ")
}
