//! What a session is doing now, for a card of it: what was asked of it last,
//! what it said, the tool that it called since, the question that it waits
//! with, and how full its model's memory is.
//!
//! All of that is at the end of its log, which is read backwards until enough
//! is found, and after that only where it grew: a card is looked at every two
//! seconds, and a log has gigabytes.
//!
//! What is in a log somebody else may have written: a page that the agent read,
//! a file's name. Before it is on a screen it loses what can't be seen in it
//! and what looks like a credential. A folder isn't words for a screen: it is
//! as the log has it, to be compared.

pub(crate) mod claude;
pub(crate) mod codex;
#[cfg(test)]
mod tests;
pub(crate) mod turns;

use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

use jiff::Timestamp;
use overterm_masking::excerpt;
use serde_json::Value;

use crate::lines::{self, Ended, Sizes};
use crate::moment;
use crate::plain::plain;
use crate::scan::{Listed, Stamp, mark};
use crate::spending::Agent;

use turns::Turns;
pub use turns::{Page, Turn, Who, page};

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Doing {
    /// What the person calls the session, else what Claude Code does.
    pub title: Option<String>,
    /// What the person asked last. A command as it is typed: `/release 2.1`.
    pub request: Option<String>,
    /// What the agent said last.
    pub reply: Option<String>,
    /// What it called since it said that, or was asked something.
    pub tool: Option<Tool>,
    /// What it asks, while nobody has answered. Whether a tool may run it asks
    /// on its screen only.
    pub question: Option<Question>,
    pub context: Option<Context>,
    /// Claude Code writes it down; Codex only where it was when it began.
    pub branch: Option<String>,
    pub folder: Option<String>,
    /// When somebody wrote to the log last.
    pub updated: Option<Timestamp>,
}

