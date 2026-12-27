//! What an agent's logs say was used, reply by reply.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::moment;
use crate::scan::{Listed, Reply as Stored};
use crate::tokens::Tokens;

/// Whose logs they are.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude",
            Self::Codex => "Codex",
        }
    }
}

/// A file that an agent writes a session into.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Log {
    /// Whose it is. An agent that was started by another belongs to the session
    /// that it was started in.
    pub session: String,
    /// Where it runs, as the agent wrote it down.
    pub folder: Option<String>,
    pub path: PathBuf,
}

/// One answer of a model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reply<'a> {
    pub at: Timestamp,
    /// `None`: the log doesn't say.
    pub model: Option<&'a str>,
    pub tokens: Tokens,
    pub log: &'a Log,
}

/// All the replies since a time, each of them once.
#[derive(Debug, Clone)]
pub struct Spending {
    pub agent: Agent,
    logs: Vec<Log>,
    models: Vec<String>,
    /// And the place of its log.
    replies: Vec<(Stored, u32)>,
    pub missing: Missing,
}

/// Why there may be more than was found.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Missing {
    /// It was told to stop.
    pub is_cancelled: bool,
    pub logs: Vec<Unread>,
}

/// A log that may have more than is known of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Unread {
    pub(crate) file: Listed,
    pub why: Why,
    /// Whose it is, when its name says it.
    pub session: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Why {
    Unreadable,
    /// Codex does so with its older ones, when it is told to.
    Compressed,
}

impl Unread {
    pub fn path(&self) -> &Path {
        &self.file.path
    }
}

impl Missing {
    pub fn is_empty(&self) -> bool {
        !self.is_cancelled && self.logs.is_empty()
    }

    pub fn count(&self, why: Why) -> usize {
        self.logs.iter().filter(|log| log.why == why).count()
    }
}

impl Spending {
    pub fn replies(&self) -> impl ExactSizeIterator<Item = Reply<'_>> {
        self.replies.iter().map(|(reply, log)| Reply {
            at: moment::at(reply.at),
            model: reply.model_in(&self.models),
            tokens: reply.tokens(),
            log: &self.logs[*log as usize],
        })
    }

    pub(crate) fn logs(&self) -> &[Log] {
        &self.logs
    }

    /// The replies, each with the place of its log.
    pub(crate) fn numbered(&self) -> impl Iterator<Item = (u32, Reply<'_>)> {
        self.replies.iter().map(|(_, log)| *log).zip(self.replies())
    }

    pub fn tokens(&self) -> Tokens {
        self.replies.iter().map(|(reply, _)| reply.tokens()).sum()
    }
}

/// Puts a spending together.
pub(crate) struct Gathering {
    since: u32,
    now: u32,
    found: Spending,
    /// Where a reply is in `found`, by its id. A log may be the copy of another:
    /// a session that was forked, one that was set aside.
    places: HashMap<u64, u32>,
}

impl Gathering {
    pub fn new(agent: Agent, since: Timestamp, now: Timestamp) -> Self {
        let (since, now) = (moment::seconds(since), moment::seconds(now));
        let missing = Missing::default();
        let (logs, models, replies) = (Vec::new(), Vec::new(), Vec::new());
        let found = Spending { agent, logs, models, replies, missing };
        Self { since, now, found, places: HashMap::new() }
    }

    /// The replies of the next log. Of one that is in two the first keeps it.
    /// `log` is asked only when there is something for it.
    pub fn add(&mut self, replies: impl Iterator<Item = Stored>, log: impl FnOnce() -> Log) {
        let number = self.found.logs.len() as u32;
        for mut reply in replies {
            // The clock was wrong then, or it is now. It was used, and today.
            reply.at = reply.at.min(self.now);
            let new = self.found.replies.len() as u32;
            let place = *self.places.entry(reply.id).or_insert(new);
            if place == new {
                self.found.replies.push((reply, number));
            } else {
                self.found.replies[place as usize].0.merge(&reply);
            }
        }
        if self.found.replies.last().is_some_and(|(_, last)| *last == number) {
            self.found.logs.push(log());
        }
    }

    /// A reply that began before the time that was asked for isn't in it, even
    /// when a part of it came later.
    pub fn done(mut self, models: &[String], missing: Missing) -> Spending {
        self.found.replies.retain(|(reply, _)| reply.at >= self.since);
        Spending { models: models.to_vec(), missing, ..self.found }
    }
}
