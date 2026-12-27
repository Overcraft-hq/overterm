//! Kafka's console: a small language of Overterm's, a command a line (a
//! PUBLISH's value may go on over the lines below it); a blank line or a `#`
//! comment ends one. Names with spaces go in double quotes. Swift's
//! `KafkaText`, with what it reads of `KafkaTail` (where TAIL starts) and the
//! commands' shapes from `KafkaAdmin` and `KafkaOffsets`.

use std::ops::Range;
use std::sync::LazyLock;

use jiff::tz::TimeZone;
use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::completion::CatalogTable;
use crate::result::QueryResult;
use crate::units;

/// Where PEEK starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Start {
    Newest,
    Beginning,
    Offset(i64),
}

/// Where TAIL starts (Swift's `KafkaTail.Start`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TailStart {
    Latest,
    Beginning,
    Offset(i64),
    /// Milliseconds since 1970.
    Time(i64),
    /// Seconds before the tail starts.
    Ago(i64),
}

impl TailStart {
    /// What FROM says, as the console spells it; `None` for the default.
    pub fn spelled(self) -> Option<String> {
        match self {
            TailStart::Latest => None,
            TailStart::Beginning => Some("BEGINNING".into()),
            TailStart::Offset(offset) => Some(offset.to_string()),
            TailStart::Time(ms) => stamp(ms),
            TailStart::Ago(seconds) => {
                for (unit, size) in [("d", 86400), ("h", 3600), ("m", 60)] {
                    if seconds % size == 0 {
                        return Some(format!("-{}{unit}", seconds / size));
                    }
                }
                Some(format!("-{seconds}s"))
            }
        }
    }

    /// Said in the tab's header.
    pub fn said(self) -> String {
        match self {
            TailStart::Latest => "from now on".into(),
            TailStart::Beginning => "from the beginning".into(),
            TailStart::Offset(offset) => format!("from offset {offset}"),
            TailStart::Time(ms) => format!("from {}", stamp(ms).unwrap_or_else(|| ms.to_string())),
            TailStart::Ago(seconds) => {
                let (n, unit) = if seconds % 86400 == 0 {
                    (seconds / 86400, "day")
                } else if seconds % 3600 == 0 {
                    (seconds / 3600, "hour")
                } else if seconds % 60 == 0 {
                    (seconds / 60, "minute")
                } else {
                    return format!("from {seconds} seconds ago");
                };
                format!("from {n} {unit}{} ago", if n == 1 { "" } else { "s" })
            }
        }
    }
}

/// A new topic: -1 is the broker's default.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NewTopic {
    pub name: String,
    pub partitions: i32,
    pub replication: i16,
    pub configs: Vec<(String, String)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigChange {
    Set(String, String),
    Reset(String),
}

