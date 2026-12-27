//! A log line, read: when, how bad, and its text as a person reads it — a
//! JSON line's message pulled out, the rest of it kept — whoever wrote it (a
//! container's log, a pod's).

use std::fmt;
use std::sync::LazyLock;

use icu_normalizer::ComposingNormalizerBorrowed;
use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::json;

/// How bad a line is, least first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Level {
    Trace,
    Debug,
    Info,
    Warning,
    Error,
    Fatal,
}

impl Level {
    /// `trace` … `fatal`, as the Swift app names it.
    pub fn name(self) -> &'static str {
        match self {
            Level::Trace => "trace",
            Level::Debug => "debug",
            Level::Info => "info",
            Level::Warning => "warning",
            Level::Error => "error",
            Level::Fatal => "fatal",
        }
    }

    /// A level's word, as loggers write it: `warn`, `ERR`, `crit`, Pino's
    /// and Bunyan's numbers (10 trace … 60 fatal).
    pub fn of(word: &str) -> Option<Level> {
        match word.to_lowercase().as_str() {
            "trace" => Some(Level::Trace),
            "debug" | "dbg" => Some(Level::Debug),
            "info" | "information" | "notice" => Some(Level::Info),
            "warn" | "warning" => Some(Level::Warning),
            "error" | "err" => Some(Level::Error),
            "fatal" | "panic" | "critical" | "crit" | "emergency" => Some(Level::Fatal),
            _ => match word.parse::<i64>().ok()? {
                10 => Some(Level::Trace),
                20 => Some(Level::Debug),
                30 => Some(Level::Info),
                40 => Some(Level::Warning),
                50 => Some(Level::Error),
                60 => Some(Level::Fatal),
                _ => None,
            },
        }
    }
}

impl fmt::Display for Level {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Which of the two a line was written to: stderr's unlevelled lines count
/// as warnings in a filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Stream {
    #[default]
    Stdout,
    Stderr,
}

/// One line of a log.
#[derive(Debug, Clone, Default)]
pub struct LogLine {
    pub stream: Stream,
    /// The timestamp its source put first (Docker's `timestamps=1`), as it
    /// was written: RFC 3339, a fraction perhaps.
    pub timestamp: Option<String>,
    pub level: Option<Level>,
    /// What is shown: a JSON line's `msg`/`message`, else the line.
    pub message: String,
    /// A JSON line's other fields, by name, each value as the Swift app
    /// printed it (`crate::json`).
    pub fields: Vec<(String, String)>,
    /// Whose it is in merged logs: a compose project's service; `None` in
    /// one source's own log.
    pub source: Option<String>,
    /// Whose stream it came from in a compose project's merged logs: its
    /// container — replicas share a service, never a container.
    pub container: Option<String>,
}

/// Equal when everything is, the fields compared as their `key=value`
/// texts — as the Swift app compares them.
impl PartialEq for LogLine {
    fn eq(&self, other: &Self) -> bool {
        self.stream == other.stream
            && self.timestamp == other.timestamp
            && self.level == other.level
            && self.message == other.message
            && self.source == other.source
            && self.container == other.container
            && self.fields.len() == other.fields.len()
            && self
                .fields
                .iter()
                .zip(&other.fields)
                .all(|(a, b)| format!("{}={}", a.0, a.1) == format!("{}={}", b.0, b.1))
    }
}

impl Eq for LogLine {}

impl LogLine {
    /// A line made by its source rather than read from text (a Kafka
    /// record's).
    pub fn new(timestamp: Option<&str>, level: Option<Level>, message: &str) -> LogLine {
        LogLine {
            timestamp: timestamp.map(str::to_owned),
            level,
            message: message.to_owned(),
            ..LogLine::default()
        }
    }

    /// About what it holds in memory: its text, its fields', and a little
    /// each.
    pub fn bytes(&self) -> usize {
        self.fields.iter().fold(
            self.message.len() + self.timestamp.as_ref().map_or(0, String::len) + 64,
            |sum, (key, value)| sum + key.len() + value.len() + 32,
        )
    }

    /// The line as plain text, as an agent reads it: its time, its level,
    /// its message, then a JSON line's fields.
    pub fn plain(&self) -> String {
        let level = self.level.map(|level| level.name().to_uppercase());
        let mut out = [self.timestamp.as_deref(), level.as_deref(), Some(self.message.as_str())]
            .into_iter()
            .flatten()
            .collect::<Vec<_>>()
            .join(" ");
        if !self.fields.is_empty() {
            out.push_str("  ");
            let fields: Vec<String> =
                self.fields.iter().map(|(key, value)| format!("{key}={value}")).collect();
            out.push_str(&fields.join(" "));
        }
        out
    }

