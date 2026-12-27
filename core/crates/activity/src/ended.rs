//! The tabs' processes that ended in the last quarter of an hour, and how
//! each ended, where that can be known. In memory alone.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;

use crate::context::{TabId, Title};
use crate::owner::{Owners, PaneRole, Place};
use crate::process::Id;
use crate::ring::{Key, Ring};
use crate::row::{Calendar, Row};
use crate::snapshot::Snapshot;
use crate::text::bytes;

/// A tab's process as it is remembered from one reading to the next.
#[derive(Debug, Clone, PartialEq)]
pub struct Remembered {
    pub id: Id,
    pub name: Arc<str>,
    pub tab: TabId,
    pub title: Option<Title>,
    /// Its pane's tag.
    pub pane: Option<Arc<str>>,
    pub started: Timestamp,
    pub most_cpu: Option<f64>,
    pub most_memory: Option<u64>,
    /// Who learns how it ends.
    pub parent: Parent,
    /// The last reading that had it.
    pub last_seen: Timestamp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Parent {
    /// Its pane's shell ran it in the foreground, and says how that ended.
    Shell,
    /// The shell ran it in its own group: a prompt's `$(…)` or a hook's. No
    /// command line's code is its.
    ShellItself,
    /// The shell ran it in the background, and says nothing of its end.
    ShellInBackground,
    Other(Option<Arc<str>>),
}

impl Remembered {
    pub(crate) fn of(
        row: &Row,
        before: Option<&Self>,
        snapshot: &Snapshot,
        owners: &Owners,
    ) -> Option<Self> {
        let tab = row.tab.filter(|_| row.is_own)?;
        let id = row.id();
        let most = |now: Option<f64>, before: Option<f64>| match (now, before) {
            (Some(now), Some(before)) => Some(now.max(before)),
            (now, before) => now.or(before),
        };
        let parent = snapshot.table.parent(id);
        let is_shell =
            |id: Id| owners.get(id).and_then(|owner| owner.pane_role) == Some(PaneRole::Shell);
        let owner = row.owner.as_ref();
        let is_foreground =
            owner.is_some_and(|owner| owner.pane_role == Some(PaneRole::Foreground));
        Some(Self {
            id,
            name: before
                .filter(|before| *before.name == *row.name())
                .map_or_else(|| row.name().into(), |before| before.name.clone()),
            tab,
            title: row.title.clone(),
            pane: match owner.map(|owner| &owner.place) {
                Some(Place::Pane(tag)) => Some(tag.clone()),
                _ => before.and_then(|before| before.pane.clone()),
            },
            started: row.started,
            most_cpu: most(row.cpu(), before.and_then(|before| before.most_cpu)),
            most_memory: row.memory().max(before.and_then(|before| before.most_memory)),
            parent: match parent {
                Some(parent) if is_shell(parent.id) => {
                    // A command line's job gets a group of its own.
                    if parent.group == row.process.group {
                        Parent::ShellItself
                    } else if is_foreground {
                        Parent::Shell
                    } else {
                        Parent::ShellInBackground
                    }
                }
                Some(parent) => Parent::Other(Some(snapshot.name(parent.id).into())),
                None => Parent::Other(None),
            },
            last_seen: snapshot.now.wall,
        })
    }