impl ConfigChange {
    pub fn name(&self) -> &str {
        match self {
            ConfigChange::Set(name, _) | ConfigChange::Reset(name) => name,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetTarget {
    Earliest,
    Latest,
    Timestamp(i64),
    Offset(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    Topics,
    Describe(String),
    Peek { topic: String, count: i64, partition: Option<i32>, from: Start },
    Tail { topic: String, partition: Option<i32>, from: TailStart },
    Publish { topic: String, partition: Option<i32>, key: Option<String>, value: String },
    Groups,
    Lag(String),
    Configs(String),
    CreateTopic(NewTopic),
    AlterTopic(String, Vec<ConfigChange>),
    DeleteTopic(String),
    ResetOffsets { group: String, topic: Option<String>, to: ResetTarget, execute: bool },
}

impl Command {
    /// It changes the cluster.
    pub fn writes(&self) -> bool {
        match self {
            Command::Publish { .. }
            | Command::CreateTopic(_)
            | Command::AlterTopic(..)
            | Command::DeleteTopic(_) => true,
            Command::ResetOffsets { execute, .. } => *execute,
            _ => false,
        }
    }

    pub fn verb(&self) -> &'static str {
        match self {
            Command::Topics => "TOPICS",
            Command::Describe(_) => "DESCRIBE",
            Command::Peek { .. } => "PEEK",
            Command::Tail { .. } => "TAIL",
            Command::Publish { .. } => "PUBLISH",
            Command::Groups => "GROUPS",
            Command::Lag(_) => "LAG",
            Command::Configs(_) => "CONFIGS",
            Command::CreateTopic(_) => "CREATE TOPIC",
            Command::AlterTopic(..) => "ALTER TOPIC",
            Command::DeleteTopic(_) => "DELETE TOPIC",
            Command::ResetOffsets { .. } => "RESET OFFSETS",
        }
    }
}

pub const DEFAULT_PEEK: i64 = 10;
pub const MAX_PEEK: i64 = 1000;
pub const COMMANDS: [&str; 12] = [
    "TOPICS", "DESCRIBE", "PEEK", "TAIL", "PUBLISH", "GROUPS", "LAG", "CONFIGS", "CREATE", "ALTER",
    "DELETE", "RESET",
];
/// Kafka's own limit on a topic's name.
pub const LONGEST_NAME: usize = 249;
/// What a new console starts with: the commands, as comments.
pub const HELP: &str = "# Kafka — a command a line; # starts a comment. Names with spaces in \"double quotes\".
#   TOPICS                                   every topic: partitions, replicas, messages
#   DESCRIBE <topic>                         its partitions: leader, replicas, in sync, offsets
#   PEEK <topic> [n] [PARTITION p] [FROM BEGINNING | FROM <offset>]
#                                            the newest n messages (10) — read as no group: nobody's offset moves
#   TAIL <topic> [PARTITION p] [FROM BEGINNING | FROM <offset> | FROM 2026-12-05T10:00 | FROM -15m]
#                                            its new messages as they come, followed in the tab — as no group too
#   PUBLISH <topic> [PARTITION p] [KEY <key>] <value>
#                                            the value is the rest, as written; a key picks the partition as producers do
#   GROUPS                                   consumer groups: state, members
#   LAG <group>                              each partition's committed offset, end and lag
#   CONFIGS <topic>                          its configs, each with where its value comes from
#   CREATE TOPIC <name> [PARTITIONS n] [REPLICATION r] [CONFIG retention.ms=86400000]…
#   ALTER TOPIC <name> SET retention.ms=3600000 | RESET retention.ms
#   DELETE TOPIC <name>                      the topic and its messages — its name typed to confirm
#   RESET OFFSETS <group> [TOPIC t] TO EARLIEST | LATEST | TIMESTAMP 2026-12-01T09:00:00Z | OFFSET 42
#                                            what would move where; add EXECUTE to move it — only while
#                                            the group is empty, its old → new shown and asked first
";

pub const TOPICS_SCHEMA: &str = "topics";
pub const GROUPS_SCHEMA: &str = "groups";

fn first_is_space(grapheme: &str) -> bool {
    grapheme.chars().next().is_some_and(char::is_whitespace)
}

pub fn statements(text: &str) -> Vec<Range<usize>> {
    let units = units::of(text);
    let mut ranges = Vec::new();
    let mut current: Option<Range<usize>> = None;
    let end = |current: &mut Option<Range<usize>>, ranges: &mut Vec<Range<usize>>| {
        if let Some(range) = current.take().filter(|it| !it.is_empty()) {
            ranges.push(range);
        }
    };
    let mut at = 0;
    while at < units.len() {
        let line_range = units::line_range(&units, at);
        at = line_range.end;
        let whole = units::text(&units, line_range.start, line_range.end);
        let line = units::trim_space(&whole);
        if line.is_empty() || line.starts_with('#') {
            end(&mut current, &mut ranges);
            continue;
        }
        let lead: usize = whole
            .graphemes(true)
            .take_while(|g| first_is_space(g))
            .map(|g| g.encode_utf16().count())
            .sum();
        let start = line_range.start + lead;
        let length = line.encode_utf16().count();
        if starts_command(line) {
            end(&mut current, &mut ranges);
            current = Some(start..start + length);
        } else if let Some(started) = current.as_ref() {
            current = Some(started.start..start + length);
        } else {
            current = Some(start..start + length);
        }
    }
    end(&mut current, &mut ranges);
    ranges
}

fn starts_command(line: &str) -> bool {
    let words: Vec<String> = line
        .split(char::is_whitespace)
        .filter(|it| !it.is_empty())
        .take(2)
        .map(str::to_uppercase)
        .collect();
    let Some(first) = words.first() else { return false };
    COMMANDS.contains(&first.as_str())
        && (first != "RESET" || words.get(1).map(String::as_str) == Some("OFFSETS"))
}

/// Why a statement isn't one, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem(pub String);

fn problem<T>(message: impl Into<String>) -> Result<T, Problem> {
    Err(Problem(message.into()))
}

/// A statement's rest, a character at a time.
struct Rest<'a> {
    graphemes: Vec<&'a str>,
    at: usize,
}

impl Rest<'_> {
    fn skip_space(&mut self) {
        while self.at < self.graphemes.len() && first_is_space(self.graphemes[self.at]) {
            self.at += 1;
        }
    }

    fn word(&mut self) -> Option<String> {
        self.skip_space();
        let start = self.at;
        while self.at < self.graphemes.len() && !first_is_space(self.graphemes[self.at]) {
            self.at += 1;
        }
        (self.at > start).then(|| self.graphemes[start..self.at].concat())
    }

    /// A name: a word, or `"…"` with `\"` inside.
    fn token(&mut self) -> Result<Option<String>, Problem> {
        self.skip_space();
        if self.graphemes.get(self.at) != Some(&"\"") {
            return Ok(self.word());
        }
        let mut out = String::new();
        let mut i = self.at + 1;
        while i < self.graphemes.len() {
            let c = self.graphemes[i];
            if c == "\\" && i + 1 < self.graphemes.len() {
                out.push_str(self.graphemes[i + 1]);
                i += 2;
                continue;
            }
            if c == "\"" {
                self.at = i + 1;
                return Ok(Some(out));
            }
            out.push_str(c);
            i += 1;
        }
        problem("A quoted name isn't closed.")
    }

    fn text(&self) -> String {
        self.graphemes[self.at..].concat()
    }

    fn done(&self, what: &str) -> Result<(), Problem> {
        if units::trim_space(&self.text()).is_empty() { Ok(()) } else { problem(what) }
    }
}

fn number<T: std::str::FromStr>(text: Option<String>) -> Option<T> {
    text?.parse().ok()
}

pub fn parse(statement: &str) -> Result<Command, Problem> {
    let command = parse_command(statement)?;
    let name = match &command {
        Command::Describe(n)
        | Command::Lag(n)
        | Command::Configs(n)
        | Command::AlterTopic(n, _)
        | Command::DeleteTopic(n) => Some(n.as_str()),
        Command::Peek { topic, .. }
        | Command::Tail { topic, .. }
        | Command::Publish { topic, .. } => Some(topic.as_str()),
        Command::CreateTopic(topic) => Some(topic.name.as_str()),
        Command::ResetOffsets { group, .. } => Some(group.as_str()),
        _ => None,
    };
    if name.is_some_and(|it| it.len() > LONGEST_NAME) {
        return problem(format!("A name is at most {LONGEST_NAME} characters in Kafka."));
    }
    Ok(command)
}

/// `name=value`, the name not empty.
fn setting(text: &str) -> Option<(String, String)> {
    let at = text.find('=').filter(|it| *it > 0)?;
    Some((text[..at].to_string(), text[at + 1..].to_string()))
}

fn topic_word(rest: &mut Rest, example: &str) -> Result<(), Problem> {
    if rest.word().map(|it| it.to_uppercase()).as_deref() != Some("TOPIC") {
        return problem(format!("Only topics here: {example}"));
    }
    Ok(())
}

fn partition(rest: &mut Rest) -> Result<i32, Problem> {
    match number::<i32>(rest.word()) {
        Some(p) if p >= 0 => Ok(p),
        _ => problem("PARTITION takes a number: PARTITION 0"),
    }
}

fn parse_command(statement: &str) -> Result<Command, Problem> {
    let text = units::trim_space(statement);
    let mut rest = Rest { graphemes: text.graphemes(true).collect(), at: 0 };
    let Some(first) = rest.word() else { return problem("No command.") };
    match first.to_uppercase().as_str() {
        "TOPICS" => {
            rest.done("TOPICS takes nothing more.")?;
            Ok(Command::Topics)
        }
        "GROUPS" => {
            rest.done("GROUPS takes nothing more.")?;
            Ok(Command::Groups)
        }
        "DESCRIBE" => {
            let Some(topic) = rest.token()? else {
                return problem("DESCRIBE takes a topic: DESCRIBE orders");
            };
            rest.done("DESCRIBE takes a topic, nothing more.")?;
            Ok(Command::Describe(topic))
        }
        "LAG" => {
            let Some(group) = rest.token()? else {
                return problem("LAG takes a consumer group: LAG billing");
            };
            rest.done("LAG takes a group, nothing more.")?;
            Ok(Command::Lag(group))
        }
        "PEEK" => {
            let Some(topic) = rest.token()? else {
                return problem("PEEK takes a topic: PEEK orders 10");
            };
            let (mut count, mut partition_at, mut from) = (DEFAULT_PEEK, None, Start::Newest);
            while let Some(next) = rest.word() {
                match next.to_uppercase().as_str() {
                    "PARTITION" => partition_at = Some(partition(&mut rest)?),
                    "FROM" => {
                        let Some(place) = rest.word() else {
                            return problem("FROM takes BEGINNING or an offset.");
                        };
                        if place.to_uppercase() == "BEGINNING" {
                            from = Start::Beginning;
                        } else if let Some(offset) = place.parse::<i64>().ok().filter(|it| *it >= 0)
                        {
                            from = Start::Offset(offset);
                        } else {
                            return problem(format!(
                                "FROM takes BEGINNING or an offset, not {place}."
                            ));
                        }
                    }
                    _ => match next.parse::<i64>() {
                        Ok(n) if n > 0 => count = n.min(MAX_PEEK),
                        _ => {
                            return problem(format!(
                                "PEEK's count is a number above 0, not {next}."
                            ));
                        }
                    },
                }
            }
            if matches!(from, Start::Offset(_)) && partition_at.is_none() {
                return problem(
                    "FROM an offset needs its PARTITION: PEEK orders PARTITION 0 FROM 42",
                );
            }
            Ok(Command::Peek { topic, count, partition: partition_at, from })
        }
        "TAIL" => {
            let Some(topic) = rest.token()? else {
                return problem("TAIL takes a topic: TAIL orders");
            };
            let (mut partition_at, mut from) = (None, TailStart::Latest);
            while let Some(next) = rest.word() {
                match next.to_uppercase().as_str() {
                    "PARTITION" => partition_at = Some(partition(&mut rest)?),
                    "FROM" => {
                        match rest.token()?.and_then(|it| tail_start(&it, &TimeZone::system())) {
                            Some(start) => from = start,
                            None => {
                                return problem(
                                    "FROM takes BEGINNING, an offset, a time (2026-12-05T10:00, local unless it says its zone) or how long ago (-15m, -2h, -1d).",
                                );
                            }
                        }
                    }
                    _ => return problem(format!("TAIL takes PARTITION and FROM, not {next}.")),
                }
            }
            if matches!(from, TailStart::Offset(_)) && partition_at.is_none() {
                return problem(
                    "FROM an offset needs its PARTITION: TAIL orders PARTITION 0 FROM 42",
                );
            }
            Ok(Command::Tail { topic, partition: partition_at, from })
        }
        "PUBLISH" => {
            let Some(topic) = rest.token()? else {
                return problem("PUBLISH takes a topic and the value: PUBLISH orders {\"id\": 1}");
            };
            let (mut partition_at, mut key) = (None, None);
            // Options first, then the value: whatever is left, as written.
            loop {
                let saved = rest.at;
                let Some(next) = rest.word() else { break };
                match next.to_uppercase().as_str() {
                    "PARTITION" => partition_at = Some(partition(&mut rest)?),
                    "KEY" => match rest.token()? {
                        Some(k) => key = Some(k),
                        None => return problem("KEY takes the message's key: KEY order-1"),
                    },
                    _ => {
                        rest.at = saved;
                        break;
                    }
                }
            }
            while rest.graphemes.get(rest.at).is_some_and(|it| *it == " " || *it == "\t") {
                rest.at += 1;
            }
            let value = rest
                .text()
                .trim_matches(|c| {
                    matches!(
                        c,
                        '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}'
                    )
                })
                .to_string();
            if value.is_empty() {
                return problem("PUBLISH needs the value after the topic.");
            }
            Ok(Command::Publish { topic, partition: partition_at, key, value })
        }
        "CONFIGS" => {
            let Some(topic) = rest.token()? else {
                return problem("CONFIGS takes a topic: CONFIGS orders");
            };
            rest.done("CONFIGS takes a topic, nothing more.")?;
            Ok(Command::Configs(topic))
        }
        "CREATE" => {
            static NAME: LazyLock<Regex> =
                LazyLock::new(|| Regex::new(r"\A[A-Za-z0-9._-]+\z").expect("a pattern"));
            topic_word(&mut rest, "CREATE TOPIC orders PARTITIONS 3")?;
            let Some(name) = rest.token()? else {
                return problem("CREATE TOPIC takes a name: CREATE TOPIC orders PARTITIONS 3");
            };
            if !NAME.is_match(&name) || name == "." || name == ".." {
                return problem("A topic's name is letters, digits, “.”, “_” and “-” in Kafka.");
            }
            let mut topic = NewTopic { name, partitions: -1, replication: -1, configs: Vec::new() };
            while let Some(next) = rest.word() {
                match next.to_uppercase().as_str() {
                    "PARTITIONS" => match number::<i32>(rest.word()) {
                        Some(n) if n > 0 => topic.partitions = n,
                        _ => return problem("PARTITIONS takes a number above 0: PARTITIONS 3"),
                    },
                    "REPLICATION" => match number::<i16>(rest.word()) {
                        Some(n) if n > 0 => topic.replication = n,
                        _ => return problem("REPLICATION takes a number above 0: REPLICATION 3"),
                    },
                    "CONFIG" => match rest.token()?.as_deref().and_then(setting) {
                        Some(pair) => topic.configs.push(pair),
                        None => {
                            return problem(
                                "CONFIG takes name=value: CONFIG retention.ms=86400000",
                            );
                        }
                    },
                    _ => {
                        return problem(format!(
                            "CREATE TOPIC takes PARTITIONS, REPLICATION and CONFIG, not {next}."
                        ));
                    }
                }
            }
            Ok(Command::CreateTopic(topic))
        }
        "ALTER" => {
            topic_word(&mut rest, "ALTER TOPIC orders SET retention.ms=3600000")?;
            let Some(name) = rest.token()? else {
                return problem(
                    "ALTER TOPIC takes a name: ALTER TOPIC orders SET retention.ms=3600000",
                );
            };
            let mut changes: Vec<ConfigChange> = Vec::new();
            let mut mode: Option<String> = None;
            while let Some(next) = rest.token()? {
                let upper = next.to_uppercase();
                if upper == "SET" || upper == "RESET" {
                    mode = Some(upper);
                    continue;
                }
                match mode.as_deref() {
                    Some("SET") => match setting(&next) {
                        Some((key, value)) => changes.push(ConfigChange::Set(key, value)),
                        None => return problem("SET takes name=value: SET retention.ms=3600000"),
                    },
                    Some("RESET") => {
                        if next.contains('=') {
                            return problem(
                                "RESET takes a config's name, no value: RESET retention.ms",
                            );
                        }
                        changes.push(ConfigChange::Reset(next));
                    }
                    _ => {
                        return problem(format!(
                            "ALTER TOPIC {name} takes SET name=value or RESET name."
                        ));
                    }
                }
            }
            if changes.is_empty() {
                return problem(
                    "ALTER TOPIC takes SET name=value or RESET name: ALTER TOPIC orders SET retention.ms=3600000",
                );
            }
            let names: std::collections::HashSet<&str> =
                changes.iter().map(ConfigChange::name).collect();
            if names.len() != changes.len() {
                return problem("A config is changed once a statement.");
            }
            Ok(Command::AlterTopic(name, changes))
        }
        "DELETE" => {
            topic_word(&mut rest, "DELETE TOPIC orders")?;
            let Some(name) = rest.token()? else {
                return problem("DELETE TOPIC takes a name: DELETE TOPIC orders");
            };
            rest.done("DELETE TOPIC takes a topic, nothing more.")?;
            Ok(Command::DeleteTopic(name))
        }
        "RESET" => {
            let example = "RESET OFFSETS billing TO EARLIEST";
            if rest.word().map(|it| it.to_uppercase()).as_deref() != Some("OFFSETS") {
                return problem(format!("Only a group's offsets are reset: {example}"));
            }
            let group = match rest.token()? {
                Some(group) if group.to_uppercase() != "TO" => group,
                _ => return problem(format!("RESET OFFSETS takes a consumer group: {example}")),
            };
            let mut topic = None;
            let mut next = rest.word().map(|it| it.to_uppercase());
            if next.as_deref() == Some("TOPIC") {
                let Some(name) = rest.token()? else {
                    return problem(
                        "TOPIC takes a topic: RESET OFFSETS billing TOPIC orders TO LATEST",
                    );
                };
                topic = Some(name);
                next = rest.word().map(|it| it.to_uppercase());
            }
            let target = match (next.as_deref(), rest.word()) {
                (Some("TO"), Some(target)) => target,
                _ => {
                    return problem(
                        "RESET OFFSETS says where to: TO EARLIEST, LATEST, TIMESTAMP <time> or OFFSET <n>.",
                    );
                }
            };
            let to = match target.to_uppercase().as_str() {
                "EARLIEST" => ResetTarget::Earliest,
                "LATEST" => ResetTarget::Latest,
                "TIMESTAMP" => match rest.word().and_then(|it| milliseconds(&it)) {
                    Some(ms) => ResetTarget::Timestamp(ms),
                    None => {
                        return problem(
                            "TIMESTAMP takes milliseconds since 1970 or an ISO 8601 time: TIMESTAMP 2026-12-01T09:00:00Z",
                        );
                    }
                },
                "OFFSET" => match number::<i64>(rest.word()) {
                    Some(n) if n >= 0 => ResetTarget::Offset(n),
                    _ => return problem("OFFSET takes a number, 0 or more: OFFSET 42"),
                },
                _ => {
                    return problem(format!(
                        "RESET OFFSETS goes TO EARLIEST, LATEST, TIMESTAMP <time> or OFFSET <n>, not {target}."
                    ));
                }
            };
            let mut execute = false;
            if let Some(last) = rest.word() {
                if last.to_uppercase() != "EXECUTE" {
                    return problem(
                        "RESET OFFSETS ends with EXECUTE, or nothing for what would move.",
                    );
                }
                execute = true;
            }
            rest.done("RESET OFFSETS ends with EXECUTE, nothing more.")?;
            Ok(Command::ResetOffsets { group, topic, to, execute })
        }
        _ => problem(format!(
            "{first} isn't a Kafka command here: TOPICS, DESCRIBE, PEEK, TAIL, PUBLISH, GROUPS, LAG, CONFIGS, CREATE, ALTER, DELETE, RESET."
        )),
    }
}

/// Days from 1970-01-01 to a proleptic Gregorian date, the day rolling over
/// as Foundation's does.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let y = if month <= 2 { year - 1 } else { year };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (month + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468 + day - 1
}

