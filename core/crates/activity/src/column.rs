//! The columns of the two lists: what a cell says, and how a list is sorted
//! by it.

use std::cmp::Ordering;

use serde::{Deserialize, Serialize};

use crate::ports::{PortKind, PortRow};
use crate::process::Os;
use crate::ring::Key;
use crate::row::Row;
use crate::snapshot::Snapshot;
use crate::text::{size, size_order};

/// Where nothing is known: never a zero.
pub const MISSING: &str = "—";

/// Of the processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Column {
    Name,
    Pid,
    /// 100 is one core.
    Cpu,
    /// The last 15 minutes: a picture, without words.
    History,
    Memory,
    Threads,
    State,
    Started,
    Ports,
    User,
    /// Its tab, checkout and agent, or whose it is.
    Place,
    Resident,
    Time,
    Energy,
    WakeUps,
    DiskRead,
    DiskWritten,
    /// What it keeps awake. macOS only.
    Awake,
    Nice,
    Priority,
    Parent,
    Group,
    Terminal,
    /// Apple's or Intel's code. macOS only.
    Kind,
    Path,
    Command,
}

impl Column {
    pub const ALL: [Self; 26] = [
        Self::Name,
        Self::Pid,
        Self::Cpu,
        Self::History,
        Self::Memory,
        Self::Threads,
        Self::State,
        Self::Started,
        Self::Ports,
        Self::User,
        Self::Place,
        Self::Resident,
        Self::Time,
        Self::Energy,
        Self::WakeUps,
        Self::DiskRead,
        Self::DiskWritten,
        Self::Awake,
        Self::Nice,
        Self::Priority,
        Self::Parent,
        Self::Group,
        Self::Terminal,
        Self::Kind,
        Self::Path,
        Self::Command,
    ];

    /// Whether this system says anything there.
    pub fn is_on(self, os: Os) -> bool {
        match self {
            Self::Energy | Self::WakeUps | Self::Awake | Self::Kind => os == Os::Mac,
            Self::Nice | Self::Group | Self::Terminal => os != Os::Windows,
            _ => true,
        }
    }

    /// Those that a list has until the person says otherwise.
    pub const FIRST: [Self; 11] = [
        Self::Name,
        Self::Pid,
        Self::Cpu,
        Self::History,
        Self::Memory,
        Self::Threads,
        Self::State,
        Self::Started,
        Self::Ports,
        Self::User,
        Self::Place,
    ];

