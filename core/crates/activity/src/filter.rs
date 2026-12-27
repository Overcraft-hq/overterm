//! What the filter field means: words that must all hold.
//!
//! ```text
//! node                 a text in its name, command line, tab or checkout
//! is:mine  -is:agent   a key's value, or not that
//! name:node|python     either
//! mem:>1g  age:<5m     a number compared, with its unit
//! ```
//!
//! It sees nothing but masked text: typing a token letter by letter could
//! otherwise confirm a secret in another program's arguments.

use jiff::Timestamp;

use crate::ended::Ended;
use crate::owner::{Certainty, Place};
use crate::ports::{PortKind, PortRow, Reach};
use crate::process::State;
use crate::role::Role;
use crate::row::Row;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Key {
    Text,
    Pid,
    Parent,
    Group,
    User,
    Name,
    Command,
    Tab,
    Pane,
    Checkout,
    Branch,
    Agent,
    Role,
    Port,
    Cpu,
    Memory,
    Threads,
    Age,
    Energy,
    State,
    Is,
    Exit,
    Protocol,
    Family,
    Reach,
    Owner,
}

/// A key as the help lists it: its names, the usual one first, and what it
/// takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Word {
    pub key: Key,
    pub names: &'static [&'static str],
    pub takes: &'static str,
}

const fn word(key: Key, names: &'static [&'static str], takes: &'static str) -> Word {
    Word { key, names, takes }
}

pub const WORDS: [Word; 25] = [
    word(Key::Name, &["name", "n"], "the process's name or label"),
    word(
        Key::State,
        &["status", "state"],
        "running, sleeping, stopped, zombie (r s t z), ended; for ports listen, established",
    ),
    word(
        Key::Is,
        &["is"],
        "mine, system, agent, tab, app, overterm, left, listening, connected, new, stopped, \
         zombie, nohup, detached, background, rosetta, awake, probably, ended, killed, failed; \
         for ports lan, local, exposed, collision, forwarded",
    ),
    word(Key::Command, &["cmd", "command"], "its command line, masked"),
    word(Key::User, &["user", "u"], "its user; me"),
    word(Key::Pid, &["pid"], "a number compared: pid:>1000"),
    word(Key::Parent, &["ppid"], "its parent's pid"),
    word(Key::Group, &["pgid"], "its process group"),
    word(Key::Tab, &["tab"], "the tab it runs in"),
    word(Key::Pane, &["pane"], "the pane's number"),
    word(Key::Checkout, &["checkout", "worktree", "wt"], "the checkout it runs in"),
    word(Key::Branch, &["branch"], "that checkout's branch"),
    word(Key::Agent, &["agent"], "claude, codex, any"),
    word(Key::Role, &["role"], "mcp, shell, server, build, test"),
    word(Key::Port, &["port"], "a port it listens on: port:3000, port:>8000"),
    word(Key::Cpu, &["cpu"], "percent compared: cpu:>50"),
    word(Key::Memory, &["mem", "memory"], "bytes compared, k m g t: mem:>1g (a bare number MB)"),
    word(Key::Threads, &["threads"], "a number compared"),
    word(Key::Age, &["age"], "time since it started, s m h d: age:<5m"),
    word(Key::Energy, &["energy"], "energy impact compared"),
    word(Key::Exit, &["exit"], "an ended process's exit code, as its shell said: exit:0, exit:>0"),
    word(Key::Protocol, &["proto"], "for ports: tcp, udp"),
    word(Key::Family, &["family"], "for ports: 4, 6"),
    word(Key::Reach, &["scope"], "for ports: lan, local"),
    word(
        Key::Owner,
        &["owner"],
        "for ports: tab, container, forward, tunnel, overterm, service, app, macos (or os: the \
         system's own), system (another user's), elsewhere, left",
    ),
];

