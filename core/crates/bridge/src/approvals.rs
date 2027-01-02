//! The one place where a person is asked for a yes. A call's thread waits here;
//! the window shows what waits ([`Request`]) and gives the answer.

use std::collections::HashSet;
use std::fmt;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant, SystemTime};

use overterm_settings::visible::{displayed, displayed_lines};

use crate::bridge::Host;
use crate::lock;
use crate::stop::Stop;
use crate::tool::ToolError;

/// What kind of thing is asked, for how it is shown.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Kind {
    /// Whether something may be done.
    #[default]
    Write,
    /// An agent's own question, whose words are the agent's.
    Question,
    /// Work handed back to the person, on a page of the app's.
    HandBack,
    /// Something it would show: a card, never a sheet, which would take the
    /// keyboard.
    Show,
    /// A task it proposes.
    Task,
}

/// What a person is asked. The words are the app's: what an agent wrote belongs
/// in [`words`](Self::words), where it is said to be the agent's.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Question {
    pub kind: Kind,
    pub title: String,
    /// What is changed, on a line of its own: a context and its namespace.
    pub scope: Option<String>,
    pub production: bool,
    pub detail: String,
    /// What says yes.
    pub button: String,
    /// More ways to say yes, each its own button.
    pub choices: Vec<String>,
    /// What says no.
    pub cancel: String,
    /// The name that has to be typed for a yes.
    pub typed_name: Option<String>,
    /// What is done can't be had back: Return doesn't say yes.
    pub destroys: bool,
    /// Drawn as grave.
    pub critical: bool,
    pub words: Option<String>,
    declined: Option<String>,
    most: Option<(usize, String)>,
}

impl Question {
    pub fn new(
        title: impl Into<String>,
        detail: impl Into<String>,
        button: impl Into<String>,
    ) -> Self {
        Self {
            title: title.into(),
            detail: detail.into(),
            button: button.into(),
            cancel: "Cancel".into(),
            ..Self::default()
        }
    }

    /// A yes needs this name typed.
    #[must_use]
    pub fn typed(self, name: impl Into<String>) -> Self {
        Self { typed_name: Some(name.into()), critical: true, ..self }
    }

    /// What an agent reads at a no, where the general sentence doesn't do.
    #[must_use]
    pub fn or_says(self, declined: impl Into<String>) -> Self {
        Self { declined: Some(declined.into()), ..self }
    }

    /// Not asked, and refused with `otherwise`, while `most` of its kind wait
    /// from the same pane.
    #[must_use]
    pub fn at_most(self, most: usize, otherwise: impl Into<String>) -> Self {
        Self { most: Some((most, otherwise.into())), ..self }
    }

    /// With every character of it in sight.
    fn shown(self) -> Self {
        let shown = |text: Option<String>| text.map(|text| displayed(&text));
        // A task's text is read whole, line by line, and goes to another agent as it is read.
        let words = match self.kind {
            Kind::Task => self.words.map(|words| displayed_lines(&words)),
            _ => shown(self.words),
        };
        Self {
            title: displayed(&self.title),
            scope: shown(self.scope),
            detail: displayed(&self.detail),
            button: displayed(&self.button),
            choices: self.choices.iter().map(|choice| displayed(choice)).collect(),
            words,
            ..self
        }
    }
}

/// A question that waits for its answer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub id: u64,
    pub pane: String,
    pub tool: &'static str,
    /// Who asks: the agent and its tab.
    pub asker: String,
    pub question: Question,
    pub asked: SystemTime,
}

/// What a person answers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reply {
    /// The first button, with what was typed (nothing where no name is asked).
    Yes(String),
    /// One of the [`choices`](Question::choices).
    Choice(usize),
    No,
}

/// Why an answer wasn't taken. The question still waits.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AnswerError {
    /// It was answered already, or nobody waits for it any more.
    Over,
    /// What was typed isn't the name.
    NotTheName,
    NoSuchChoice,
}

impl fmt::Display for AnswerError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Over => "nobody waits for this answer any more",
            Self::NotTheName => "what was typed isn't the name",
            Self::NoSuchChoice => "there is no such choice",
        })
    }
}

impl std::error::Error for AnswerError {}

/// A person's yes. Only the bridge makes one, so what a feature writes with can
/// ask for it and be sure that somebody was asked.
#[derive(Debug)]
pub struct Yes {
    choice: Option<usize>,
}