    /// What it is, where its title doesn't say it.
    pub fn help(self, os: Os) -> Option<&'static str> {
        Some(match self {
            Self::Cpu => "100% is one core, as in htop and Tab Info",
            Self::History => {
                "Its CPU over the last 15 minutes, a bar for each 15 seconds: the most it used in \
                 them. A tick where nothing was read"
            }
            Self::Memory => match os {
                Os::Mac => "The footprint: Activity Monitor’s Memory",
                Os::Linux => "What is in memory and not shared with others",
                Os::Windows => "The private working set: Task Manager’s Memory",
            },
            Self::State => "R running, S sleeping, T stopped, Z ended and not collected",
            Self::Ports => "The TCP ports it listens on",
            Self::Place => "Its tab · checkout · agent, or who it belongs to",
            Self::Resident => "What of it is in memory now",
            Self::Time => "The time it had a core since it started",
            Self::Energy => "Watts, an estimate from macOS’s energy counter",
            Self::WakeUps => "How often a second it woke the processor from idle",
            Self::DiskRead => "Read a second",
            Self::DiskWritten => "Written a second",
            Self::Awake => "What it keeps from sleeping: the system, the display",
            Self::Priority => "The scheduler’s, a plain number",
            Self::Kind => "For Apple’s processors, or Intel’s under Rosetta",
            Self::Command => "Masked: a secret in it is never shown",
            _ => return None,
        })
    }

    /// Its cells are numbers, which stand under one another.
    pub fn is_number(self) -> bool {
        !matches!(
            self,
            Self::Name
                | Self::History
                | Self::State
                | Self::Ports
                | Self::User
                | Self::Place
                | Self::Awake
                | Self::Terminal
                | Self::Kind
                | Self::Path
                | Self::Command
        )
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Name => "Name",
            Self::Pid => "PID",
            Self::Cpu => "CPU %",
            Self::History => "CPU, 15 min",
            Self::Memory => "Memory",
            Self::Threads => "Threads",
            Self::State => "St",
            Self::Started => "Started",
            Self::Ports => "Listening",
            Self::User => "User",
            Self::Place => "Where",
            Self::Resident => "Real Memory",
            Self::Time => "CPU Time",
            Self::Energy => "Energy",
            Self::WakeUps => "Idle Wake-ups",
            Self::DiskRead => "Disk Read",
            Self::DiskWritten => "Disk Write",
            Self::Awake => "Preventing Sleep",
            Self::Nice => "Nice",
            Self::Priority => "Priority",
            Self::Parent => "PPID",
            Self::Group => "PGID",
            Self::Terminal => "TTY",
            Self::Kind => "Kind",
            Self::Path => "Path",
            Self::Command => "Command",
        }
    }

    /// `None` for the picture.
    pub fn cell(self, row: &Row) -> Option<String> {
        let or_missing = |text: Option<String>| text.unwrap_or_else(|| MISSING.to_owned());
        let per_second = |rate: Option<f64>| {
            or_missing(rate.map(|rate| format!("{}/s", size(rate.max(0.0) as u64))))
        };
        let (usage, rates, process) = (row.usage(), row.rates(), &row.process);
        Some(match self {
            Self::Name => row.name().to_owned(),
            Self::Pid => row.id().pid.to_string(),
            Self::Cpu => or_missing(row.cpu().map(|cpu| format!("{cpu:.1}"))),
            Self::History => return None,
            Self::Memory => or_missing(row.memory().map(size)),
            Self::Threads => or_missing(usage.map(|usage| usage.threads.to_string())),
            Self::State => match row.state.letter() {
                "" => MISSING.to_owned(),
                letter => letter.to_owned(),
            },
            Self::Started => row.started_text.to_string(),
            Self::Ports => ports(&row.ports),
            Self::User => row.user.to_string(),
            Self::Place => row.place.clone(),
            Self::Resident => or_missing(usage.map(|usage| size(usage.resident))),
            Self::Time => or_missing(usage.map(|usage| time(usage.cpu))),
            Self::Energy => or_missing(
                rates.and_then(|rates| rates.energy).map(|watts| format!("{watts:.2} W")),
            ),
            Self::WakeUps => or_missing(
                rates.and_then(|rates| rates.idle_wakeups).map(|count| format!("{count:.0}")),
            ),
            Self::DiskRead => per_second(rates.and_then(|rates| rates.disk_read)),
            Self::DiskWritten => per_second(rates.and_then(|rates| rates.disk_written)),
            Self::Awake => or_missing(row.awake.map(|hold| {
                if hold.is_empty() { "No".to_owned() } else { hold.words().to_owned() }
            })),
            Self::Nice => process.nice.to_string(),
            Self::Priority => or_missing(
                usage.and_then(|usage| usage.priority).map(|priority| priority.to_string()),
            ),
            Self::Parent => process.parent.to_string(),
            Self::Group => process.group.to_string(),
            Self::Terminal => row.terminal.as_deref().unwrap_or_default().to_owned(),
            Self::Kind => if process.translated { "Intel" } else { "Apple" }.to_owned(),
            Self::Path => row.path().unwrap_or_default().to_owned(),
            Self::Command => row.command().unwrap_or_default().to_owned(),
        })
    }
}

/// `:3000 :9229`, with the rest counted.
pub fn ports(ports: &[u16]) -> String {
    const MOST: usize = 3;
    let mut words: Vec<String> = ports.iter().take(MOST).map(|port| format!(":{port}")).collect();
    if ports.len() > MOST {
        words.push(format!("+{}", ports.len() - MOST));
    }
    words.join(" ")
}

/// Processor time as `top` writes it: `2:03.45`, `1:02:03`.
pub fn time(nanoseconds: u64) -> String {
    let hundredths = nanoseconds / 10_000_000;
    let seconds = hundredths / 100;
    let (hours, minutes, rest) = (seconds / 3_600, seconds / 60 % 60, seconds % 60);
    if hours > 0 {
        format!("{hours}:{minutes:02}:{rest:02}")
    } else {
        format!("{minutes}:{rest:02}.{:02}", hundredths % 100)
    }
}

