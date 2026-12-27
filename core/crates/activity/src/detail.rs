//! One process, looked at closely: what started it and what it started, its
//! ports, and what it used over the last hour.

use std::collections::HashSet;
use std::sync::Arc;

use crate::column::{MISSING, time};
use crate::page::{Census, Page};
use crate::ports::PortRow;
use crate::process::{Id, State};
use crate::ring::{Key, Range, Trend};
use crate::row::Row;
use crate::snapshot::{Folder, Snapshot};
use crate::sockets::{Kind, Protocol, TcpState};
use crate::text::size;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Relative {
    pub id: Id,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Detail {
    pub row: Arc<Row>,
    /// What it runs under, the nearest first: up to the system's first
    /// process, or to the first that the page doesn't list.
    pub ancestors: Vec<Relative>,
    /// The oldest first, and how many more there are.
    pub children: Vec<Relative>,
    pub more_children: usize,
    pub listeners: Vec<PortRow>,
    /// Established ones, counted: whom they reach isn't said.
    pub connections: usize,
    /// `None` of another user's.
    pub history: Option<History>,
}

impl Detail {
    const ANCESTORS: usize = 12;
    const CHILDREN: usize = 50;

    /// `None` once it has ended.
    pub fn of(id: Id, census: &Census, page: &Page) -> Option<Self> {
        let row = census.row(id)?.clone();
        let snapshot = &*census.snapshot;
        let listed: HashSet<Id> = page.rows.iter().map(|row| row.id()).collect();
        let relative = |id| Relative { id, name: snapshot.name(id).to_owned() };
        let mut ancestors = Vec::new();
        let mut at = id;
        while ancestors.len() < Self::ANCESTORS
            && let Some(parent) = snapshot.table.parent(at).map(|parent| parent.id)
            && listed.contains(&parent)
        {
            ancestors.push(relative(parent));
            at = parent;
        }
        let mut children: Vec<Id> = snapshot
            .table
            .children(id)
            .map(|child| child.id)
            .filter(|id| listed.contains(id))
            .collect();
        children.sort_unstable();
        let connections = row.sockets().iter().filter(|socket| {
            socket.kind == Kind::Ip(Protocol::Tcp) && socket.state == Some(TcpState::Established)
        });
        Some(Self {
            connections: connections.count(),
            ancestors,
            more_children: children.len().saturating_sub(Self::CHILDREN),
            children: children.into_iter().take(Self::CHILDREN).map(relative).collect(),
            listeners: page
                .listeners
                .iter()
                .filter(|port| port.holder == Some(id))
                .cloned()
                .collect(),
            history: row.is_own.then(|| History::of(id, snapshot)),
            row,
        })
    }

    /// Where it works, or why that isn't known. It is read of what is looked
    /// at closely alone, so a reading or two after.
    pub fn folder(&self) -> Result<&str, &'static str> {
        if !self.row.is_own {
            return Err("Another user’s: its folder isn’t read");
        }
        match self.row.facts.as_ref().and_then(|facts| facts.folder.as_ref()) {
            Some(Folder::Path(path)) => Ok(path),
            Some(Folder::NotAnswering) => Err("Its folder isn’t answering (a share that stopped)"),
            Some(Folder::Unknown) => Err("Its folder can’t be read"),
            None => Err("Its folder isn’t read yet"),
        }
    }

    /// `pid 4242 · ann · running · started 14:02`.
    pub fn subtitle(&self) -> String {
        state_line(&self.row, &self.row.user)
    }

    /// What it uses, name and value.
    pub fn usage(&self) -> Vec<(&'static str, String)> {
        let row = &*self.row;
        let or_missing = |text: Option<String>| text.unwrap_or_else(|| MISSING.to_owned());
        let usage = row.usage();
        let mut lines = vec![
            ("CPU", or_missing(row.cpu().map(|cpu| format!("{cpu:.1}%")))),
            ("Memory", or_missing(row.memory().map(size))),
            ("Real memory", or_missing(usage.map(|usage| size(usage.resident)))),
            ("Threads", or_missing(usage.map(|usage| usage.threads.to_string()))),
            ("CPU time", or_missing(usage.map(|usage| time(usage.cpu)))),
        ];
        if let Some(rates) = row.rates() {
            lines.extend(rates.energy.map(|watts| ("Energy", format!("{watts:.2} W, estimate"))));
            let wake_ups = rates.idle_wakeups.map(|count| format!("{count:.0} a second"));
            lines.extend(wake_ups.map(|words| ("Idle wake-ups", words)));
            if let (Some(read), Some(written)) = (rates.disk_read, rates.disk_written) {
                let size = |rate: f64| size(rate.max(0.0) as u64);
                lines.push(("Disk", format!("{}/s read, {}/s written", size(read), size(written))));
            }
        }
        lines.push(("Nice", row.process.nice.to_string()));
        let priority = usage.and_then(|usage| usage.priority);
        lines.extend(priority.map(|priority| ("Priority", priority.to_string())));
        lines.extend(row.terminal.as_ref().map(|terminal| ("Terminal", terminal.to_string())));
        if row.process.translated {
            lines.push(("Kind", "Intel, under Rosetta".to_owned()));
        }
        lines
    }
}

/// A process's pid, whose it is, what it does and since when.
pub(crate) fn state_line(row: &Row, whose: &str) -> String {
    let mut words = vec![format!("pid {}", row.id().pid), whose.to_owned()];
    match row.state {
        State::Running => words.push("running".to_owned()),
        State::Sleeping => words.push("sleeping".to_owned()),
        State::Stopped => words.push("stopped".to_owned()),
        State::Zombie => words
            .push(format!("ended; its parent (pid {}) hasn’t collected it", row.process.parent)),
        State::Unknown => {}
    }
    words.push(format!("started {}", row.started_text));
    words.join(" · ")
}

/// What a process used, summed up: the least, the mean and the most, with how
/// many samples or minutes they are of. The pictures are drawn from
/// [`Ring::points`](crate::ring::Ring::points).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct History {
    /// The last 15 minutes, a sample each.
    pub recent: Option<(Range, usize)>,
    /// The last hour, a minute each.
    pub hour: Option<(Range, usize)>,
    pub memory: Option<Trend>,
    /// An agent's, with everything under it.
    pub tree_recent: Option<(Range, usize)>,
    pub tree_hour: Option<(Range, usize)>,
}

impl History {
    pub fn of(id: Id, snapshot: &Snapshot) -> Self {
        let (own, tree, ring) = (Key::Process(id), Key::Agent(id), &snapshot.history);
        Self {
            recent: ring.span_cpu(own),
            hour: ring.hour_cpu(own),
            memory: ring.hour_memory(own),
            tree_recent: ring.span_cpu(tree),
            tree_hour: ring.hour_cpu(tree),
        }
    }

    /// `last hour: 2.0–98.1%, mean 40.2%`.
    pub fn said_hour(&self) -> Option<String> {
        let (range, minutes) = self.hour.as_ref()?;
        Some(format!("last {}: {}", length(*minutes), percent(range)))
    }
}

/// `hour`, or `12 min` of it.
pub(crate) fn length(minutes: usize) -> String {
    if minutes >= 60 { "hour".to_owned() } else { format!("{minutes} min") }
}

/// `2.0–98.1%, mean 40.2%`.
pub(crate) fn percent(range: &Range) -> String {
    format!("{:.1}–{:.1}%, mean {:.1}%", range.low, range.high, range.mean)
}

#[cfg(test)]
mod tests;