impl Doing {
    /// Nothing that a card could say.
    pub fn is_empty(&self) -> bool {
        let Self { title, request, reply, tool, question, .. } = self;
        [title, request, reply].iter().all(|it| it.is_none())
            && tool.is_none()
            && question.is_none()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tool {
    /// `Bash: make test`.
    pub words: String,
    /// Nothing came back from it yet: it works, or it waits to be allowed. When
    /// something did, the agent thinks.
    pub is_running: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Question {
    pub text: String,
    pub choices: Vec<String>,
    /// So many more are asked with it.
    pub others: usize,
}

impl Question {
    fn as_said(&self) -> String {
        let choices = self.choices.iter().map(|choice| format!("\n- {choice}"));
        self.text.clone() + &choices.collect::<String>()
    }
}

/// What the last request sent to the model, which is all that it knows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Context {
    pub tokens: u64,
    /// So much would fit. Claude Code's log doesn't say it.
    pub window: Option<u64>,
}

/// The logs that somebody asked for, and what is known of each.
#[derive(Default)]
pub struct Sessions {
    known: HashMap<PathBuf, Known>,
    wanted: Wanted,
    /// So many bytes were read.
    bytes: u64,
}

struct Known {
    stamp: Stamp,
    /// Read up to here: the end of its last whole line.
    covered: u64,
    /// Of the bytes before `covered`: is it still the same file?
    mark: u64,
    seen: Seen,
}

/// So far back it is read the first time. An agent that works for hours says
/// little and what was asked of it is a long way up.
const FARTHEST: u64 = 8 << 20;
/// A title is written again and again, or never: it isn't looked for as long.
const FOR_A_TITLE: u64 = 512 << 10;

/// How much of a session has to be known.
#[derive(Debug, Clone, Copy, Default)]
enum Wanted {
    #[default]
    All,
    /// What it is called and what was asked last: a row in a list of them.
    Name,
}

impl Wanted {
    /// Whether `read` bytes from the end were enough.
    fn is_in(self, seen: &Seen, agent: Agent, read: u64) -> bool {
        // Codex's log has none.
        let may_have_a_title = agent == Agent::Claude && read < FOR_A_TITLE;
        let has_rest = match self {
            Self::All => seen.has_all_but_a_title(),
            Self::Name => seen.request.is_some(),
        };
        read >= FARTHEST || has_rest && (seen.has_title() || !may_have_a_title)
    }
}

impl Sessions {
    /// Those that only have to be told apart: less of each log is read.
    pub(crate) fn by_name() -> Self {
        Self { wanted: Wanted::Name, ..Self::default() }
    }

    /// `None` when there is no such log, or none that can be read. One that
    /// can't be read any more is as it was. It asks the disk: not for a thread
    /// that draws.
    pub fn doing(&mut self, agent: Agent, log: &Path, cancel: &AtomicBool) -> Option<Doing> {
        let Some(listed) = Listed::at(log.to_owned()) else {
            self.known.remove(log);
            return None;
        };
        if self.known.get(log).is_none_or(|known| known.stamp != listed.stamp) {
            // Told to stop, or somebody cuts it short: the next time.
            let _ = self.read(agent, log, cancel);
        }
        let known = self.known.get(log)?;
        let updated = known.stamp.modified().map(moment::at);
        Some(Doing { updated, ..known.seen.doing() })
    }

    /// Of those that nobody asks for any more nothing has to be known.
    pub fn forget_all_but<'a>(&mut self, logs: impl IntoIterator<Item = &'a Path>) {
        let asked: HashSet<&Path> = logs.into_iter().collect();
        self.known.retain(|log, _| asked.contains(log.as_path()));
    }

    /// So many bytes were read in all.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// Whether all of a log is looked at when nothing is found in it.
    pub(crate) fn is_read_whole(size: u64) -> bool {
        size <= FARTHEST
    }

    fn read(&mut self, agent: Agent, log: &Path, cancel: &AtomicBool) -> io::Result<()> {
        let mut file = File::open(log)?;
        // Of the file that is read, which may not be the one that was listed.
        let stamp = Stamp::of(&file.metadata()?);
        let known = self.known.get(log).filter(|known| {
            known.covered <= stamp.size
                && mark(&mut file, known.covered).is_ok_and(|mark| mark == known.mark)
        });
        let covered = known.map_or(0, |known| known.covered);
        let sizes = Sizes { step: 128 << 10, ..Sizes::default() };
        let end = lines::last_end(&mut file, covered..stamp.size, sizes)?;
        let take = line_of(agent);
        let mut seen = Seen::default();
        let mut floor = end;
        let ended =
            lines::backwards(&mut file, covered..end, sizes, cancel, &mut 0, |at, line| {
                take(&mut seen, line);
                floor = at;
                match self.wanted.is_in(&seen, agent, end - at) {
                    true => ControlFlow::Break(()),
                    false => ControlFlow::Continue(()),
                }
            })?;
        self.bytes += end - floor;
        match ended {
            Ended::Cancelled => return Ok(()),
            // Between this and what is known there may be anything.
            Ended::Enough => seen.is_settled = true,
            Ended::Beginning => {}
        }
        if let Some(known) = known {
            if seen.is_command_its_own {
                // The command was taken for something asked.
                self.known.remove(log);
                return self.read(agent, log, cancel);
            }
            seen = seen.after(&known.seen);
        }
        seen.answered = HashSet::new();
        let mark = mark(&mut file, end)?;
        self.known.insert(log.to_owned(), Known { stamp, covered: end, mark, seen });
        Ok(())
    }
}

/// What was asked first, of a log that is too long to look for what was asked last.
pub(crate) fn first_request(agent: Agent, log: &Path) -> Option<String> {
    const BEGINNING: u64 = 16 << 20;
    let mut seen = Seen::default();
    // What was read before an error is as good.
    let _ = lines::forwards(File::open(log).ok()?, BEGINNING, |line| {
        line_of(agent)(&mut seen, line);
        // That it was Claude Code's own command only the next line would say.
        match seen.request.take_if(|text| text.starts_with('/')) {
            None if seen.request.is_some() => ControlFlow::Break(()),
            _ => ControlFlow::Continue(()),
        }
    });
    seen.request
}

/// What takes a line of the agent's log in.
fn line_of(agent: Agent) -> fn(&mut Seen, &[u8]) {
    match agent {
        Agent::Claude => claude::take,
        Agent::Codex => codex::take,
    }
}

/// What some of a log's lines said, from the last one up: the first that says a
/// thing is the one that counts.
#[derive(Debug, Clone, Default)]
struct Seen {
    /// The person's own name for it.
    name: Option<String>,
    title: Option<String>,
    request: Option<String>,
    reply: Option<String>,
    /// `Some(None)`: it was emptied, and nothing was sent since.
    context: Option<Option<Context>>,
    branch: Option<String>,
    folder: Option<String>,
    /// The newest first; of those that were answered only the newest.
    calls: Vec<Call>,
    /// The calls whose answers stand here, and they are further up.
    answered: HashSet<String>,
    /// It said something, or something was asked of it. What it called before
    /// that is over.
    is_settled: bool,
    /// Claude Code's own answer to a command stands below it.
    is_command_its_own: bool,
    /// All that was said, for whoever reads it back.
    turns: Option<Turns>,
}

#[derive(Debug, Clone)]
struct Call {
    id: String,
    what: What,
    is_answered: bool,
}

#[derive(Debug, Clone)]
enum What {
    /// Its words.
    Tool(String),
    Question(Question),
}

/// So many calls may be under way at once.
const CALLS: usize = 64;

impl Seen {
    fn asked(&mut self, text: &str, by: Who) {
        self.turn(by, text);
        self.is_settled = true;
        if self.request.is_none() {
            self.request = shown(text, 400);
        }
    }