impl Word {
    /// `running, sleeping… — also state:`.
    pub fn line(&self) -> String {
        let others: Vec<String> = self.names[1..].iter().map(|name| format!("{name}:")).collect();
        if others.is_empty() {
            self.takes.to_owned()
        } else {
            format!("{} — also {}", self.takes, others.join(", "))
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Unit {
    Plain,
    /// A bare number is in MB.
    Bytes,
    Seconds,
}

impl Key {
    fn unit(self) -> Unit {
        match self {
            Self::Memory => Unit::Bytes,
            Self::Age => Unit::Seconds,
            _ => Unit::Plain,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Compared {
    Less(f64),
    AtMost(f64),
    Equal(f64),
    AtLeast(f64),
    More(f64),
}

type Kind = fn(f64) -> Compared;

impl Compared {
    fn read(text: &str, unit: Unit) -> Option<Self> {
        // Those of two letters first: `>=3` isn't `>` and `=3`.
        let kinds: [(&str, Kind); 6] = [
            ("<=", Self::AtMost),
            (">=", Self::AtLeast),
            ("<", Self::Less),
            (">", Self::More),
            ("=", Self::Equal),
            ("", Self::Equal),
        ];
        let (rest, kind) =
            kinds.iter().find_map(|(sign, kind)| Some((text.strip_prefix(sign)?, kind)))?;
        let end = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let (digits, suffix) = rest.split_at(end);
        let kilo = 1024_f64;
        let scale = match (unit, suffix) {
            (Unit::Plain, "") | (Unit::Bytes, "b") | (Unit::Seconds, "" | "s") => 1.0,
            (Unit::Bytes, "k" | "kb") => kilo,
            (Unit::Bytes, "" | "m" | "mb") => kilo.powi(2),
            (Unit::Bytes, "g" | "gb") => kilo.powi(3),
            (Unit::Bytes, "t" | "tb") => kilo.powi(4),
            (Unit::Seconds, "m" | "min") => 60.0,
            (Unit::Seconds, "h") => 3_600.0,
            (Unit::Seconds, "d") => 86_400.0,
            _ => return None,
        };
        Some(kind(digits.parse::<f64>().ok()? * scale))
    }

    fn holds(self, value: f64) -> bool {
        match self {
            Self::Less(than) => value < than,
            Self::AtMost(than) => value <= than,
            Self::Equal(to) => value == to,
            Self::AtLeast(than) => value >= than,
            Self::More(than) => value > than,
        }
    }
}

/// One of a term's values, in small letters.
#[derive(Debug, Clone, PartialEq)]
struct Value {
    text: String,
    number: Option<Compared>,
}

impl Value {
    fn is_in<T: AsRef<str>>(&self, texts: impl IntoIterator<Item = T>) -> bool {
        texts.into_iter().any(|text| text.as_ref().to_lowercase().contains(&self.text))
    }

    fn fits(&self, number: Option<f64>) -> bool {
        self.number.zip(number).is_some_and(|(compared, number)| compared.holds(number))
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Term {
    key: Key,
    values: Vec<Value>,
    is_negated: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Filter(Vec<Term>);

impl Filter {
    pub fn new(text: &str) -> Self {
        Self(text.split_whitespace().filter_map(term).collect())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn holds(&self, fits: impl Fn(Key, &Value) -> bool) -> bool {
        self.0
            .iter()
            .all(|term| term.values.iter().any(|value| fits(term.key, value)) != term.is_negated)
    }

    pub fn fits(&self, row: &Row, now: Timestamp) -> bool {
        self.holds(|key, value| fits_row(row, key, value, now))
    }

    pub fn fits_ended(&self, ended: &Ended, now: Timestamp) -> bool {
        self.holds(|key, value| fits_ended(ended, key, value, now))
    }

    pub fn fits_port(&self, row: &PortRow) -> bool {
        self.holds(|key, value| fits_port(row, key, value))
    }

    /// Connections are asked for, which the list of ports leaves out
    /// otherwise.
    pub fn asks_connections(&self) -> bool {
        self.0.iter().any(|term| {
            let named = |names: &[&str]| {
                term.values.iter().any(|value| names.contains(&value.text.as_str()))
            };
            !term.is_negated
                && match term.key {
                    Key::State => named(&["established", "connected"]),
                    Key::Is => named(&["connected", "connection"]),
                    _ => false,
                }
        })
    }
}

fn term(word: &str) -> Option<Term> {
    let (is_negated, word) = match word.strip_prefix('-') {
        Some(rest) if !rest.is_empty() => (true, rest),
        _ => (false, word),
    };
    let word = word.to_lowercase();
    let named = word.split_once(':').and_then(|(name, value)| {
        let known = WORDS.iter().find(|word| word.names.contains(&name))?;
        Some((known.key, value))
    });
    // `http://x` is a text, and `cpu:` nothing yet.
    let (key, value) = named.unwrap_or((Key::Text, &word));
    if value.is_empty() {
        return None;
    }
    let read =
        |text: &str| Value { text: text.to_owned(), number: Compared::read(text, key.unit()) };
    let mut values: Vec<Value> =
        value.split('|').filter(|part| !part.is_empty()).map(read).collect();
    if values.is_empty() {
        values.push(read(value));
    }
    Some(Term { key, values, is_negated })
}

fn seconds_since(start: Timestamp, now: Timestamp) -> f64 {
    now.duration_since(start).as_secs_f64().max(0.0)
}

fn fits_row(row: &Row, key: Key, value: &Value, now: Timestamp) -> bool {
    let owner = row.owner.as_ref();
    let text = value.text.as_str();
    let title = row.title.as_ref().map(|title| title.as_str());
    match key {
        Key::Text => value.is_in(
            [Some(row.name()), row.label(), row.command(), title]
                .into_iter()
                .chain([row.checkout.as_deref(), row.branch.as_deref()])
                .flatten(),
        ),
        Key::Pid => value.fits(Some(row.id().pid.into())),
        Key::Parent => value.fits(Some(row.process.parent.into())),
        Key::Group => value.fits(Some(row.process.group.into())),
        Key::User => match text {
            "me" | "mine" => row.is_own,
            _ => row.user.to_lowercase() == text,
        },
        Key::Name => value.is_in([Some(row.name()), row.label()].into_iter().flatten()),
        Key::Command => value.is_in(row.command()),
        Key::Tab => value.is_in(title),
        Key::Pane => value.fits(row.pane.map(|pane| pane as f64)),
        Key::Checkout => value.is_in(row.checkout.as_deref()),
        Key::Branch => value.is_in(row.branch.as_deref()),
        Key::Agent => row.agent().is_some_and(|agent| text == "any" || agent.command() == text),
        Key::Role => {
            let role = owner.map(|owner| owner.role);
            match text {
                "mcp" => role == Some(Role::Mcp),
                "shell" => role == Some(Role::Shell),
                "server" => role == Some(Role::Server) || !row.ports.is_empty(),
                "build" | "test" => role == Some(Role::Build),
                _ => false,
            }
        }
        Key::Port => row.ports.iter().chain(&row.udp).any(|port| value.fits(Some((*port).into()))),
        Key::Cpu => value.fits(row.cpu()),
        Key::Memory => value.fits(row.memory().map(|bytes| bytes as f64)),
        Key::Threads => value.fits(row.usage().map(|usage| usage.threads.into())),
        Key::Age => value.fits(Some(seconds_since(row.started, now))),
        Key::Energy => value.fits(row.rates().and_then(|rates| rates.energy)),
        Key::State => match text {
            "running" | "r" => row.state == State::Running,
            "sleeping" | "s" => row.state == State::Sleeping,
            "stopped" | "t" => row.state == State::Stopped,
            "zombie" | "z" => row.state == State::Zombie,
            "ended" => row.is_ended,
            _ => false,
        },
        Key::Is => is(row, text, now),
        Key::Exit | Key::Protocol | Key::Family | Key::Reach | Key::Owner => false,
    }
}

fn is(row: &Row, text: &str, now: Timestamp) -> bool {
    let owner = row.owner.as_ref();
    let place = owner.map(|owner| &owner.place);
    match text {
        "mine" | "own" | "yours" => row.is_own,
        "system" => !row.is_own,
        "macos" => place == Some(&Place::System),
        "app" => matches!(place, Some(Place::App(_))),
        "agent" => row.agent().is_some(),
        "tab" => matches!(place, Some(Place::Pane(_))),
        "overterm" => place == Some(&Place::Overterm),
        "other-overterm" => place == Some(&Place::AnotherOverterm),
        "left" => place == Some(&Place::LeftBehind),
        "probably" => owner.is_some_and(|owner| owner.certainty == Certainty::Probably),
        "detached" => owner.is_some_and(|owner| owner.marks.detached),
        "nohup" => row.process.ignores_hang_up,
        "background" => row.is_backgrounded,
        "listening" => !row.ports.is_empty() || !row.udp.is_empty(),
        "connected" => row.is_connected,
        "new" => seconds_since(row.started, now) < 60.0,
        "stopped" => row.state == State::Stopped,
        "zombie" => row.state == State::Zombie,
        "rosetta" => row.process.translated,
        "ended" => row.is_ended,
        "awake" | "sleep" => row.awake.is_some_and(|hold| !hold.is_empty()),
        _ => false,
    }
}

/// What isn't kept of an ended process fits nothing.
fn fits_ended(ended: &Ended, key: Key, value: &Value, now: Timestamp) -> bool {
    let process = &ended.process;
    let text = value.text.as_str();
    let title = process.title.as_ref().map(|title| title.as_str());
    match key {
        Key::Text => value.is_in([Some(&*process.name), title].into_iter().flatten()),
        Key::Pid => value.fits(Some(process.id.pid.into())),
        Key::Name => value.is_in([&process.name]),
        Key::Tab => value.is_in(title),
        Key::User => matches!(text, "me" | "mine"),
        Key::Cpu => value.fits(process.most_cpu),
        Key::Memory => value.fits(process.most_memory.map(|bytes| bytes as f64)),
        Key::Age => value.fits(Some(seconds_since(process.started, now))),
        Key::State => text == "ended",
        Key::Exit => value.fits(ended.ending.as_ref().and_then(|end| end.code()).map(f64::from)),
        Key::Is => match text {
            "ended" | "mine" | "own" | "yours" | "tab" => true,
            "killed" | "signalled" | "signaled" => {
                ended.ending.as_ref().is_some_and(|ending| ending.is_killed())
            }
            "failed" => ended.ending.as_ref().is_some_and(|ending| ending.is_failure()),
            _ => false,
        },
        _ => false,
    }
}

fn fits_port(row: &PortRow, key: Key, value: &Value) -> bool {
    let text = value.text.as_str();
    let title = row.title.as_ref().map(|title| title.as_str());
    let reach = || match text {
        "lan" | "network" => row.reach != Reach::ThisComputer,
        "local" | "mac" | "thismac" => row.reach == Reach::ThisComputer,
        _ => false,
    };
    match key {
        Key::Text => {
            let port = format!(":{}", row.port);
            let said = row.said_reach();
            value.is_in(
                [&port, &row.process, &row.address, &said, &row.owner_text, &row.place]
                    .into_iter()
                    .map(String::as_str)
                    .chain(title)
                    .chain(row.note.as_deref()),
            )
        }
        Key::Port => value.fits(Some(row.port.into())),
        Key::Pid => value.fits(row.pid().map(f64::from)),
        Key::Name => value.is_in([&row.process]),
        Key::Tab => value.is_in(title),
        Key::Protocol => row.protocol.is_some_and(|protocol| protocol.to_string() == text),
        Key::Family => match text {
            "4" | "v4" | "ipv4" => row.families.v4,
            "6" | "v6" | "ipv6" => row.families.v6,
            _ => false,
        },
        Key::Reach => reach(),
        Key::State => match text {
            "listen" | "listening" => row.kind == PortKind::Listener,
            "established" | "connected" => row.kind == PortKind::Connection,
            _ => false,
        },
        Key::Is => match text {
            "listening" => row.kind == PortKind::Listener,
            "connected" | "connection" => row.kind == PortKind::Connection,
            "collision" | "collides" => !row.collisions.is_empty(),
            "forwarded" => row.published_by.is_some(),
            "exposed" | "reachable" => row.is_exposed(),
            _ => reach(),
        },
        Key::Owner => row.owner.word() == if text == "os" { "macos" } else { text },
        _ => false,
    }
}

#[cfg(test)]
mod tests;