/// A time as milliseconds since 1970: the number itself, an ISO 8601 time
/// (its zone, else UTC), or a day — its midnight UTC. As Foundation's ISO
/// 8601 reader takes them, a day rolling over (02-30 is 03-02).
pub fn milliseconds(text: &str) -> Option<i64> {
    static DAY: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A(\d{4})-(\d{2})-(\d{2})").expect("a pattern"));
    if let Ok(ms) = text.parse::<i64>() {
        return (ms >= 0).then_some(ms);
    }
    if let Some(ms) = internet_time(text) {
        return Some(ms);
    }
    let found = DAY.captures(text)?;
    let int = |it: Option<regex::Match>| it.map_or(0, |it| it.as_str().parse::<i64>().unwrap_or(0));
    let month = int(found.get(2));
    if !(1..=12).contains(&month) {
        return None;
    }
    Some(days(int(found.get(1)), month, int(found.get(3))) * 86_400_000)
}

/// An internet date and time, as Foundation's ISO 8601 reader takes one
/// with `.withInternetDateTime` (and, again, with fractional seconds): its
/// zone, else UTC; a fraction only with a zone; a day rolling over.
pub(crate) fn internet_time(text: &str) -> Option<i64> {
    static FULL: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"\A(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d+))?(Z|[+-]\d{2}:?\d{2})?\z",
        )
        .expect("a pattern")
    });
    let int = |it: Option<regex::Match>| it.map_or(0, |it| it.as_str().parse::<i64>().unwrap_or(0));
    let found = FULL.captures(text)?;
    let (hour, minute, second) = (int(found.get(4)), int(found.get(5)), int(found.get(6)));
    let month = int(found.get(2));
    let fraction = found.get(7);
    let zone = found.get(8);
    // A fraction needs a zone; a zone's minutes and hours are bounded.
    let fits = hour < 24
        && minute < 60
        && second < 60
        && (1..=12).contains(&month)
        && (fraction.is_none() || zone.is_some());
    if !fits {
        return None;
    }
    let offset = match zone.map(|it| it.as_str()) {
        None | Some("Z") => 0,
        Some(said) => {
            let digits: String = said[1..].chars().filter(char::is_ascii_digit).collect();
            let minutes = digits[..2].parse::<i64>().unwrap_or(0) * 60
                + digits[2..].parse::<i64>().unwrap_or(0);
            if said.starts_with('-') { -minutes } else { minutes }
        }
    };
    let seconds = days(int(found.get(1)), month, int(found.get(3))) * 86400
        + hour * 3600
        + minute * 60
        + second
        - offset * 60;
    let millis =
        fraction.map_or(0.0, |it| format!("0.{}", it.as_str()).parse::<f64>().unwrap_or(0.0));
    Some(seconds * 1000 + (millis * 1000.0).round() as i64)
}