    /// Its most, with what the history has of it: that is finer than the
    /// readings of the list.
    fn with_history(&self, ring: &Ring, now: u64) -> Self {
        let key = Key::Process(self.id);
        let most = |strip: Option<Vec<Option<f64>>>, so_far: Option<f64>| {
            strip.into_iter().flatten().flatten().chain(so_far).reduce(f64::max)
        };
        Self {
            most_cpu: most(ring.cpu(key, now), self.most_cpu),
            most_memory: most(ring.memory(key, now), self.most_memory.map(|bytes| bytes as f64))
                .map(|bytes| bytes as u64),
            ..self.clone()
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Ended {
    pub process: Remembered,
    /// The first reading that hadn't it: it ended before.
    pub at: Timestamp,
    /// `None` as long as its shell may still say.
    pub ending: Option<Ending>,
    /// Its last quarter of an hour, as the history had it.
    pub cpu: Option<Vec<Option<f64>>>,
    pub memory: Option<Vec<Option<f64>>>,
}

impl Ended {
    pub const KEPT_FOR: Duration = Duration::from_secs(15 * 60);
    pub const MOST: usize = 300;

    /// `kept` with those of `remembered` that this reading hasn't, newest
    /// first.
    pub(crate) fn merged(
        kept: &[Self],
        remembered: &[Remembered],
        snapshot: &Snapshot,
    ) -> Vec<Self> {
        let now = snapshot.now.wall;
        let is_gone = |process: &&Remembered| snapshot.table.get(process.id).is_none();
        let gone = remembered.iter().filter(is_gone).map(|process| {
            let (ring, at) = (&snapshot.history, snapshot.now.continuous);
            let key = Key::Process(process.id);
            Self {
                process: process.with_history(ring, at),
                at: now,
                ending: None,
                cpu: ring.cpu(key, at),
                memory: ring.memory(key, at),
            }
        });
        let mut seen = HashSet::new();
        gone.chain(kept.iter().cloned())
            .filter(|ended| age(ended.at, now) < Self::KEPT_FOR && seen.insert(ended.process.id))
            .take(Self::MOST)
            .collect()
    }

    /// Finds out how each ended where that isn't settled.
    ///
    /// `finished`: what a pane has finished, by its tag; `None` where it is
    /// closed. `sent`: what Activity sent a process last, and when.
    pub(crate) fn settle(
        list: &mut [Self],
        finished: impl Fn(&str) -> Option<Vec<Finished>>,
        sent: &HashMap<Id, (String, Timestamp)>,
        now: Timestamp,
    ) {
        let mut panes: HashMap<Arc<str>, Option<Vec<Finished>>> = HashMap::new();
        let mut settled = Vec::new();
        for (at, ended) in list.iter().enumerate().filter(|(_, ended)| ended.ending.is_none()) {
            let commands = ended.process.pane.as_ref().and_then(|pane| {
                let read = || finished(pane);
                panes.entry(pane.clone()).or_insert_with(read).as_deref()
            });
            let sent = sent.get(&ended.process.id).map(|(what, at)| (what.as_str(), *at));
            settled.push((at, Ending::resolve(ended, commands, list, sent, now)));
        }
        for (at, ending) in settled {
            list[at].ending = ending;
        }
    }

    /// `ran 3 min 20 s · ended 14:02 · exited with code 2 · CPU at most 98.0%
    /// · memory at most 1.2 GB`.
    pub fn summary(&self, calendar: &Calendar) -> String {
        let process = &self.process;
        let mut words = vec![
            format!("ran {}", duration(age(process.started, self.at))),
            format!("ended {}", calendar.clock(self.at)),
            match &self.ending {
                Some(ending) => ending.words(),
                None => "how it ended: reading".to_owned(),
            },
        ];
        words.extend(process.most_cpu.map(|cpu| format!("CPU at most {cpu:.1}%")));
        let memory = process.most_memory;
        words.extend(memory.map(|memory| format!("memory at most {}", bytes(memory))));
        words.join(" · ")
    }
}

fn age(from: Timestamp, to: Timestamp) -> Duration {
    to.duration_since(from).try_into().unwrap_or_default()
}

/// `45 s`, `3 min 20 s`, `2 h 5 min`.
pub fn duration(time: Duration) -> String {
    let seconds = time.as_secs_f64().round() as u64;
    let (hours, minutes, rest) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    match (hours, minutes, rest) {
        (0, 0, _) => format!("{rest} s"),
        (0, _, 0) => format!("{minutes} min"),
        (0, ..) => format!("{minutes} min {rest} s"),
        (_, 0, _) => format!("{hours} h"),
        _ => format!("{hours} h {minutes} min"),
    }
}

/// How a process ended. Only its parent is told: Overterm hears it of what a
/// pane's shell ran in the foreground, since the shell says each command's
/// code, and it knows what it sent a signal itself. Anything else is said not
/// to be known, and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ending {
    /// As its shell said.
    Exited(i32),
    /// The same for a code that is 128 and a signal's number.
    Signalled {
        signal: i32,
        code: i32,
    },
    /// After Activity sent it this.
    Sent(String),
    Unknown(String),
}

/// A command that a pane has finished.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Finished {
    pub code: i32,
    pub began: Timestamp,
    pub at: Timestamp,
}

impl Ending {
    /// How long a shell's word is waited for.
    pub const WAIT: Duration = Duration::from_secs(10);
    /// Two ends this close were missed by one reading.
    const TOGETHER: Duration = Duration::from_millis(500);

    pub fn of_code(code: i32) -> Self {
        match code - 128 {
            signal @ 1..=31 => Self::Signalled { signal, code },
            _ => Self::Exited(code),
        }
    }

    pub fn words(&self) -> String {
        match self {
            Self::Exited(0) => "exited 0".to_owned(),
            Self::Exited(code) => format!("exited with code {code}"),
            Self::Signalled { signal, code } => {
                format!("ended by {} (its shell said {code})", signal_name(*signal))
            }
            Self::Sent(what) => format!("ended after Activity sent {what}"),
            Self::Unknown(why) => format!("how it ended isn’t known: {why}"),
        }
    }

    pub fn code(&self) -> Option<i32> {
        match self {
            Self::Exited(code) | Self::Signalled { code, .. } => Some(*code),
            _ => None,
        }
    }