impl Yes {
    pub(crate) fn new(choice: Option<usize>) -> Self {
        Self { choice }
    }

    /// Which of the question's choices it was; `None`: its first button.
    pub fn choice(&self) -> Option<usize> {
        self.choice
    }
}

/// Why there was no yes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Declined,
    /// Nobody answered in time.
    Unanswered,
    /// The pane's tab was closed.
    Closed,
    /// The agent gave the call up.
    GivenUp,
    /// It wasn't asked: as many wait as may.
    TooMany,
}

/// There was no yes: nothing is to be done. `?` makes it what the agent reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoYes {
    pub why: Why,
    /// What the agent reads.
    pub said: String,
}

impl From<NoYes> for ToolError {
    fn from(no: NoYes) -> Self {
        Self::Refused(no.said)
    }
}

pub(crate) fn declined(tool: &str) -> String {
    format!(
        "The person declined {tool} in Overterm: nothing was done. Don't call it again for this unless the person asks you to — say what you wanted to do instead."
    )
}

pub(crate) const CLOSED: &str =
    "Its tab was closed in Overterm: nothing was done, and nothing it asks is shown any more.";

pub(crate) const GIVEN_UP: &str = "The call was given up: nothing was done.";

pub(crate) fn unanswered(limit: Duration) -> String {
    let time = match (limit.as_secs(), limit.as_secs() / 60) {
        (1, _) => "a second".to_owned(),
        (seconds, 0) => format!("{seconds} seconds"),
        (_, 1) => "a minute".to_owned(),
        (_, minutes) => format!("{minutes} minutes"),
    };
    format!(
        "Nobody answered in Overterm within {time}: nothing was done. Ask again if it is still needed."
    )
}

type Tell = Box<dyn FnOnce(Result<Yes, Why>) + Send>;

struct Waiting {
    request: Request,
    until: Instant,
    tell: Tell,
}

#[derive(Default)]
struct State {
    asked: u64,
    waiting: Vec<Waiting>,
    /// The panes whose tab was closed and may come back: there is nowhere to ask.
    closed: HashSet<String>,
}

pub(crate) struct Approvals {
    host: Arc<dyn Host>,
    /// How long a question waits.
    limit: Duration,
    state: Mutex<State>,
}

/// Who asks, for one question.
pub(crate) struct Asker<'a> {
    pub(crate) pane: &'a str,
    pub(crate) tool: &'static str,
    pub(crate) line: String,
    pub(crate) stop: &'a Stop,
}

impl Approvals {
    pub(crate) fn new(host: Arc<dyn Host>, limit: Duration) -> Self {
        Self { host, limit, state: Mutex::default() }
    }

    /// Asks, and waits on this thread for the answer.
    pub(crate) fn ask(
        self: &Arc<Self>,
        asker: Asker<'_>,
        question: Question,
    ) -> Result<Yes, NoYes> {
        let (tool, or_says) = (asker.tool, question.declined.clone());
        let stop = asker.stop.clone();
        let (tell, told) = mpsc::channel();
        let tell = Box::new(move |answer| {
            let _ = tell.send(answer);
        });
        let id = self.put(asker, question, tell)?;
        let approvals = self.clone();
        let _given_up = stop.on_press(move || {
            approvals.finish(id, Err(Why::GivenUp));
        });
        let answer = told.recv_timeout(self.limit).unwrap_or_else(|_| {
            self.finish(id, Err(Why::Unanswered));
            // This one's, or that of somebody who was quicker by a hair.
            told.recv().unwrap_or(Err(Why::Unanswered))
        });
        answer.map_err(|why| self.no(why, tool, or_says))
    }

    /// Puts a question that nobody waits for: at a yes `then` is done, on the
    /// thread that answers. A newer one of the same kind and pane takes its place.
    pub(crate) fn offer(
        &self,
        asker: Asker<'_>,
        question: Question,
        then: Box<dyn FnOnce(&Yes) + Send>,
    ) -> Result<(), NoYes> {
        let older: Vec<_> = {
            let of_pane = |one: &&Waiting| {
                one.request.pane == asker.pane && one.request.question.kind == question.kind
            };
            lock(&self.state).waiting.iter().filter(of_pane).map(|one| one.request.id).collect()
        };
        for id in older {
            self.finish(id, Err(Why::GivenUp));
        }
        let tell = Box::new(move |answer: Result<Yes, Why>| {
            if let Ok(yes) = answer {
                then(&yes);
            }
        });
        self.put(asker, question, tell).map(drop)
    }

