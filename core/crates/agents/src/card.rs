//! A tab as the list of all agents shows it: what its agent does, where, and which
//! comes first.

use std::cmp::Reverse;
use std::time::Instant;

pub use overterm_activity::agent::Agent;
pub use overterm_usage::doing::Doing;

use crate::attention::{Attention, Counts, Mark, waited};
use crate::question::Question;

/// The agents whose log says what they do. Of the others the screen does.
pub fn log_of(agent: Agent) -> Option<overterm_usage::Agent> {
    match agent {
        Agent::Claude => Some(overterm_usage::Agent::Claude),
        Agent::Codex => Some(overterm_usage::Agent::Codex),
        Agent::Opencode | Agent::Pi | Agent::Gemini => None,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Card {
    pub title: String,
    /// The one that runs in the tab, or that it was opened for.
    pub agent: Option<Agent>,
    pub is_running: bool,
    pub attention: Attention,
    /// Where the agent works; without one, where the tab is.
    pub folder: Option<String>,
    pub branch: Option<String>,
    pub pull_request: Option<u64>,
    pub panes: usize,
    pub doing: Option<Doing>,
    /// The last lines of its pane, where its log says nothing.
    pub screen: Vec<String>,
    /// What it asks there, while it waits.
    pub question: Option<Question>,
    /// What the tab was opened for.
    pub task: Option<String>,
    /// What its agent says of itself.
    pub status: Option<String>,
    /// What it uses, in the words of who counts it: `CPU 12%, memory 340 MB`.
    pub uses: Option<String>,
    /// So many processes of an agent that ended here still run.
    pub left_behind: usize,
}

/// Where a card stands: who waits first, the longest before the others; then what
/// failed, who works, what is done, an agent at rest, and a tab without one. Two
/// that are alike stay as their tabs are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place(u8, Option<Reverse<std::time::Duration>>);

impl Card {
    pub fn place(&self, now: Instant) -> Place {
        let rank = match self.attention.mark() {
            Mark::Waiting => 0,
            Mark::Failed => 1,
            _ if self.attention.is_working() => 2,
            Mark::Done => 3,
            Mark::None if self.agent.is_some() => 4,
            Mark::None => 5,
        };
        let since = self.attention.waiting_since().filter(|_| rank == 0);
        Place(rank, since.map(|it| Reverse(now.saturating_duration_since(it))))
    }

    /// Whether it shows the end of its pane, for nothing else says what it does:
    /// the agent keeps no log that is read, or none was found that is its own.
    pub fn shows_screen(&self) -> bool {
        self.agent.is_some() && self.doing.as_ref().is_none_or(Doing::is_empty)
    }

    /// What it says over those lines: that they are not the session.
    pub fn note(&self) -> Option<String> {
        let agent = self.agent.filter(|_| self.shows_screen())?;
        let name = agent.name();
        let why = match log_of(agent) {
            // None was found, or nobody can say which of several is its own.
            Some(_) => format!("Which {name} session is its own isn't known"),
            None => format!("{name}'s session isn't read here"),
        };
        Some(match self.screen.is_empty() {
            true => format!("{why}, and its screen shows nothing yet"),
            false => format!("{why}: the last lines on its screen"),
        })
    }

    /// All of it in sentences, for who hears it: no colour, no picture.
    pub fn spoken(&self, now: Instant) -> String {
        const SCREEN: usize = 400;
        let Self { attention, title, .. } = self;
        let mark = attention.mark();
        let (is_working, state) = (attention.is_working(), attention.state().to_lowercase());
        let state = match self.agent {
            Some(agent) if self.is_running || is_working || mark != Mark::None => {
                format!("{}, {state}", agent.name())
            }
            Some(agent) => format!("{}, not running", agent.name()),
            None if is_working && mark == Mark::None => "shell, a command is running".into(),
            None => format!("shell, {state}"),
        };
        let mut said = vec![format!("{title}, {state}")];
        said.extend(self.task.as_ref().map(|it| format!("Task: {}", gist(it))));
        if matches!(mark, Mark::Waiting | Mark::Failed) {
            said.extend(attention.words().map(gist));
        }
        let since = attention.waiting_since().filter(|_| mark == Mark::Waiting);
        said.extend(since.map(|it| waited(now.saturating_duration_since(it))));
        said.extend(self.question.as_ref().map(|it| {
            let choices: Vec<&str> = it.choices.iter().map(|it| it.label.as_str()).collect();
            format!("It asks: {}; answers {}", gist(&it.text), choices.join(", "))
        }));
        said.extend(self.status.clone());
        said.extend(self.whereabouts());
        said.extend(self.session());
        if self.shows_screen() {
            said.extend(self.note());
            let lines: Vec<&str> =
                self.screen.iter().map(|it| it.trim()).filter(|it| !it.is_empty()).collect();
            if !lines.is_empty() {
                said.push(format!("Its screen: {}", cut(&lines.join(" / "), SCREEN)));
            }
        }
        said.extend(self.uses.clone());
        if self.left_behind > 0 {
            said.push(format!("left {} behind", self.left_behind));
        }
        said.join(". ")
    }

    fn whereabouts(&self) -> Option<String> {
        let folder = self.folder.as_deref().map(|it| it.trim_end_matches(['/', '\\']));
        let folder = folder.map(|it| it.rsplit(['/', '\\']).next().unwrap_or(it));
        let words = [
            folder.filter(|it| !it.is_empty()).map(|it| format!("in {it}")),
            self.branch.as_ref().map(|it| format!("on {it}")),
            self.pull_request.map(|it| format!("pull request {it}")),
            (self.panes > 1).then(|| format!("{} panes", self.panes)),
        ];
        let words: Vec<String> = words.into_iter().flatten().collect();
        (!words.is_empty()).then(|| words.join(" "))
    }

    fn session(&self) -> Vec<String> {
        let Some(doing) = &self.doing else { return Vec::new() };
        let now = match (&doing.question, &doing.tool) {
            // The screen's own question has its answers with it.
            (Some(question), _) if self.question.is_none() => {
                Some(format!("It asks: {}", gist(&question.text)))
            }
            (_, Some(tool)) => Some(format!("Now: {}", gist(&tool.words))),
            _ => doing.reply.as_ref().map(|it| format!("It said: {}", gist(it))),
        };
        let asked = doing.request.as_ref().map(|it| format!("You asked: {}", gist(it)));
        doing.title.as_deref().map(gist).into_iter().chain(asked).chain(now).collect()
    }
}

/// `1 waiting · 2 working · 3 agents · 5 tabs`.
pub fn summary(cards: &[Card]) -> String {
    let mut parts = Counts::of(cards.iter().map(|it| it.attention.mark())).parts();
    let working = cards.iter().filter(|it| it.attention.is_working()).count();
    if working > 0 {
        parts.push(format!("{working} working"));
    }
    let agents = cards.iter().filter(|it| it.agent.is_some()).count();
    for (count, one) in [(agents, "agent"), (cards.len(), "tab")] {
        parts.push(format!("{count} {one}{}", if count == 1 { "" } else { "s" }));
    }
    parts.join(" · ")
}

/// A text on one line and without Markdown's marks: a card says what it is about.
pub fn flat(text: &str) -> String {
    let text = text.replace("**", "").replace('`', "").replace(['\r', '\n'], " ");
    text.trim().to_owned()
}

/// The beginning of a long one.
fn gist(text: &str) -> String {
    const LONGEST: usize = 160;
    cut(&flat(text), LONGEST)
}

fn cut(text: &str, most: usize) -> String {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", &text[..at]),
        None => text.to_owned(),
    }
}