    pub fn is_killed(&self) -> bool {
        matches!(self, Self::Signalled { .. } | Self::Sent(_))
    }

    pub fn is_failure(&self) -> bool {
        self.is_killed() || matches!(self, Self::Exited(code) if *code != 0)
    }

    /// How `ended` ended; `None` as long as its shell may still say.
    ///
    /// `finished`: what its pane has finished, `None` where the pane is gone.
    /// `others`: what else ended. `sent`: what Activity sent it, and when.
    pub fn resolve(
        ended: &Ended,
        finished: Option<&[Finished]>,
        others: &[Ended],
        sent: Option<(&str, Timestamp)>,
        now: Timestamp,
    ) -> Option<Self> {
        let process = &ended.process;
        if process.parent == Parent::Shell
            && let Some(finished) = finished
        {
            if let Some(command) = finished.iter().rev().find(|command| ran(command, ended)) {
                return Some(Self::of_command(ended, command, others));
            }
            if age(ended.at, now) < Self::WAIT {
                return None;
            }
        }
        if let Some((what, at)) = sent
            && at >= process.started
            && at <= ended.at
        {
            return Some(Self::Sent(what.to_owned()));
        }
        Some(Self::Unknown(match &process.parent {
            Parent::Shell if finished.is_none() => {
                "its pane closed before its shell said".to_owned()
            }
            Parent::Shell => "its shell said nothing of it (shell integration reports a \
                              command’s end)"
                .to_owned(),
            Parent::ShellItself => "its shell ran it in its own process group — for its prompt \
                                    or a hook, not as a command line — so no command’s code is \
                                    its"
            .to_owned(),
            Parent::ShellInBackground => "its shell ran it in the background, and says nothing \
                                          of a background job’s end"
                .to_owned(),
            Parent::Other(name) => {
                let name = name.as_ref().map(|name| format!(" (“{name}”)")).unwrap_or_default();
                format!("only its parent{name} learns that, and its parent isn’t a pane’s shell")
            }
        }))
    }

    /// The shell has one code for a whole pipeline: its last process's.
    fn of_command(ended: &Ended, command: &Finished, others: &[Ended]) -> Self {
        let code = command.code;
        let peers: Vec<&Ended> = others
            .iter()
            .filter(|other| {
                other.process.id != ended.process.id
                    && other.process.pane == ended.process.pane
                    && other.process.parent == Parent::Shell
                    && ran(command, other)
            })
            .collect();
        let after = |other: &&&Ended| age(ended.at, other.at) > Self::TOGETHER;
        if let Some(last) = peers.iter().filter(after).max_by_key(|other| other.at) {
            return Self::Unknown(format!(
                "its pane’s command exited {code} — that is “{}”’s, which ended after it",
                last.process.name
            ));
        }
        let before = |other: &&&Ended| age(other.at, ended.at) <= Self::TOGETHER;
        let together = peers.iter().filter(before).count();
        if together > 0 {
            return Self::Unknown(format!(
                "its pane’s command exited {code}, but {} of its processes ended with it — \
                 whose code that is isn’t known",
                together + 1
            ));
        }
        Self::of_code(code)
    }
}

/// `command` ran it: it had begun when the process started, and ended between
/// the last reading that had it and shortly after the first that hadn't. A
/// process that the prompt started afterwards was only seen after its end.
fn ran(command: &Finished, ended: &Ended) -> bool {
    let process = &ended.process;
    age(process.started, command.began) <= Duration::from_secs(2)
        && process.started <= command.at
        && process.last_seen <= command.at
        && age(ended.at, command.at) <= Ending::WAIT
}

/// The numbers up to 15 that every Unix has alike, and of the rest those of
/// this one.
fn signal_name(signal: i32) -> String {
    let name = match signal {
        1 => "SIGHUP",
        2 => "SIGINT",
        3 => "SIGQUIT",
        4 => "SIGILL",
        5 => "SIGTRAP",
        6 => "SIGABRT",
        8 => "SIGFPE",
        9 => "SIGKILL",
        11 => "SIGSEGV",
        13 => "SIGPIPE",
        14 => "SIGALRM",
        15 => "SIGTERM",
        24 => "SIGXCPU",
        25 => "SIGXFSZ",
        7 | 10 if signal == if cfg!(target_os = "macos") { 10 } else { 7 } => "SIGBUS",
        10 => "SIGUSR1",
        12 if cfg!(target_os = "macos") => "SIGSYS",
        12 => "SIGUSR2",
        30 if cfg!(target_os = "macos") => "SIGUSR1",
        31 if cfg!(target_os = "macos") => "SIGUSR2",
        31 => "SIGSYS",
        _ => return format!("signal {signal}"),
    };
    name.to_owned()
}

#[cfg(test)]
mod tests;
