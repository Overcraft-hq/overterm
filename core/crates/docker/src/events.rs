//! What the engine said happened to its containers, kept as it came (Swift's
//! `DockerEventLog`, DOCK-G10): the events the model already listens to —
//! started, stopped, died, killed, health changed, out of memory, renamed —
//! for a container's and a project's Events tab, newest first. Memory only,
//! the last [`EventLog::CAPACITY`]; forgotten when the engine changes. An
//! event's attributes are its labels and more: only its name, compose
//! project and service, exit code, signal and health are kept, never the
//! rest.

use std::collections::VecDeque;

use jiff::Timestamp;

use crate::models::{Event, is_blank};

/// One event of a container's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    /// One more for each kept, from the log's start.
    pub id: u64,
    pub time: Timestamp,
    /// The container's ID.
    pub container: String,
    pub name: Option<String>,
    pub project: Option<String>,
    pub service: Option<String>,
    /// `start`, `die`, `health_status`…
    pub verb: String,
    /// What it says in words: "Died — exit 137".
    pub summary: String,
}

impl Entry {
    /// A container's event as an entry; None for anything else. `now` for
    /// one that says no time.
    pub fn of(event: &Event, id: u64, now: Timestamp) -> Option<Entry> {
        if event.kind != "container" {
            return None;
        }
        let attribute = |name: &str| attribute(event, name).map(str::to_owned);
        let time = match (event.time_nano, event.time) {
            (Some(nano), _) => Timestamp::from_nanosecond(i128::from(nano)).ok(),
            (None, Some(seconds)) => Timestamp::from_second(seconds).ok(),
            (None, None) => None,
        };
        Some(Entry {
            id,
            time: time.unwrap_or(now),
            container: event.actor.id.clone(),
            name: attribute("name"),
            project: attribute("com.docker.compose.project"),
            service: attribute("com.docker.compose.service"),
            verb: event.verb(),
            summary: summary(event),
        })
    }

    /// Died with an error, ran out of memory, turned unhealthy (Swift's
    /// `DockerEventsPane.failed`).
    pub fn failed(&self) -> bool {
        match self.verb.as_str() {
            "oom" => true,
            "die" => !self.summary.ends_with("exit 0"),
            "health_status" => self.summary.ends_with("unhealthy"),
            _ => false,
        }
    }
}

fn attribute<'a>(event: &'a Event, name: &str) -> Option<&'a str> {
    event.actor.attributes.as_ref()?.get(name).map(String::as_str)
}

/// The event in words, from the allow-listed attributes alone.
pub fn summary(event: &Event) -> String {
    let attribute = |name: &str| attribute(event, name);
    let verb = event.verb();
    let words = match verb.as_str() {
        "create" => "Created",
        "start" => "Started",
        "restart" => "Restarted",
        "stop" => "Stopped",
        "pause" => "Paused",
        "unpause" => "Unpaused",
        "destroy" => "Removed",
        "update" => "Settings changed",
        "oom" => "Ran out of memory",
        "die" => {
            let code = attribute("exitCode").map(|it| format!(" — exit {it}"));
            return format!("Died{}", code.unwrap_or_default());
        }
        "kill" => {
            let signal = attribute("signal").map(|it| format!(" — {it}"));
            return format!("Sent a signal{}", signal.unwrap_or_default());
        }
        "rename" => {
            let old = attribute("oldName")
                .map(|it| format!(" from {}", it.strip_prefix('/').unwrap_or(it)));
            return format!("Renamed{}", old.unwrap_or_default());
        }
        "health_status" => {
            // Split once at the first colon, empty pieces left out, as Swift's
            // `split(separator:maxSplits:)` does: what follows is the status.
            let status = event
                .action
                .split_once(':')
                .map(|(before, after)| [before, after])
                .into_iter()
                .flatten()
                .filter(|it| !it.is_empty())
                .nth(1)
                .map(|it| it.trim_matches(is_blank));
            return format!("Health: {}", status.unwrap_or("changed"));
        }
        _ => {
            let mut letters = verb.chars();
            return match letters.next() {
                Some(first) => first.to_uppercase().chain(letters).collect(),
                None => String::new(),
            };
        }
    };
    words.to_owned()
}

/// The log: oldest first, the last [`EventLog::CAPACITY`].
#[derive(Clone, Debug, Default)]
pub struct EventLog {
    entries: VecDeque<Entry>,
    next: u64,
}

impl EventLog {
    pub const CAPACITY: usize = 1000;

    pub fn new() -> EventLog {
        EventLog::default()
    }

    /// Kept if it is a container's. Whether it was.
    pub fn add(&mut self, event: &Event, now: Timestamp) -> bool {
        let Some(entry) = Entry::of(event, self.next, now) else { return false };
        self.next += 1;
        self.entries.push_back(entry);
        while self.entries.len() > Self::CAPACITY {
            self.entries.pop_front();
        }
        true
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Oldest first.
    pub fn entries(&self) -> impl DoubleEndedIterator<Item = &Entry> {
        self.entries.iter()
    }

    /// A container's, newest first.
    pub fn of_container(&self, id: &str) -> Vec<Entry> {
        self.entries.iter().rev().filter(|it| it.container == id).cloned().collect()
    }

    /// A compose project's containers', newest first.
    pub fn of_project(&self, name: &str) -> Vec<Entry> {
        self.entries
            .iter()
            .rev()
            .filter(|it| it.project.as_deref() == Some(name))
            .cloned()
            .collect()
    }
}