/// Of the ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PortColumn {
    Port,
    Protocol,
    Reach,
    Families,
    Owner,
    Process,
    Pid,
    Place,
    /// Established connections of this user's to it.
    Clients,
    Note,
    /// When its holder started: a socket has no time of its own.
    Since,
    /// Connections that wait to be accepted, of how many may.
    Backlog,
}

impl PortColumn {
    pub const ALL: [Self; 12] = [
        Self::Port,
        Self::Protocol,
        Self::Reach,
        Self::Families,
        Self::Owner,
        Self::Process,
        Self::Pid,
        Self::Place,
        Self::Clients,
        Self::Note,
        Self::Since,
        Self::Backlog,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Self::Port => "Port",
            Self::Protocol => "Proto",
            Self::Reach => "Scope",
            Self::Families => "IP",
            Self::Owner => "Owner",
            Self::Process => "Process",
            Self::Pid => "PID",
            Self::Place => "Where",
            Self::Clients => "Clients",
            Self::Note => "Note",
            Self::Since => "Since",
            Self::Backlog => "Backlog",
        }
    }

    pub fn cell(self, row: &PortRow) -> String {
        let missing = || MISSING.to_owned();
        match self {
            Self::Port => match row.kind {
                PortKind::Unix => row.address.clone(),
                PortKind::Connection => format!("→ :{}", row.port),
                _ => format!(":{}", row.port),
            },
            Self::Protocol => row.said_protocol(),
            Self::Reach => row.said_reach(),
            Self::Families => row.said_families().to_owned(),
            Self::Owner => row.owner_text.clone(),
            Self::Process => row.said_process(),
            Self::Pid => row.pid().map_or_else(missing, |pid| pid.to_string()),
            Self::Place => row.place.clone(),
            Self::Clients if row.clients > 0 => row.clients.to_string(),
            Self::Clients => missing(),
            Self::Note => row.note.clone().unwrap_or_default(),
            Self::Since => row.since_text.as_deref().map_or_else(missing, str::to_owned),
            Self::Backlog => match row.backlog {
                Some((waiting, room)) if waiting >= room => "full — not accepting".to_owned(),
                Some((waiting, room)) => format!("{waiting} of {room}"),
                None => String::new(),
            },
        }
    }
}

/// By one column, up or down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sort<C> {
    pub by: C,
    pub is_ascending: bool,
}

impl<C> Sort<C> {
    pub fn up(by: C) -> Self {
        Self { by, is_ascending: true }
    }

    pub fn down(by: C) -> Self {
        Self { by, is_ascending: false }
    }
}

/// What two cells are compared by.
#[derive(Debug, Clone, PartialEq, PartialOrd)]
enum Value {
    Number(f64),
    Whole(u64),
    Text(String),
}

/// What is missing comes last either way, and what is alike stays where it
/// was: a row moves only for a change that a person can see.
fn sorted<T: Clone, C>(
    items: &[T],
    sort: &Sort<C>,
    value: impl Fn(&T, &C) -> Option<Value>,
) -> Vec<T> {
    let mut keyed: Vec<(Option<Value>, &T)> =
        items.iter().map(|item| (value(item, &sort.by), item)).collect();
    keyed.sort_by(|(one, _), (two, _)| match (one, two) {
        (Some(one), Some(two)) => {
            let order = one.partial_cmp(two).unwrap_or(Ordering::Equal);
            if sort.is_ascending { order } else { order.reverse() }
        }
        (one, two) => two.is_some().cmp(&one.is_some()),
    });
    keyed.into_iter().map(|(_, item)| item.clone()).collect()
}

impl Sort<Column> {
    pub(crate) fn rows<R: Clone + AsRef<Row>>(&self, rows: &[R], snapshot: &Snapshot) -> Vec<R> {
        sorted(rows, self, |row, column| value(row.as_ref(), *column, snapshot))
    }
}