    fn said(&mut self, text: &str) {
        self.turn(Who::Agent, text);
        if self.reply.is_none() {
            self.reply = shown(text, 400);
        }
        self.is_settled |= self.reply.is_some();
    }

    fn called(&mut self, id: &str, what: What) {
        match &what {
            What::Tool(words) => self.turn(Who::Tool, words),
            What::Question(question) => self.turn(Who::Agent, &question.as_said()),
        }
        if !self.is_settled {
            let is_answered = self.answered.contains(id);
            self.calls.push(Call { id: id.to_owned(), what, is_answered });
            self.forget_what_is_over();
        }
    }

    fn answered(&mut self, id: &str) {
        if !self.is_settled && !id.is_empty() {
            self.answered.insert(id.to_owned());
        }
    }

    fn sent(&mut self, context: Option<Context>) {
        self.context.get_or_insert(context);
    }

    fn ran_in(&mut self, folder: &str) {
        if self.folder.is_none() && crate::place::is_whole(folder) {
            self.folder = Some(folder.to_owned());
        }
    }

    fn turn(&mut self, who: Who, text: &str) {
        if let Some(turns) = &mut self.turns {
            turns.add(who, text);
        }
    }

    fn has_title(&self) -> bool {
        self.name.is_some() || self.title.is_some()
    }

    fn has_all_but_a_title(&self) -> bool {
        self.request.is_some()
            && self.reply.is_some()
            && self.context.is_some()
            && self.folder.is_some()
    }

    /// With what stood above it.
    fn after(mut self, above: &Seen) -> Seen {
        let or = |here: Option<String>, above: &Option<String>| here.or_else(|| above.clone());
        self.name = or(self.name, &above.name);
        self.title = or(self.title, &above.title);
        self.request = or(self.request, &above.request);
        self.reply = or(self.reply, &above.reply);
        self.branch = or(self.branch, &above.branch);
        self.folder = or(self.folder, &above.folder);
        self.context = self.context.or(above.context);
        if !self.is_settled {
            let answered = &self.answered;
            self.calls.extend(above.calls.iter().cloned().map(|call| {
                let is_answered = call.is_answered || answered.contains(&call.id);
                Call { is_answered, ..call }
            }));
            self.is_settled = above.is_settled;
            self.forget_what_is_over();
        }
        self
    }

    fn forget_what_is_over(&mut self) {
        let mut place = 0;
        self.calls.retain(|call| {
            place += 1;
            place == 1 || !call.is_answered
        });
        self.calls.truncate(CALLS);
    }

    fn doing(&self) -> Doing {
        let question = self.calls.iter().find_map(|call| match &call.what {
            What::Question(question) if !call.is_answered => Some(question.clone()),
            _ => None,
        });
        let mut tools = self.calls.iter().filter_map(|call| match &call.what {
            What::Tool(words) => Some((words, !call.is_answered)),
            What::Question(_) => None,
        });
        let tool = tools.clone().find(|(_, is_running)| *is_running).or_else(|| tools.next());
        Doing {
            title: self.name.clone().or_else(|| self.title.clone()),
            request: self.request.clone(),
            reply: self.reply.clone(),
            tool: tool.map(|(words, is_running)| Tool { words: words.clone(), is_running }),
            question,
            context: self.context.flatten(),
            branch: self.branch.clone(),
            folder: self.folder.clone(),
            updated: None,
        }
    }
}

/// `text` as it may be on a screen, on one line. `None`: there is nothing to
/// see in it. What can't be seen goes first, for it may stand in a password.
pub(crate) fn shown(text: &str, most: usize) -> Option<String> {
    Some(excerpt(&plain(text), most)).filter(|text| !text.is_empty())
}

/// A tool by its name and, of what it was given, what says most: the first line
/// of it.
fn tool(name: &str, detail: Option<&str>) -> What {
    let detail = detail.and_then(|it| it.trim().lines().next());
    let words = detail.map_or_else(|| name.to_owned(), |detail| format!("{name}: {detail}"));
    What::Tool(shown(&words, 160).unwrap_or_else(|| "a tool".to_owned()))
}

/// Both agents ask in the same way: up to four questions, each with a few
/// choices.
fn question(given: &Value) -> Option<What> {
    let questions = given["questions"].as_array()?;
    let texts = questions.iter().filter_map(|it| Some((it, shown(it["question"].as_str()?, 400)?)));
    let (first, text) = texts.clone().next()?;
    let choices = first["options"].as_array().into_iter().flatten();
    Some(What::Question(Question {
        text,
        choices: choices.filter_map(|it| shown(it["label"].as_str()?, 80)).take(16).collect(),
        others: texts.count() - 1,
    }))
}
