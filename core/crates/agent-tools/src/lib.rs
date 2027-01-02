//! What an agent tells and asks the person of itself, as tools for
//! [`overterm_bridge`]: a line of what it is doing (`set_status`), and a question with
//! two to four answers (`ask_user`). And what it may ask of the computer: [`activity`]
//! and [`disk`]; and where its task stands in git and on GitHub: [`git`]. And a second agent,
//! which it only proposes: [`task`].
//!
//! Every word of the first two is the agent's own. It is shown as such
//! ([`overterm_agents::told`]), and nothing it says runs or presses anything.

pub mod activity;
pub mod disk;
pub mod git;
pub mod task;

use std::sync::Arc;
use std::time::Instant;

use overterm_agents::told::{ALREADY_ASKING, Asked, DISMISSED, Line, NOT_NOW};
use overterm_bridge::{Answer, Bridge, Feature, Kind, NoYes, Plan, Question, Tool, ToolError, Why};
use serde_json::{Value, json};

/// What only the app can do. It is called on a thread of the bridge's, and answers at
/// once.
pub trait Host: Send + Sync + 'static {
    /// Whether the person sees an agent's line anywhere. While he doesn't, agents
    /// aren't given the tool: it tells them that he does.
    fn shows_lines(&self) -> bool;

    /// The agent of `pane` says this now; `None`: nothing any more. False: no window
    /// has that pane.
    fn says(&self, pane: &str, line: Option<Line>) -> bool;
}

const OFF: &str = "Status lines and questions to the person are off — Settings ▸ Agents.";
const UNSEEN: &str = "Overterm doesn't show status lines yet.";
const NOWHERE: &str = "These tools answer for the Overterm pane you run in, and this call came from a pane no window has.";

const STATUS: &str = "Sets your tab's one-line status (at most 140 characters), shown to the person as your words on your card in the Agents overview and in your tab's tooltip. An empty text clears it.";
const ASK: &str = "Asks the person a question and waits for their answer: an Inbox card (or a sheet on your tab when they are looking at it) with a button for each choice and Not Now. Returns the choice pressed. One question at a time per pane.";

const ABOUT_STATUS: &str = "set_status sets one short line about what you are doing now, shown on your tab's card and tooltip as your words — set it when your task changes, clear it with an empty text. ";
const ABOUT_ASKING: &str = "ask_user asks the person a question with 2 to 4 short choices and waits (up to 10 minutes) for the one they press; use it only for a decision you can't make yourself, never for a write another tool already asks about.";

/// The tools. `on` is the setting `agents.coordination`.
pub fn feature(host: Arc<dyn Host>, on: impl Fn() -> bool + Send + Sync + 'static) -> Feature {
    let (shows, tells) = (host.clone(), host.clone());
    let status = Tool::shows("set_status", STATUS, status_schema(), move |call| {
        let missing = || ToolError::arguments("set_status needs “text” (empty clears).");
        let line = Line::new(call.text("text").ok_or_else(missing)?, Instant::now());
        let said = match &line {
            Some(line) => format!("Status set: “{}”.", line.text),
            None => "Status cleared.".to_owned(),
        };
        if tells.says(call.pane(), line) {
            Ok(Answer::text(said))
        } else {
            Err(ToolError::refused(NOWHERE))
        }
    });
    let ask = Tool::changes("ask_user", ASK, ask_schema(), |call| {
        let asked = Asked::read(call.arguments()).map_err(ToolError::arguments)?;
        let choices = asked.choices.clone();
        let answer = match call.ask(question(asked)) {
            Ok(yes) => {
                let chosen = choices.get(yes.choice().map_or(0, |other| other + 1));
                Answer::text(chosen.map_or(DISMISSED.to_owned(), |it| Asked::answered(it)))
            }
            Err(no) => unanswered(no)?,
        };
        // Nothing is left to do: that was all of it.
        Ok(Plan::only_reads(move |_| Ok(answer)))
    });
    Feature::new("Status and questions", on, OFF)
        .instructions_now(move || {
            let status = if host.shows_lines() { ABOUT_STATUS } else { "" };
            format!("Coordination with the person (Overterm): {status}{ABOUT_ASKING}")
        })
        .tool(status.when(move || shows.shows_lines(), UNSEEN))
        .tool(ask)
}

/// Tools as the crate that answers them lists them: name, description and arguments. A
/// feature is made once for the app and its words are as long there as that is.
fn worded(all: Vec<Value>) -> impl Iterator<Item = (&'static str, &'static str, Value)> {
    all.into_iter().map(|mut tool| {
        let word = |key: &str| -> &'static str {
            tool[key].as_str().unwrap_or_default().to_owned().leak()
        };
        let (name, description) = (word("name"), word("description"));
        (name, description, tool["inputSchema"].take())
    })
}

/// That it is a question the app says in its own words. The agent's stand below, where
/// it is said whose they are; each of its answers is a button.
fn question(asked: Asked) -> Question {
    let mut choices = asked.choices.into_iter();
    let first = choices.next().unwrap_or_default();
    let mut question = Question::new("The agent asks you a question", "", first);
    question.kind = Kind::Question;
    question.choices = choices.collect();
    question.cancel = NOT_NOW.to_owned();
    question.words = Some(asked.text);
    question.at_most(1, ALREADY_ASKING)
}

/// That the person didn't choose is an answer too, and no failure.
fn unanswered(no: NoYes) -> Result<Answer, ToolError> {
    match no.why {
        Why::Declined => Ok(Answer::text(DISMISSED)),
        Why::Unanswered => {
            let minutes = Bridge::WAITS.as_secs() / 60;
            Err(ToolError::refused(Asked::timed_out(&format!("{minutes} minutes"))))
        }
        Why::Closed | Why::GivenUp | Why::TooMany => Err(no.into()),
    }
}

fn status_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "text": {"type": "string", "description": "What you are doing now, in a few words."},
        },
        "required": ["text"],
    })
}

fn ask_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "question": {
                "type": "string",
                "description":
                    "The question, with what the person needs to decide it (at most 1,000 characters).",
            },
            "choices": {
                "type": "array",
                "items": {"type": "string"},
                "minItems": 2,
                "maxItems": 4,
                "description": "2 to 4 short answers (at most 60 characters each), each a button.",
            },
        },
        "required": ["question", "choices"],
    })
}

#[cfg(test)]
mod tests;