/// FROM's word for TAIL: BEGINNING (or LATEST), an offset, a time in `zone`
/// unless it says its own, or how long ago (`-15m`, a year at most).
pub fn tail_start(word: &str, zone: &TimeZone) -> Option<TailStart> {
    static AGO: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\A-(\d{1,9})([smhd])\z").expect("a pattern"));
    let text = word.trim_matches(|c| c == ' ' || c == '\t');
    match text.to_uppercase().as_str() {
        "BEGINNING" | "EARLIEST" => return Some(TailStart::Beginning),
        "LATEST" | "END" | "NOW" => return Some(TailStart::Latest),
        _ => {}
    }
    if let Some(offset) = text.parse::<i64>().ok().filter(|it| *it >= 0) {
        return Some(TailStart::Offset(offset));
    }
    if let Some(found) = AGO.captures(text) {
        let n: i64 = found[1].parse().ok()?;
        let unit = match &found[2] {
            "m" => 60,
            "h" => 3600,
            "d" => 86400,
            _ => 1,
        };
        let seconds = n * unit;
        return (seconds > 0 && seconds <= 366 * 86400).then_some(TailStart::Ago(seconds));
    }
    time(text, zone).map(TailStart::Time)
}

/// An ISO 8601 time (or a date) in milliseconds since 1970; a day that isn't
/// is refused.
pub fn time(text: &str, zone: &TimeZone) -> Option<i64> {
    static TIME: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"\A(\d{4})-(\d{2})-(\d{2})(?:[T ](\d{2}):(\d{2})(?::(\d{2})(?:\.(\d{1,9}))?)?)?(Z|[+-]\d{2}:?\d{2})?\z").expect("a pattern")
    });
    let found = TIME.captures(text)?;
    let int = |at: usize| found.get(at).map_or(Some(0), |it| it.as_str().parse::<i64>().ok());
    let zone = match found.get(8).map(|it| it.as_str()) {
        None => zone.clone(),
        Some("Z") => TimeZone::UTC,
        Some(said) => {
            let digits: String = said[1..].chars().filter(char::is_ascii_digit).collect();
            let hours: i32 = digits[..2].parse().ok()?;
            let minutes: i32 = digits[digits.len() - 2..].parse().ok()?;
            if hours >= 24 || minutes >= 60 {
                return None;
            }
            let seconds =
                (if said.starts_with('-') { -1 } else { 1 }) * (hours * 3600 + minutes * 60);
            TimeZone::fixed(jiff::tz::Offset::from_seconds(seconds).ok()?)
        }
    };
    let civil = jiff::civil::DateTime::new(
        i16::try_from(int(1)?).ok()?,
        i8::try_from(int(2)?).ok()?,
        i8::try_from(int(3)?).ok()?,
        i8::try_from(int(4)?).ok()?,
        i8::try_from(int(5)?).ok()?,
        i8::try_from(int(6)?).ok()?,
        0,
    )
    .ok()?;
    let instant = civil.to_zoned_datetime(zone).ok()?;
    // A time the zone skips (a clock moved forward) isn't the one written.
    if instant.datetime() != civil {
        return None;
    }
    let fraction = found.get(7).map_or(0, |it| {
        let three: String = it.as_str().chars().take(3).collect();
        format!("{three:0<3}").parse::<i64>().unwrap_or(0)
    });
    Some(instant.timestamp().as_second() * 1000 + fraction)
}