    /// A line of text read: a leading RFC 3339 time when `timestamps`, colour
    /// codes out, a JSON object's message, level and fields, else a level
    /// near the start of the text.
    pub fn parse(
        raw: &str,
        stream: Stream,
        timestamps: bool,
        source: Option<&str>,
        container: Option<&str>,
    ) -> LogLine {
        let mut text = raw;
        let mut timestamp = None;
        // RFC 3339's shape only (a digit first, a T in it): a line's first
        // word that merely has a T ("Timeout reached") is no time.
        if timestamps && let Some((stamp, rest)) = leading_stamp(raw) {
            timestamp = Some(stamp.to_owned());
            text = rest;
        }
        let plain = strip_ansi(text);
        let line = |level, message: String, fields| LogLine {
            stream,
            timestamp: timestamp.clone(),
            level,
            message,
            fields,
            source: source.map(str::to_owned),
            container: container.map(str::to_owned),
        };
        if plain.starts_with('{')
            && let Some(object) = json::object(&plain)
        {
            let get =
                |key: &str| object.iter().find(|(name, _)| name == key).map(|(_, value)| value);
            let message_key = ["msg", "message", "Message", "MESSAGE", "event"]
                .into_iter()
                .find(|key| matches!(get(key), Some(json::Value::Str(_))));
            let level_key = ["level", "lvl", "severity", "Level", "levelname", "log.level"]
                .into_iter()
                .find(|key| get(key).is_some());
            let skipped = |key: &str| {
                Some(key) == message_key
                    || Some(key) == level_key
                    || ["time", "ts", "timestamp", "@timestamp"].contains(&key)
            };
            let nfc = ComposingNormalizerBorrowed::new_nfc();
            let mut keys: Vec<(String, &str)> = object
                .iter()
                .map(|(key, _)| (nfc.normalize(key).into_owned(), key.as_str()))
                .collect();
            keys.sort();
            let fields = keys
                .into_iter()
                .filter(|(_, key)| !skipped(key))
                .filter_map(|(_, key)| get(key).map(|value| (key.to_owned(), value.described())))
                .collect();
            let level = level_key.and_then(get).and_then(|value| Level::of(&value.described()));
            let message = match message_key.and_then(get) {
                Some(json::Value::Str(message)) => message.clone(),
                _ => plain.clone(),
            };
            return line(level, message, fields);
        }
        let level = inline_level(&plain);
        line(level, plain, Vec::new())
    }
}

/// The first word, as a time, and the text after the space: when the line
/// starts with an ASCII digit and the word holds a `T`. Read by characters as
/// a person sees them (a digit with an accent on it is no digit).
fn leading_stamp(raw: &str) -> Option<(&str, &str)> {
    let first = raw.graphemes(true).next()?;
    if first.len() != 1 || !first.as_bytes()[0].is_ascii_digit() {
        return None;
    }
    let (space, _) = raw.grapheme_indices(true).find(|(_, g)| *g == " ")?;
    let word = &raw[..space];
    if !word.graphemes(true).any(|g| g == "T") {
        return None;
    }
    Some((word, &raw[space + 1..]))
}

/// A line's level when it says one near its start: `level=error`,
/// `[ERROR]`, `ERROR:`, `|WARN|` — in its first 80 characters.
pub fn inline_level(line: &str) -> Option<Level> {
    static LEVEL: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"level=(\w+)").expect("a pattern"));
    // ICU's `$`: the end, or before a line's end that ends the text.
    const END: &str = r"(?:\z|\r\n\z|[\n\x0B\x0C\r\x{85}\x{2028}\x{2029}]\z)";
    static WORDS: LazyLock<Vec<(Regex, Level)>> = LazyLock::new(|| {
        ["FATAL", "PANIC", "ERROR", "WARNING", "WARN", "INFO", "DEBUG", "TRACE"]
            .into_iter()
            .map(|word| {
                let pattern = format!(r"(?:^|[\s\[|]){word}(?:[\]:|\s]|{END})");
                (Regex::new(&pattern).expect("a pattern"), Level::of(word).expect("a level"))
            })
            .collect()
    });
    let head = match line.grapheme_indices(true).nth(80) {
        Some((end, _)) => &line[..end],
        None => line,
    };
    if let Some(found) = LEVEL.captures(head) {
        return Level::of(&found[1]);
    }
    WORDS.iter().find(|(pattern, _)| pattern.is_match(head)).map(|(_, level)| *level)
}

/// Colour codes out: the line is searched and shown as text (the terminal
/// tab shows it in colour).
pub fn strip_ansi(text: &str) -> String {
    static CSI: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"\x1B\[[0-9;?]*[ -/]*[@-~]").expect("a pattern"));
    if !text.contains('\u{1B}') {
        return text.to_owned();
    }
    CSI.replace_all(text, "").into_owned()
}

/// A piece of a log (one of Docker's chunks) as its lines: split on any
/// newline — `\r\n`, `\r`, `\n`, `\u{0B}`, `\u{0C}`, `\u{85}`, `\u{2028}`,
/// `\u{2029}` —, empty lines left out, each line parsed.
pub fn lines_of(
    text: &str,
    stream: Stream,
    timestamps: bool,
    source: Option<&str>,
    container: Option<&str>,
) -> Vec<LogLine> {
    text.split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
        .filter(|piece| !piece.is_empty())
        .map(|piece| LogLine::parse(piece, stream, timestamps, source, container))
        .collect()
}