fn value(row: &Row, column: Column, snapshot: &Snapshot) -> Option<Value> {
    let text = |text: &str| (!text.is_empty()).then(|| Value::Text(text.to_owned()));
    let whole = |number: u64| Some(Value::Whole(number));
    let number = |number: Option<f64>| number.map(Value::Number);
    let (usage, rates, process) = (row.usage(), row.rates(), &row.process);
    match column {
        Column::Name => text(&row.name().to_lowercase()),
        Column::Pid => whole(row.id().pid.into()),
        Column::Cpu => number(row.cpu().map(|cpu| (cpu * 10.0).round())),
        Column::History => {
            let strip = snapshot.history.cpu(Key::Process(row.id()), snapshot.now.continuous)?;
            number(strip.into_iter().flatten().reduce(f64::max))
        }
        Column::Memory => row.memory().map(|bytes| Value::Whole(size_order(bytes))),
        Column::Threads => usage.map(|usage| Value::Whole(usage.threads.into())),
        Column::State => text(row.state.letter()),
        Column::Started => Some(Value::Number(row.started.as_microsecond() as f64)),
        Column::Ports => row.ports.first().map(|port| Value::Whole((*port).into())),
        Column::User => text(&row.user),
        Column::Place => text(&row.title.as_ref()?.as_str().to_lowercase()),
        Column::Resident => usage.map(|usage| Value::Whole(usage.resident)),
        Column::Time => usage.map(|usage| Value::Whole(usage.cpu)),
        Column::Energy => number(rates.and_then(|rates| rates.energy)),
        Column::WakeUps => number(rates.and_then(|rates| rates.idle_wakeups)),
        Column::DiskRead => number(rates.and_then(|rates| rates.disk_read)),
        Column::DiskWritten => number(rates.and_then(|rates| rates.disk_written)),
        Column::Awake => text(row.awake?.words()),
        Column::Nice => Some(Value::Number(process.nice.into())),
        Column::Priority => {
            usage.and_then(|usage| usage.priority).map(|priority| Value::Number(priority.into()))
        }
        Column::Parent => whole(process.parent.into()),
        Column::Group => whole(process.group.into()),
        Column::Terminal => text(row.terminal.as_deref()?),
        Column::Kind => whole(process.translated.into()),
        Column::Path => text(row.path()?),
        Column::Command => text(row.command()?),
    }
}

impl Sort<PortColumn> {
    pub(crate) fn ports(&self, rows: &[PortRow]) -> Vec<PortRow> {
        sorted(rows, self, |row, column| {
            let text = |text: &str| Some(Value::Text(text.to_lowercase()));
            match column {
                PortColumn::Port => Some(Value::Whole(row.port.into())),
                PortColumn::Protocol => text(&row.said_protocol()),
                PortColumn::Reach => text(&row.said_reach()),
                PortColumn::Families => text(row.said_families()),
                PortColumn::Owner => text(&row.owner_text),
                PortColumn::Process => text(&row.process),
                PortColumn::Pid => row.pid().map(|pid| Value::Whole(pid.into())),
                PortColumn::Place => text(&row.place).filter(|_| !row.place.is_empty()),
                PortColumn::Clients => Some(Value::Whole(row.clients as u64)),
                PortColumn::Note => text(row.note.as_deref()?),
                PortColumn::Since => row.since.map(|since| Value::Whole(since.start)),
                PortColumn::Backlog => row.backlog.map(|(waiting, _)| Value::Whole(waiting.into())),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_reads_as_top_writes_it() {
        assert_eq!(time(123_450_000_000), "2:03.45");
        assert_eq!(time(3_723_000_000_000), "1:02:03");
        assert_eq!(ports(&[80, 443, 3_000, 9_229, 9_230]), ":80 :443 :3000 +2");
    }

    #[test]
    fn what_is_missing_comes_last_either_way() {
        let numbers = [Some(2), None, Some(3), Some(1)];
        let by = |sort: Sort<()>| sorted(&numbers, &sort, |number, ()| number.map(Value::Whole));
        assert_eq!(by(Sort::up(())), [Some(1), Some(2), Some(3), None]);
        assert_eq!(by(Sort::down(())), [Some(3), Some(2), Some(1), None]);
    }
}