/// Milliseconds since 1970 as ISO 8601 in UTC, to the millisecond.
pub fn stamp(milliseconds: i64) -> Option<String> {
    if milliseconds < 0 {
        return None;
    }
    let time =
        jiff::Timestamp::from_second(milliseconds / 1000).ok()?.to_zoned_datetime(TimeZone::UTC);
    Some(format!("{}.{:03}Z", time.strftime("%Y-%m-%dT%H:%M:%S"), milliseconds % 1000))
}

pub fn verb(statement: &str) -> String {
    match parse(statement) {
        Ok(command) => command.verb().into(),
        Err(_) => units::trim_space(statement)
            .chars()
            .take_while(|c| !c.is_whitespace())
            .collect::<String>()
            .to_uppercase(),
    }
}

/// Everything reads but PUBLISH and the topic's CREATE, ALTER and DELETE.
pub fn only_reads(statement: &str) -> bool {
    parse(statement).is_ok_and(|it| !it.writes())
}

pub fn agent_reads(statement: &str) -> bool {
    only_reads(statement)
}

/// What a reset's EXECUTE is asked with: the same reset without it.
pub fn preview(statement: &str) -> Option<String> {
    match parse(statement).ok()? {
        Command::ResetOffsets { group, topic, to, execute: true } => {
            Some(spelled(&Command::ResetOffsets { group, topic, to, execute: false }))
        }
        _ => None,
    }
}