    fn put(&self, asker: Asker<'_>, question: Question, tell: Tell) -> Result<u64, NoYes> {
        let id = {
            let mut state = lock(&self.state);
            if state.closed.contains(asker.pane) {
                return Err(self.no(Why::Closed, asker.tool, None));
            }
            if let Some((most, says)) = &question.most {
                let of_pane = |one: &&Waiting| {
                    one.request.pane == asker.pane && one.request.question.kind == question.kind
                };
                if state.waiting.iter().filter(of_pane).count() >= *most {
                    return Err(NoYes { why: Why::TooMany, said: says.clone() });
                }
            }
            state.asked += 1;
            let request = Request {
                id: state.asked,
                pane: asker.pane.to_owned(),
                tool: asker.tool,
                asker: asker.line,
                question: question.shown(),
                asked: SystemTime::now(),
            };
            let until = Instant::now() + self.limit;
            state.waiting.push(Waiting { request, until, tell });
            state.asked
        };
        self.host.questions_changed();
        Ok(id)
    }

    fn no(&self, why: Why, tool: &str, or_says: Option<String>) -> NoYes {
        let said = match why {
            Why::Declined => or_says.unwrap_or_else(|| declined(tool)),
            Why::Unanswered => unanswered(self.limit),
            Why::Closed => CLOSED.to_owned(),
            Why::GivenUp | Why::TooMany => GIVEN_UP.to_owned(),
        };
        NoYes { why, said }
    }

    /// What waits, the oldest first.
    pub(crate) fn waiting(&self) -> Vec<Request> {
        lock(&self.state).waiting.iter().map(|one| one.request.clone()).collect()
    }

    pub(crate) fn answer(&self, id: u64, reply: &Reply) -> Result<(), AnswerError> {
        let answer = {
            let state = lock(&self.state);
            let one = state.waiting.iter().find(|one| one.request.id == id);
            let question = &one.ok_or(AnswerError::Over)?.request.question;
            match reply {
                Reply::No => Err(Why::Declined),
                Reply::Choice(choice) if *choice >= question.choices.len() => {
                    return Err(AnswerError::NoSuchChoice);
                }
                // A name is asked for whichever way it is said.
                Reply::Choice(_) if question.typed_name.is_some() => {
                    return Err(AnswerError::NotTheName);
                }
                Reply::Choice(choice) => Ok(Yes::new(Some(*choice))),
                Reply::Yes(typed) => match &question.typed_name {
                    Some(name) if typed.trim() != name => return Err(AnswerError::NotTheName),
                    _ => Ok(Yes::new(None)),
                },
            }
        };
        self.finish(id, answer).then_some(()).ok_or(AnswerError::Over)
    }

    /// A pane's tab was closed. Until it is back it asks nothing.
    pub(crate) fn closed(&self, pane: &str) {
        let ids: Vec<_> = {
            let mut state = lock(&self.state);
            state.closed.insert(pane.to_owned());
            let own = state.waiting.iter().filter(|one| one.request.pane == pane);
            own.map(|one| one.request.id).collect()
        };
        for id in ids {
            self.finish(id, Err(Why::Closed));
        }
    }

    pub(crate) fn back(&self, pane: &str) {
        lock(&self.state).closed.remove(pane);
    }

    /// Nobody can hear an answer any more.
    pub(crate) fn end_all(&self) {
        for one in self.waiting() {
            self.finish(one.id, Err(Why::GivenUp));
        }
    }

    /// Ends what waits past its time with nobody waiting for it.
    pub(crate) fn expire(&self, now: Instant) {
        let ids: Vec<_> = {
            let state = lock(&self.state);
            let late = state.waiting.iter().filter(|one| one.until <= now);
            late.map(|one| one.request.id).collect()
        };
        for id in ids {
            self.finish(id, Err(Why::Unanswered));
        }
    }

    fn finish(&self, id: u64, answer: Result<Yes, Why>) -> bool {
        let one = {
            let mut state = lock(&self.state);
            let at = state.waiting.iter().position(|one| one.request.id == id);
            at.map(|at| state.waiting.remove(at))
        };
        let Some(one) = one else { return false };
        (one.tell)(answer);
        self.host.questions_changed();
        true
    }
}
