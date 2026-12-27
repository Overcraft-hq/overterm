//! What an agent's logs say was used, reply by reply.

use std::collections::HashMap;
use std::path::PathBuf;

use jiff::Timestamp;

use crate::moment;
use crate::scan::Reply as Stored;
use crate::tokens::Tokens;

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
#[derive(Debug, Clone, Default)]
pub struct Spending {
    logs: Vec<Log>,
    models: Vec<String>,
    /// And the place of its log.
    replies: Vec<(Stored, u32)>,
    pub missing: Missing,
}

/// Why there may be more than was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Missing {
    /// It was told to stop.
    pub is_cancelled: bool,
    /// Logs that couldn't be read.
    pub unreadable: usize,
    /// Codex's logs that it has compressed. It does so only when it is told to.
    pub compressed: usize,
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
    pub fn new(since: Timestamp, now: Timestamp) -> Self {
        let (since, now) = (moment::seconds(since), moment::seconds(now));
        Self { since, now, found: Spending::default(), places: HashMap::new() }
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