/// A reset's preview as the question shows it: old → new, the first 50.
pub fn preview_text(result: &QueryResult) -> String {
    let at = |name: &str| result.columns.iter().position(|it| it == name);
    let (Some(topic), Some(partition), Some(current), Some(new)) =
        (at("topic"), at("partition"), at("current"), at("new"))
    else {
        return result.message.clone().unwrap_or_default();
    };
    let cell = |row: &Vec<Option<String>>, at: usize| row.get(at).cloned().flatten();
    let mut lines: Vec<String> = result
        .rows
        .iter()
        .take(50)
        .map(|row| {
            format!(
                "{}[{}]: {} → {}",
                cell(row, topic).unwrap_or_default(),
                cell(row, partition).unwrap_or_default(),
                cell(row, current).unwrap_or_else(|| "none committed".into()),
                cell(row, new).unwrap_or_default()
            )
        })
        .collect();
    if result.rows.len() > 50 {
        lines.push(format!("… and {} partitions more", result.rows.len() - 50));
    }
    lines.join("\n")
}

pub fn preview_note(statement: &str) -> Option<String> {
    preview(statement)
        .map(|_| "Read again when it runs, and refused if a consumer has joined since.".into())
}

pub fn danger(statement: &str) -> Option<String> {
    match parse(statement).ok()? {
        Command::DeleteTopic(name) => Some(format!(
            "DELETE TOPIC deletes “{name}” and every message in it — they can't be had back, and its consumers' offsets go with it."
        )),
        _ => None,
    }
}

/// A topic's delete is confirmed by typing its name.
pub fn typed_name(statement: &str) -> Option<String> {
    match parse(statement).ok()? {
        Command::DeleteTopic(name) => Some(name),
        _ => None,
    }
}

pub fn subject(statement: &str) -> Option<String> {
    match parse(statement).ok()? {
        Command::Describe(topic)
        | Command::Configs(topic)
        | Command::AlterTopic(topic, _)
        | Command::DeleteTopic(topic) => Some(topic),
        Command::Peek { topic, .. }
        | Command::Tail { topic, .. }
        | Command::Publish { topic, .. } => Some(topic),
        Command::CreateTopic(topic) => Some(topic.name),
        Command::Lag(group) | Command::ResetOffsets { group, .. } => Some(group),
        _ => None,
    }
}

/// What the panel's "Select Top" runs: a topic's newest messages, a group's lag.
pub fn browse(table: &CatalogTable, limit: usize) -> String {
    if table.schema == GROUPS_SCHEMA {
        format!("LAG {}", quoted(&table.name))
    } else {
        format!("PEEK {} {}", quoted(&table.name), (limit as i64).min(MAX_PEEK))
    }
}

/// A command as the console spells it (Swift's `statement(_:)`).
pub fn spelled(command: &Command) -> String {
    let mut parts: Vec<String> = Vec::new();
    match command {
        Command::Configs(topic) => parts.push(format!("CONFIGS {}", quoted(topic))),
        Command::DeleteTopic(topic) => parts.push(format!("DELETE TOPIC {}", quoted(topic))),
        Command::CreateTopic(topic) => {
            parts.push(format!("CREATE TOPIC {}", quoted(&topic.name)));
            if topic.partitions > 0 {
                parts.push(format!("PARTITIONS {}", topic.partitions));
            }
            if topic.replication > 0 {
                parts.push(format!("REPLICATION {}", topic.replication));
            }
            parts.extend(
                topic
                    .configs
                    .iter()
                    .map(|(key, value)| format!("CONFIG {}", quoted(&format!("{key}={value}")))),
            );
        }
        Command::AlterTopic(topic, changes) => {
            let said: Vec<String> = changes
                .iter()
                .map(|change| match change {
                    ConfigChange::Set(key, value) => {
                        format!("SET {}", quoted(&format!("{key}={value}")))
                    }
                    ConfigChange::Reset(key) => format!("RESET {}", quoted(key)),
                })
                .collect();
            return format!("ALTER TOPIC {} {}", quoted(topic), said.join(" "));
        }
        Command::Lag(group) => parts.push(format!("LAG {}", quoted(group))),
        Command::ResetOffsets { group, topic, to, execute } => {
            parts.push(format!("RESET OFFSETS {}", quoted(group)));
            if let Some(topic) = topic {
                parts.push(format!("TOPIC {}", quoted(topic)));
            }
            parts.push(match to {
                ResetTarget::Earliest => "TO EARLIEST".into(),
                ResetTarget::Latest => "TO LATEST".into(),
                ResetTarget::Timestamp(ms) => format!("TO TIMESTAMP {ms}"),
                ResetTarget::Offset(n) => format!("TO OFFSET {n}"),
            });
            if *execute {
                parts.push("EXECUTE".into());
            }
        }
        Command::Describe(topic) => parts.push(format!("DESCRIBE {}", quoted(topic))),
        Command::Topics => parts.push("TOPICS".into()),
        Command::Groups => parts.push("GROUPS".into()),
        Command::Peek { topic, count, partition, from } => {
            parts.push(format!("PEEK {} {count}", quoted(topic)));
            if let Some(p) = partition {
                parts.push(format!("PARTITION {p}"));
            }
            match from {
                Start::Newest => {}
                Start::Beginning => parts.push("FROM BEGINNING".into()),
                Start::Offset(offset) => parts.push(format!("FROM {offset}")),
            }
        }
        Command::Tail { topic, partition, from } => {
            parts.push(format!("TAIL {}", quoted(topic)));
            if let Some(p) = partition {
                parts.push(format!("PARTITION {p}"));
            }
            if let Some(word) = from.spelled() {
                parts.push(format!("FROM {}", quoted(&word)));
            }
        }
        Command::Publish { topic, partition, key, value } => {
            parts.push(format!("PUBLISH {}", quoted(topic)));
            if let Some(p) = partition {
                parts.push(format!("PARTITION {p}"));
            }
            if let Some(key) = key {
                parts.push(format!("KEY {}", quoted(key)));
            }
            parts.push(value.clone());
        }
    }
    parts.join(" ")
}

pub fn quoted(name: &str) -> String {
    if name.is_empty() || name.chars().any(|c| c.is_whitespace() || c == '"') {
        format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\""))
    } else {
        name.into()
    }
}

/// A key's or value's bytes as the grid shows them: UTF-8 text as it is (cut
/// at `cut`), anything else as hex and its size.
pub fn text(bytes: Option<&[u8]>, size: Option<usize>, cut: usize) -> Option<String> {
    let bytes = bytes?;
    let total = size.unwrap_or(0).max(bytes.len());
    let mut kept: &[u8] = bytes;
    let mut string = std::str::from_utf8(kept).ok();
    if string.is_none() && total > bytes.len() {
        for drop in 1..=3 {
            if string.is_none() && kept.len() > drop {
                let shorter = &kept[..kept.len() - drop];
                if let Ok(it) = std::str::from_utf8(shorter) {
                    string = Some(it);
                    kept = shorter;
                }
            }
        }
    }
    if let Some(string) = string
        && !string.chars().any(|c| (c as u32) < 0x20 && !matches!(c, '\n' | '\r' | '\t'))
    {
        let count = string.graphemes(true).count();
        if count > cut || total > kept.len() {
            return Some(format!(
                "{}… ({total} bytes)",
                string.graphemes(true).take(cut).collect::<String>()
            ));
        }
        return Some(string.to_string());
    }
    let shown: String = bytes.iter().take(32).map(|it| format!("{it:02x}")).collect();
    Some(format!("0x{shown}{} ({total} bytes)", if total > 32 { "…" } else { "" }))
}
