//! Prometheus, Loki and Tempo as the database client reads them: a query's
//! time window, what came back (series, log lines, traces, a trace's spans)
//! parsed from each API's JSON, the grid's rows, and a console's text as
//! queries. Swift's `TimeRange`, `ObservabilityRefresh`, `MetricSeries`,
//! `LogLevel`, `LokiLine`, `TraceDetail`, `ObservabilityParse`,
//! `ObservabilityRows` and `ObservabilityText`.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::LazyLock;

use jiff::Timestamp;
use jiff::tz::TimeZone;
use regex::Regex;
use serde_json::{Map, Value};
use unicode_segmentation::UnicodeSegmentation;

use crate::completion::{Candidate, CandidateKind};
use crate::connection::Kind;
use crate::number::{double, swift_text};
use crate::result::QueryResult;
use crate::units;

const SPACE: &str = r"[\t\n\f\r\p{Z}]";

fn is_blank(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// Swift's `Character.isHexDigit`: ASCII's and their fullwidth forms.
fn is_hex_digit(c: char) -> bool {
    c.is_ascii_hexdigit()
        || matches!(c, '\u{FF10}'..='\u{FF19}' | '\u{FF21}'..='\u{FF26}' | '\u{FF41}'..='\u{FF46}')
}

fn graphemes(text: &str) -> Vec<&str> {
    text.graphemes(true).collect()
}

fn first_char(grapheme: &str) -> char {
    grapheme.chars().next().unwrap_or_default()
}

/// The first `count` characters.
fn prefix(text: &str, count: usize) -> String {
    text.graphemes(true).take(count).collect()
}

// MARK: The window

/// The window a query looks at: the last so long, up to now — or from one
/// time to another (seconds since 1970).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TimeRange {
    M5,
    M15,
    M30,
    H1,
    H3,
    H6,
    H12,
    D1,
    D2,
    D7,
    Custom { start: f64, end: f64 },
}

impl TimeRange {
    pub const ALL: [TimeRange; 10] = [
        TimeRange::M5,
        TimeRange::M15,
        TimeRange::M30,
        TimeRange::H1,
        TimeRange::H3,
        TimeRange::H6,
        TimeRange::H12,
        TimeRange::D1,
        TimeRange::D2,
        TimeRange::D7,
    ];

    pub fn id(&self) -> String {
        match self {
            TimeRange::Custom { start, end } => format!("custom-{}-{}", *start as i64, *end as i64),
            _ => self.raw_value().into(),
        }
    }

    pub fn raw_value(&self) -> &'static str {
        match self {
            TimeRange::M5 => "5m",
            TimeRange::M15 => "15m",
            TimeRange::M30 => "30m",
            TimeRange::H1 => "1h",
            TimeRange::H3 => "3h",
            TimeRange::H6 => "6h",
            TimeRange::H12 => "12h",
            TimeRange::D1 => "24h",
            TimeRange::D2 => "2d",
            TimeRange::D7 => "7d",
            TimeRange::Custom { .. } => "custom",
        }
    }

    pub fn is_custom(&self) -> bool {
        matches!(self, TimeRange::Custom { .. })
    }

    /// A window from `start` to `end`, the earlier first, a second at least.
    pub fn between(start: f64, end: f64) -> TimeRange {
        let (from, to) = if start <= end { (start, end) } else { (end, start) };
        TimeRange::Custom { start: from, end: to.max(from + 1.0) }
    }

    pub fn seconds(&self) -> f64 {
        match self {
            TimeRange::Custom { start, end } => (end - start).max(1.0),
            TimeRange::M5 => 300.0,
            TimeRange::M15 => 900.0,
            TimeRange::M30 => 1800.0,
            TimeRange::H1 => 3600.0,
            TimeRange::H3 => 10800.0,
            TimeRange::H6 => 21600.0,
            TimeRange::H12 => 43200.0,
            TimeRange::D1 => 86400.0,
            TimeRange::D2 => 172_800.0,
            TimeRange::D7 => 604_800.0,
        }
    }

    pub fn title(&self, zone: &TimeZone) -> String {
        match self {
            TimeRange::M5 => "Last 5 minutes".into(),
            TimeRange::M15 => "Last 15 minutes".into(),
            TimeRange::M30 => "Last 30 minutes".into(),
            TimeRange::H1 => "Last hour".into(),
            TimeRange::H3 => "Last 3 hours".into(),
            TimeRange::H6 => "Last 6 hours".into(),
            TimeRange::H12 => "Last 12 hours".into(),
            TimeRange::D1 => "Last 24 hours".into(),
            TimeRange::D2 => "Last 2 days".into(),
            TimeRange::D7 => "Last 7 days".into(),
            TimeRange::Custom { start, end } => span(*start, *end, zone),
        }
    }

    /// As a sentence says it: "the last hour", "from … to …".
    pub fn phrase(&self, zone: &TimeZone) -> String {
        let title = self.title(zone);
        if self.is_custom() {
            format!("window from {}", title.replace(" – ", " to "))
        } else {
            title.to_lowercase()
        }
    }

    pub fn window(&self, now: f64) -> (f64, f64) {
        match self {
            TimeRange::Custom { start, end } => (*start, *end),
            _ => (now - self.seconds(), now),
        }
    }

    /// A graph's resolution: about 300 points, never under a second.
    pub fn step(&self) -> i64 {
        ((self.seconds() / 300.0) as i64).max(1)
    }
}

fn zoned(seconds: f64, zone: &TimeZone) -> Option<jiff::ZonedDateTime> {
    let whole = seconds.floor();
    let nanos = ((seconds - whole) * 1e9) as i32;
    Timestamp::new(whole as i64, nanos).ok().map(|it| it.to_zoned_datetime(zone.clone()))
}

/// `2026-12-05 14:00 – 15:30`, the day said once when it is one.
pub fn span(start: f64, end: f64, zone: &TimeZone) -> String {
    let (Some(from), Some(to)) = (zoned(start, zone), zoned(end, zone)) else {
        return String::new();
    };
    let same_day = from.date() == to.date();
    format!(
        "{} – {}",
        from.strftime("%Y-%m-%d %H:%M"),
        if same_day {
            to.strftime("%H:%M").to_string()
        } else {
            to.strftime("%Y-%m-%d %H:%M").to_string()
        }
    )
}

/// How often a PromQL graph is asked again while its console shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refresh {
    Off,
    S10,
    S30,
    M1,
    M5,
}

impl Refresh {
    pub const ALL: [Refresh; 5] =
        [Refresh::Off, Refresh::S10, Refresh::S30, Refresh::M1, Refresh::M5];

    pub fn id(self) -> &'static str {
        match self {
            Refresh::Off => "off",
            Refresh::S10 => "s10",
            Refresh::S30 => "s30",
            Refresh::M1 => "m1",
            Refresh::M5 => "m5",
        }
    }

    pub fn seconds(self) -> Option<i64> {
        match self {
            Refresh::Off => None,
            Refresh::S10 => Some(10),
            Refresh::S30 => Some(30),
            Refresh::M1 => Some(60),
            Refresh::M5 => Some(300),
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Refresh::Off => "Off",
            Refresh::S10 => "Every 10 seconds",
            Refresh::S30 => "Every 30 seconds",
            Refresh::M1 => "Every minute",
            Refresh::M5 => "Every 5 minutes",
        }
    }
}

// MARK: What came back

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Seconds since 1970.
    pub time: f64,
    pub value: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MetricSeries {
    pub labels: BTreeMap<String, String>,
    pub points: Vec<Point>,
}

impl MetricSeries {
    pub fn id(&self) -> String {
        signature(&self.labels)
    }

    pub fn name(&self) -> Option<&str> {
        self.labels.get("__name__").map(String::as_str)
    }
}

/// `name{a="b", c="d"}`, as Prometheus prints a series.
pub fn signature(labels: &BTreeMap<String, String>) -> String {
    let rest: Vec<String> = labels
        .iter()
        .filter(|(key, _)| *key != "__name__")
        .map(|(key, value)| format!("{key}=\"{value}\""))
        .collect();
    let name = labels.get("__name__").map(String::as_str).unwrap_or_default();
    if rest.is_empty() {
        if name.is_empty() { "{}".into() } else { name.into() }
    } else {
        format!("{name}{{{}}}", rest.join(", "))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogLevel {
    Critical,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

static LEVEL_PATTERNS: LazyLock<[Regex; 2]> = LazyLock::new(|| {
    [
        Regex::new(&format!(r#"(?i)\b(?:level|lvl|severity){SPACE}*[=:]{SPACE}*"?([a-z]+)"#))
            .expect("a pattern"),
        Regex::new(&format!(r#"(?i)"(?:level|severity)"{SPACE}*:{SPACE}*"([a-z]+)""#))
            .expect("a pattern"),
    ]
});

/// Swift's `split(whereSeparator: { !$0.isLetter })` over characters.
fn letter_words(text: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for grapheme in text.graphemes(true) {
        if first_char(grapheme).is_alphabetic() {
            current.push_str(grapheme);
        } else if !current.is_empty() {
            words.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

impl LogLevel {
    pub fn name(self) -> &'static str {
        match self {
            LogLevel::Critical => "critical",
            LogLevel::Error => "error",
            LogLevel::Warn => "warn",
            LogLevel::Info => "info",
            LogLevel::Debug => "debug",
            LogLevel::Trace => "trace",
        }
    }

    /// The level a line says it is: its `level` label, else `level=error`,
    /// `"level":"error"`, or a bare ERROR / WARN… near its start.
    pub fn of(line: &str, labels: &BTreeMap<String, String>) -> Option<LogLevel> {
        for key in ["level", "detected_level", "severity", "lvl"] {
            if let Some(level) = labels.get(key).and_then(|it| LogLevel::named(it)) {
                return Some(level);
            }
        }
        let head = prefix(line, 300);
        for pattern in LEVEL_PATTERNS.iter() {
            if let Some(found) = pattern.find(&head)
                && let Some(level) =
                    letter_words(found.as_str()).last().and_then(|it| LogLevel::named(it))
            {
                return Some(level);
            }
        }
        for word in letter_words(&prefix(&head, 120)).into_iter().take(8) {
            if word.graphemes(true).count() >= 4
                && word == word.to_uppercase()
                && let Some(level) = LogLevel::named(&word)
            {
                return Some(level);
            }
        }
        None
    }

    pub fn named(text: &str) -> Option<LogLevel> {
        Some(match text.to_lowercase().as_str() {
            "critical" | "crit" | "fatal" | "panic" | "emerg" | "alert" => LogLevel::Critical,
            "error" | "err" | "eror" => LogLevel::Error,
            "warn" | "warning" => LogLevel::Warn,
            "info" | "information" | "notice" => LogLevel::Info,
            "debug" | "dbug" => LogLevel::Debug,
            "trace" => LogLevel::Trace,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct LokiLine {
    /// Nanoseconds since 1970, as Loki says it.
    pub nanos: i64,
    pub labels: BTreeMap<String, String>,
    pub line: String,
    /// Where it was among lines of the same instant.
    pub index: usize,
}

static TRACE_ID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(r#"(?i)trace[_-]?id"?{SPACE}*[=:]{SPACE}*"?([0-9a-f]{{16,32}})\b"#))
        .expect("a pattern")
});

impl LokiLine {
    pub fn time(&self) -> f64 {
        self.nanos as f64 / 1e9
    }

    pub fn level(&self) -> Option<LogLevel> {
        LogLevel::of(&self.line, &self.labels)
    }

    pub fn trace_id(&self) -> Option<String> {
        trace_id(&self.line, &self.labels)
    }
}

/// A trace id a line or its labels carry.
pub fn trace_id(line: &str, labels: &BTreeMap<String, String>) -> Option<String> {
    for key in ["traceID", "trace_id", "traceId", "TraceId"] {
        if let Some(value) = labels.get(key)
            && is_trace_id(value)
        {
            return Some(value.clone());
        }
    }
    let found = TRACE_ID.find(line)?.as_str();
    let id = found.split(|c: char| !is_hex_digit(c)).rfind(|it| !it.is_empty())?;
    is_trace_id(id).then(|| id.to_string())
}

/// 16 to 32 hex digits: Tempo's search gives ids without their leading zeros.
pub fn is_trace_id(text: &str) -> bool {
    let count = text.graphemes(true).count();
    (16..=32).contains(&count)
        && text.graphemes(true).all(|it| it.chars().count() == 1 && is_hex_digit(first_char(it)))
}

#[derive(Clone, Debug, PartialEq)]
pub struct TraceSummary {
    pub id: String,
    pub service: String,
    pub name: String,
    /// Seconds since 1970.
    pub start: f64,
    pub duration_ms: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TraceSpan {
    pub id: String,
    pub parent: Option<String>,
    pub service: String,
    pub name: String,
    pub kind: String,
    pub start_nanos: i64,
    pub end_nanos: i64,
    pub failed: bool,
    pub attributes: Vec<(String, String)>,
}

impl TraceSpan {
    pub fn duration_ms(&self) -> f64 {
        (self.end_nanos - self.start_nanos) as f64 / 1e6
    }
}

/// A trace's spans, in the order a waterfall draws them.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceDetail {
    pub id: String,
    pub spans: Vec<TraceSpan>,
}

impl TraceDetail {
    pub fn start(&self) -> i64 {
        self.spans.iter().map(|it| it.start_nanos).min().unwrap_or(0)
    }

    pub fn end(&self) -> i64 {
        self.spans.iter().map(|it| it.end_nanos).max().unwrap_or(0)
    }

    pub fn duration_ms(&self) -> f64 {
        (self.end() - self.start()) as f64 / 1e6
    }

    pub fn services(&self) -> Vec<String> {
        let mut seen: Vec<String> = Vec::new();
        for (span, _) in self.rows() {
            if !seen.contains(&span.service) {
                seen.push(span.service.clone());
            }
        }
        seen
    }

    /// Each span under its parent, siblings by start; its depth beside it.
    pub fn rows(&self) -> Vec<(&TraceSpan, usize)> {
        let ids: HashSet<&str> = self.spans.iter().map(|it| it.id.as_str()).collect();
        let mut children: HashMap<&str, Vec<&TraceSpan>> = HashMap::new();
        let mut roots: Vec<&TraceSpan> = Vec::new();
        for span in &self.spans {
            match &span.parent {
                Some(parent) if ids.contains(parent.as_str()) && *parent != span.id => {
                    children.entry(parent.as_str()).or_default().push(span)
                }
                _ => roots.push(span),
            }
        }
        fn walk<'a>(
            span: &'a TraceSpan,
            depth: usize,
            children: &HashMap<&str, Vec<&'a TraceSpan>>,
            visited: &mut HashSet<&'a str>,
            out: &mut Vec<(&'a TraceSpan, usize)>,
        ) {
            if !visited.insert(span.id.as_str()) {
                return;
            }
            out.push((span, depth));
            let mut under = children.get(span.id.as_str()).cloned().unwrap_or_default();
            under.sort_by_key(|it| it.start_nanos);
            for child in under {
                walk(child, depth + 1, children, visited, out);
            }
        }
        roots.sort_by_key(|it| it.start_nanos);
        let mut out = Vec::new();
        let mut visited = HashSet::new();
        for root in roots {
            walk(root, 0, &children, &mut visited, &mut out);
        }
        out
    }
}

/// What an observability query gave back, beyond the grid's rows.
#[derive(Clone, Debug, PartialEq)]
pub enum Payload {
    Series(Vec<MetricSeries>),
    Logs(Vec<LokiLine>),
    Traces(Vec<TraceSummary>),
    Trace(TraceDetail),
}

// MARK: Reading the APIs' answers

fn object(data: &[u8]) -> Result<Map<String, Value>, String> {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        let head = String::from_utf8_lossy(&data[..data.len().min(500)]).into_owned();
        let text = units::trim_space(&head);
        return Err(if text.is_empty() {
            "The server answered nothing.".into()
        } else {
            text.into()
        });
    };
    if object.get("status").and_then(Value::as_str) == Some("error") {
        return Err(object
            .get("error")
            .and_then(Value::as_str)
            .unwrap_or("The query failed.")
            .into());
    }
    Ok(object)
}

/// `as? [String: String]`: every value text, else nothing.
fn strings_map(value: Option<&Value>) -> Option<BTreeMap<String, String>> {
    value?
        .as_object()?
        .iter()
        .map(|(key, value)| Some((key.clone(), value.as_str()?.to_string())))
        .collect()
}

fn string_list(value: Option<&Value>) -> Option<Vec<String>> {
    value?.as_array()?.iter().map(|it| it.as_str().map(String::from)).collect()
}

fn objects(value: Option<&Value>) -> Option<Vec<&Map<String, Value>>> {
    value?.as_array()?.iter().map(Value::as_object).collect()
}

fn number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(n) => n.as_f64(),
        Value::Bool(b) => Some(if *b { 1.0 } else { 0.0 }),
        Value::String(s) => double(s),
        _ => None,
    }
}

/// Swift's `Int64(text)`.
fn int64(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.bytes().all(|it| it.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

fn nanos(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::String(s) => int64(s),
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|it| it as i64)),
        Value::Bool(b) => Some(i64::from(*b)),
        _ => None,
    }
}

/// Prometheus's (and Loki's metric queries') `data`: all as series.
pub fn prometheus(data: &[u8]) -> Result<Vec<MetricSeries>, String> {
    let object = object(data)?;
    let body = object.get("data").and_then(Value::as_object).ok_or("No data in the answer.")?;
    Ok(series(body))
}

fn point(pair: &Value) -> Option<Point> {
    let pair = pair.as_array().filter(|it| it.len() == 2)?;
    Some(Point { time: number(Some(&pair[0]))?, value: number(Some(&pair[1]))? })
}

pub fn series(body: &Map<String, Value>) -> Vec<MetricSeries> {
    let kind = body.get("resultType").and_then(Value::as_str).unwrap_or_default();
    match kind {
        "matrix" | "vector" => objects(body.get("result"))
            .unwrap_or_default()
            .iter()
            .map(|item| {
                let labels = strings_map(item.get("metric")).unwrap_or_default();
                let points = if kind == "matrix" {
                    item.get("values")
                        .and_then(Value::as_array)
                        .map(|it| it.iter().filter_map(point).collect())
                        .unwrap_or_default()
                } else {
                    item.get("value").and_then(point).into_iter().collect()
                };
                MetricSeries { labels, points }
            })
            .collect(),
        "scalar" | "string" => body
            .get("result")
            .and_then(point)
            .map(|it| MetricSeries { labels: BTreeMap::new(), points: vec![it] })
            .into_iter()
            .collect(),
        _ => Vec::new(),
    }
}

/// Loki's query_range: streams of lines (newest first) — or, for a metric
/// query, series.
pub fn loki(data: &[u8]) -> Result<Payload, String> {
    let object = object(data)?;
    let body = object.get("data").and_then(Value::as_object).ok_or("No data in the answer.")?;
    if body.get("resultType").and_then(Value::as_str) != Some("streams") {
        return Ok(Payload::Series(series(body)));
    }
    let mut lines = Vec::new();
    for stream in objects(body.get("result")).unwrap_or_default() {
        let labels = strings_map(stream.get("stream")).unwrap_or_default();
        let values: Vec<&Vec<Value>> = stream
            .get("values")
            .and_then(Value::as_array)
            .and_then(|it| it.iter().map(Value::as_array).collect())
            .unwrap_or_default();
        for value in values {
            if value.len() < 2 {
                continue;
            }
            let (Some(ns), Some(line)) = (nanos(Some(&value[0])), value[1].as_str()) else {
                continue;
            };
            // A third element: structured metadata (traceID among them).
            let mut all = labels.clone();
            if value.len() > 2
                && let Some(meta) = value[2].as_object()
            {
                let found = strings_map(meta.get("structuredMetadata"))
                    .or_else(|| strings_map(value.get(2)))
                    .unwrap_or_default();
                for (key, text) in found {
                    all.entry(key).or_insert(text);
                }
            }
            lines.push(LokiLine { nanos: ns, labels: all, line: line.into(), index: 0 });
        }
    }
    Ok(Payload::Logs(ordered(lines)))
}

/// Newest first; lines of one instant keep their order.
pub fn ordered(lines: Vec<LokiLine>) -> Vec<LokiLine> {
    let mut seen: HashMap<i64, usize> = HashMap::new();
    let mut numbered = lines;
    for line in &mut numbered {
        let count = seen.entry(line.nanos).or_insert(0);
        line.index = *count;
        *count += 1;
    }
    numbered.sort_by(|a, b| b.nanos.cmp(&a.nanos).then(a.index.cmp(&b.index)));
    numbered
}

/// `{"status":"success","data":["a","b"]}` — labels, values, metric names.
pub fn names(data: &[u8]) -> Result<Vec<String>, String> {
    let object = object(data)?;
    let mut names = string_list(object.get("data")).unwrap_or_default();
    names.sort();
    Ok(names)
}

/// Seconds since 1970 of `Date.distantPast`.
pub const DISTANT_PAST: f64 = -62_135_769_600.0;

/// Tempo's /api/search.
pub fn tempo_search(data: &[u8]) -> Result<Vec<TraceSummary>, String> {
    let object = object(data)?;
    Ok(objects(object.get("traces"))
        .unwrap_or_default()
        .iter()
        .filter_map(|trace| {
            let id = trace.get("traceID")?.as_str()?;
            Some(TraceSummary {
                id: id.into(),
                service: trace
                    .get("rootServiceName")
                    .and_then(Value::as_str)
                    .unwrap_or("<root span not yet received>")
                    .into(),
                name: trace.get("rootTraceName").and_then(Value::as_str).unwrap_or_default().into(),
                start: nanos(trace.get("startTimeUnixNano"))
                    .map_or(DISTANT_PAST, |it| it as f64 / 1e9),
                duration_ms: number(trace.get("durationMs")).unwrap_or(0.0),
            })
        })
        .collect())
}

/// Tempo's tags: v2's scopes, or v1's names.
pub fn tempo_tags(data: &[u8]) -> Result<Vec<String>, String> {
    let object = object(data)?;
    if let Some(scopes) = objects(object.get("scopes")) {
        let mut out = Vec::new();
        for scope in scopes {
            let name = scope.get("name").and_then(Value::as_str).unwrap_or_default();
            for tag in string_list(scope.get("tags")).unwrap_or_default() {
                out.push(if name == "intrinsic" || name.is_empty() {
                    tag
                } else {
                    format!("{name}.{tag}")
                });
            }
        }
        let rank = |tag: &str| {
            if tag.starts_with("resource.") {
                0
            } else if tag.starts_with("span.") {
                1
            } else {
                2
            }
        };
        out.sort_by(|a, b| (rank(a), a).cmp(&(rank(b), b)));
        return Ok(out);
    }
    let mut names = string_list(object.get("tagNames")).unwrap_or_default();
    names.sort();
    Ok(names)
}

/// Tempo's tag values: v2's `[{type, value}]` or v1's strings.
pub fn tempo_values(data: &[u8]) -> Result<Vec<String>, String> {
    let object = object(data)?;
    let mut values: Vec<String> = object
        .get("tagValues")
        .and_then(Value::as_array)
        .map(|it| {
            it.iter()
                .filter_map(|value| {
                    value
                        .as_str()
                        .or_else(|| {
                            value.as_object().and_then(|it| it.get("value")).and_then(Value::as_str)
                        })
                        .map(String::from)
                })
                .collect()
        })
        .unwrap_or_default();
    values.sort();
    Ok(values)
}

/// A trace as Tempo gives it in JSON: OTLP's `batches` or `resourceSpans`.
/// A span without an id is given `fallback_id`'s answer.
pub fn tempo_trace(
    data: &[u8],
    id: &str,
    fallback_id: &mut dyn FnMut() -> String,
) -> Result<TraceDetail, String> {
    let mut object = object(data)?;
    if let Some(Value::Object(inner)) = object.get("trace").cloned() {
        object = inner;
    }
    let batches = objects(object.get("batches"))
        .or_else(|| objects(object.get("resourceSpans")))
        .unwrap_or_default();
    if batches.is_empty() {
        return Err(format!("No trace {id} — not found, or not yet complete."));
    }
    let mut spans = Vec::new();
    for batch in batches {
        let resource = attributes(
            batch.get("resource").and_then(Value::as_object).and_then(|it| it.get("attributes")),
        );
        let service = resource
            .iter()
            .find(|it| it.0 == "service.name")
            .map_or("unknown".to_string(), |it| it.1.clone());
        let scopes = objects(batch.get("scopeSpans"))
            .or_else(|| objects(batch.get("instrumentationLibrarySpans")))
            .unwrap_or_default();
        for scope in scopes {
            for span in objects(scope.get("spans")).unwrap_or_default() {
                let code =
                    span.get("status").and_then(Value::as_object).and_then(|it| it.get("code"));
                let failed = match code {
                    Some(Value::String(text)) => text.contains("ERROR"),
                    Some(Value::Number(n)) => n.as_f64() == Some(2.0),
                    _ => false,
                };
                let parent = span
                    .get("parentSpanId")
                    .and_then(Value::as_str)
                    .filter(|it| !it.is_empty())
                    .map(hex_id);
                let mut all = attributes(span.get("attributes"));
                all.extend(
                    resource.iter().map(|(key, value)| (format!("resource.{key}"), value.clone())),
                );
                spans.push(TraceSpan {
                    id: hex_id(
                        &span
                            .get("spanId")
                            .and_then(Value::as_str)
                            .map_or_else(&mut *fallback_id, String::from),
                    ),
                    parent,
                    service: service.clone(),
                    name: span.get("name").and_then(Value::as_str).unwrap_or_default().into(),
                    kind: span
                        .get("kind")
                        .and_then(Value::as_str)
                        .map(|it| it.replace("SPAN_KIND_", "").to_lowercase())
                        .unwrap_or_default(),
                    start_nanos: nanos(span.get("startTimeUnixNano")).unwrap_or(0),
                    end_nanos: nanos(span.get("endTimeUnixNano")).unwrap_or(0),
                    failed,
                    attributes: all,
                });
            }
        }
    }
    Ok(TraceDetail { id: id.into(), spans })
}

/// An id as hex: kept when it is, else base64 decoded.
pub fn hex_id(text: &str) -> String {
    let count = text.graphemes(true).count();
    if (count == 16 || count == 32)
        && text.graphemes(true).all(|it| it.chars().count() == 1 && is_hex_digit(first_char(it)))
    {
        return text.to_lowercase();
    }
    match crate::mongo::base64_decode(text) {
        Some(data) => data.iter().map(|it| format!("{it:02x}")).collect(),
        None => text.into(),
    }
}

pub fn attributes(value: Option<&Value>) -> Vec<(String, String)> {
    objects(value)
        .unwrap_or_default()
        .iter()
        .filter_map(|item| {
            Some((item.get("key")?.as_str()?.to_string(), attribute_value(item.get("value"))))
        })
        .collect()
}

/// A value as Swift's `"\(any)"` says one of JSON's.
fn described(value: &Value) -> String {
    match value {
        Value::String(s) => s.clone(),
        Value::Bool(b) => if *b { "1" } else { "0" }.into(),
        Value::Number(n) => n.as_i64().map_or_else(
            || n.as_f64().map(swift_number_text).unwrap_or_default(),
            |it| it.to_string(),
        ),
        Value::Null => "<null>".into(),
        other => other.to_string(),
    }
}

/// NSNumber's description of a double: its shortest digits, no `.0`.
fn swift_number_text(value: f64) -> String {
    let text = swift_text(value);
    text.strip_suffix(".0").map(String::from).unwrap_or(text)
}

fn attribute_value(value: Option<&Value>) -> String {
    let Some(value) = value.and_then(Value::as_object) else { return String::new() };
    if let Some(s) = value.get("stringValue").and_then(Value::as_str) {
        return s.into();
    }
    if let Some(n) = value.get("intValue") {
        return described(n);
    }
    if let Some(n) = value.get("doubleValue") {
        return described(n);
    }
    if let Some(b) = value.get("boolValue").and_then(Value::as_bool) {
        return if b { "true" } else { "false" }.into();
    }
    if let Some(array) = value
        .get("arrayValue")
        .and_then(Value::as_object)
        .and_then(|it| it.get("values"))
        .and_then(Value::as_array)
    {
        return format!(
            "[{}]",
            array.iter().map(|it| attribute_value(Some(it))).collect::<Vec<_>>().join(", ")
        );
    }
    String::new()
}

fn table(columns: &[&str], rows: Vec<Vec<Option<String>>>) -> QueryResult {
    QueryResult {
        columns: columns.iter().map(|it| (*it).to_string()).collect(),
        types: columns.iter().map(|_| String::new()).collect(),
        rows,
        ..QueryResult::default()
    }
}

/// Prometheus's /api/v1/targets: each active target, its health.
pub fn targets(data: &[u8]) -> Result<QueryResult, String> {
    let object = object(data)?;
    let active = objects(
        object.get("data").and_then(Value::as_object).and_then(|it| it.get("activeTargets")),
    )
    .unwrap_or_default();
    let mut rows: Vec<Vec<Option<String>>> = active
        .iter()
        .map(|target| {
            let labels = strings_map(target.get("labels")).unwrap_or_default();
            let text = |key: &str| target.get(key).and_then(Value::as_str).map(String::from);
            vec![
                labels.get("job").cloned(),
                text("scrapeUrl"),
                text("health"),
                target
                    .get("lastScrapeDuration")
                    .and_then(Value::as_f64)
                    .map(|it| format!("{:.0} ms", it * 1000.0)),
                text("lastError"),
            ]
        })
        .collect();
    let key = |row: &Vec<Option<String>>| {
        (row[2].clone().unwrap_or_default(), row[0].clone().unwrap_or_default())
    };
    rows.sort_by_key(key);
    Ok(table(&["job", "endpoint", "health", "scrape", "error"], rows))
}

/// Prometheus's /api/v1/alerts: what fires and what is pending.
pub fn alerts(data: &[u8]) -> Result<QueryResult, String> {
    let object = object(data)?;
    let alerts =
        objects(object.get("data").and_then(Value::as_object).and_then(|it| it.get("alerts")))
            .unwrap_or_default();
    let rows = alerts
        .iter()
        .map(|alert| {
            let labels = strings_map(alert.get("labels")).unwrap_or_default();
            let annotations = strings_map(alert.get("annotations")).unwrap_or_default();
            let text = |key: &str| alert.get(key).and_then(Value::as_str).map(String::from);
            let rest: BTreeMap<String, String> = labels
                .iter()
                .filter(|(key, _)| *key != "alertname" && *key != "severity")
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            vec![
                labels.get("alertname").cloned(),
                text("state"),
                labels.get("severity").cloned(),
                text("activeAt"),
                annotations.get("summary").or_else(|| annotations.get("description")).cloned(),
                Some(signature(&rest)),
            ]
        })
        .collect();
    Ok(table(&["alert", "state", "severity", "since", "summary", "labels"], rows))
}

// MARK: As the grid shows it

pub fn result(payload: &Payload, limit: usize) -> QueryResult {
    let mut result = match payload {
        Payload::Series(series) => {
            let mut keys: Vec<String> = Vec::new();
            for item in series {
                for key in item.labels.keys() {
                    if key != "__name__" && !keys.contains(key) {
                        keys.push(key.clone());
                    }
                }
            }
            let named = series.iter().any(|it| it.name().is_some());
            let mut columns: Vec<&str> = if named { vec!["metric"] } else { Vec::new() };
            columns.extend(keys.iter().map(String::as_str));
            columns.extend(["value", "min", "max"]);
            let rows = series
                .iter()
                .map(|item| {
                    let values: Vec<f64> = item.points.iter().map(|it| it.value).collect();
                    let mut row: Vec<Option<String>> =
                        if named { vec![item.name().map(String::from)] } else { Vec::new() };
                    row.extend(keys.iter().map(|key| item.labels.get(key).cloned()));
                    row.push(values.last().map(|it| format(*it)));
                    row.push(swift_min(&values).map(format));
                    row.push(swift_max(&values).map(format));
                    row
                })
                .collect();
            table(&columns, rows)
        }
        Payload::Logs(lines) => table(
            &["time", "labels", "line"],
            lines
                .iter()
                .map(|it| {
                    vec![
                        Some(timestamp(it.time())),
                        Some(signature(&it.labels)),
                        Some(it.line.clone()),
                    ]
                })
                .collect(),
        ),
        Payload::Traces(traces) => table(
            &["trace id", "service", "name", "start", "duration"],
            traces
                .iter()
                .map(|it| {
                    vec![
                        Some(it.id.clone()),
                        Some(it.service.clone()),
                        Some(it.name.clone()),
                        Some(timestamp(it.start)),
                        Some(milliseconds(it.duration_ms)),
                    ]
                })
                .collect(),
        ),
        Payload::Trace(trace) => {
            let start = trace.start();
            table(
                &["service", "span", "start", "duration", "status"],
                trace
                    .rows()
                    .iter()
                    .map(|(span, depth)| {
                        vec![
                            Some(span.service.clone()),
                            Some(format!("{}{}", "  ".repeat(*depth), span.name)),
                            Some(milliseconds((span.start_nanos - start) as f64 / 1e6)),
                            Some(milliseconds(span.duration_ms())),
                            Some(if span.failed { "error" } else { "ok" }.into()),
                        ]
                    })
                    .collect(),
            )
        }
    };
    if result.rows.len() > limit {
        result.rows.truncate(limit);
        result.truncated = true;
    }
    result
}

/// Swift's `min()` over doubles: `<`, the first kept, a NaN never less.
fn swift_min(values: &[f64]) -> Option<f64> {
    let mut found = *values.first()?;
    for value in &values[1..] {
        if *value < found {
            found = *value;
        }
    }
    Some(found)
}

fn swift_max(values: &[f64]) -> Option<f64> {
    let mut found = *values.first()?;
    for value in &values[1..] {
        if *value > found {
            found = *value;
        }
    }
    Some(found)
}

pub fn format(value: f64) -> String {
    if value.is_nan() {
        return "NaN".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "+Inf" } else { "-Inf" }.into();
    }
    if value == value.round() && value.abs() < 1e15 {
        return (value as i64).to_string();
    }
    printf_g(value, 6)
}

/// C's `%.<precision>g`.
pub fn printf_g(value: f64, precision: usize) -> String {
    let precision = precision.max(1);
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let written = format!("{:.*e}", precision - 1, value);
    let (mantissa, power) = written.split_once('e').unwrap_or((&written, "0"));
    let power: i64 = power.parse().unwrap_or(0);
    let strip = |text: &str| -> String {
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_string()
        } else {
            text.to_string()
        }
    };
    if power < -4 || power >= precision as i64 {
        format!("{}e{}{:02}", strip(mantissa), if power < 0 { '-' } else { '+' }, power.abs())
    } else {
        strip(&format!("{:.*}", (precision as i64 - 1 - power) as usize, value))
    }
}

pub fn milliseconds(ms: f64) -> String {
    if ms < 1.0 {
        format!("{:.0} µs", ms * 1000.0)
    } else if ms < 1000.0 {
        format!("{ms:.1} ms")
    } else {
        format!("{:.2} s", ms / 1000.0)
    }
}

/// ISO 8601 to the millisecond, in UTC, as ISO8601DateFormatter writes it:
/// rounded to the millisecond, and before 15 October 1582 in the Julian
/// calendar, as Foundation's Gregorian calendar has it.
pub fn timestamp(seconds: f64) -> String {
    let millis = (seconds * 1000.0).round();
    if !millis.is_finite() {
        return String::new();
    }
    let millis = millis as i64;
    let (whole, rest) = (millis.div_euclid(1000), millis.rem_euclid(1000));
    let days = whole.div_euclid(86_400);
    let of_day = whole.rem_euclid(86_400);
    let (year, month, day) = if days < GREGORIAN_START { julian(days) } else { gregorian(days) };
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}.{rest:03}Z",
        of_day / 3600,
        of_day / 60 % 60,
        of_day % 60
    )
}

/// 15 October 1582, in days since 1970.
const GREGORIAN_START: i64 = -141_427;

/// Days since 1970 as a proleptic Gregorian date (Howard Hinnant's).
fn gregorian(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

/// Days since 1970 as a Julian calendar date.
fn julian(days: i64) -> (i64, i64, i64) {
    // The Julian day number, then Richards' algorithm for the Julian calendar.
    let jdn = days + 2_440_588;
    let c = jdn + 32_082;
    let d = (4 * c + 3).div_euclid(1461);
    let e = c - (1461 * d).div_euclid(4);
    let m = (5 * e + 2).div_euclid(153);
    let day = e - (153 * m + 2).div_euclid(5) + 1;
    let month = m + 3 - 12 * (m / 10);
    let year = d - 4800 + m / 10;
    (year, month, day)
}

// MARK: A console's text

/// A query a block — lines up to a blank one — `#` lines comments.
pub fn statements(text: &str) -> Vec<Range<usize>> {
    let units = units::of(text);
    let mut found = Vec::new();
    let mut start: Option<usize> = None;
    let mut end = 0;
    let mut at = 0;
    while at < units.len() {
        let mut stop = at;
        while stop < units.len() && !units::is_line_end(units[stop]) {
            stop += 1;
        }
        let line = units::text(&units, at, stop);
        let line = line.trim_matches(is_blank);
        if line.is_empty() {
            if let Some(begun) = start.take() {
                found.push(begun..end);
            }
        } else if !line.starts_with('#') {
            if start.is_none() {
                start = Some(at);
            }
            end = stop;
        }
        at = if stop < units.len() && units[stop] == 0x0D && units.get(stop + 1) == Some(&0x0A) {
            stop + 2
        } else {
            stop + 1
        };
    }
    if let Some(begun) = start {
        found.push(begun..end);
    }
    found
}

pub fn statement_at(caret: usize, text: &str) -> Option<Range<usize>> {
    statements(text).into_iter().find(|it| caret >= it.start && caret <= it.end)
}

fn is_newline_grapheme(grapheme: &str) -> bool {
    grapheme == "\r\n"
        || matches!(
            first_char(grapheme),
            '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
        )
}

/// The query, its comments out.
pub fn clean(query: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut current = String::new();
    for grapheme in query.graphemes(true) {
        if is_newline_grapheme(grapheme) {
            if !current.is_empty() {
                lines.push(std::mem::take(&mut current));
            }
        } else {
            current.push_str(grapheme);
        }
    }
    if !current.is_empty() {
        lines.push(current);
    }
    let kept: Vec<String> =
        lines.into_iter().filter(|it| !it.trim_matches(is_blank).starts_with('#')).collect();
    units::trim_space(&kept.join("\n")).to_string()
}

fn is_name(grapheme: &str) -> bool {
    let c = first_char(grapheme);
    c.is_alphabetic() || c.is_numeric() || c == '_' || c == ':'
}

/// A tab's name: the metric, the stream's selector, the trace.
pub fn subject(query: &str, kind: Kind) -> Option<String> {
    let query = clean(query);
    if let Some(rest) = query.strip_prefix('.') {
        return Some(rest.into());
    }
    match kind {
        Kind::Tempo => {
            if is_trace_id(&query) {
                return Some(format!("trace {}", prefix(&query, 8)));
            }
            Some(if query == "{}" || query.is_empty() {
                "recent traces".into()
            } else {
                prefix(&query, 40)
            })
        }
        Kind::Loki => {
            if let Some(open) = query.find('{')
                && let Some(close) = query[open..].find('}')
            {
                return Some(query[open..=open + close].into());
            }
            Some(prefix(&query, 40))
        }
        _ => {
            let name: String = query.graphemes(true).take_while(|it| is_name(it)).collect();
            Some(if name.is_empty() { prefix(&query, 40) } else { name })
        }
    }
}

pub const PROM_FUNCTIONS: [&str; 52] = [
    "rate",
    "irate",
    "increase",
    "sum",
    "avg",
    "min",
    "max",
    "count",
    "topk",
    "bottomk",
    "quantile",
    "histogram_quantile",
    "sum_by",
    "avg_over_time",
    "max_over_time",
    "min_over_time",
    "sum_over_time",
    "count_over_time",
    "quantile_over_time",
    "delta",
    "idelta",
    "deriv",
    "predict_linear",
    "abs",
    "ceil",
    "floor",
    "round",
    "clamp",
    "clamp_min",
    "clamp_max",
    "absent",
    "absent_over_time",
    "changes",
    "resets",
    "label_replace",
    "label_join",
    "time",
    "timestamp",
    "vector",
    "scalar",
    "sort",
    "sort_desc",
    "by",
    "without",
    "on",
    "ignoring",
    "group_left",
    "group_right",
    "offset",
    "and",
    "or",
    "unless",
];
pub const LOGQL_WORDS: [&str; 26] = [
    "json",
    "logfmt",
    "pattern",
    "regexp",
    "unpack",
    "line_format",
    "label_format",
    "unwrap",
    "rate",
    "count_over_time",
    "bytes_over_time",
    "bytes_rate",
    "sum",
    "avg",
    "max",
    "min",
    "topk",
    "by",
    "without",
    "sum_over_time",
    "avg_over_time",
    "quantile_over_time",
    "absent_over_time",
    "decolorize",
    "drop",
    "keep",
];
pub const TRACEQL_WORDS: [&str; 23] = [
    "resource.service.name",
    "span.http.method",
    "span.http.route",
    "span.http.status_code",
    "name",
    "status",
    "duration",
    "kind",
    "rootServiceName",
    "rootName",
    "traceDuration",
    "error",
    "ok",
    "unset",
    "server",
    "client",
    "select",
    "count",
    "avg",
    "max",
    "min",
    "sum",
    "by",
];

/// Words of the query's language and the catalog's names.
pub fn complete(before: &str, kind: Kind, names: &[String]) -> Option<(String, Vec<Candidate>)> {
    let all = graphemes(before);
    let taken = all.iter().rev().take_while(|it| is_name(it) || **it == ".").count();
    let typed: String = all[all.len() - taken..].concat();
    if typed.is_empty() {
        return None;
    }
    let words: &[&str] = match kind {
        Kind::Loki => &LOGQL_WORDS,
        Kind::Tempo => &TRACEQL_WORDS,
        _ => &PROM_FUNCTIONS,
    };
    let detail = match kind {
        Kind::Prometheus => "metric",
        Kind::Loki => "label",
        _ => "tag",
    };
    let mut out = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    for name in names {
        if name.starts_with(&typed) && *name != typed && seen.insert(name.clone()) {
            out.push(Candidate::new(name.clone(), name.clone(), CandidateKind::Table, detail));
            if out.len() >= 150 {
                break;
            }
        }
    }
    for word in words {
        if word.starts_with(&typed) && *word != typed && seen.insert((*word).to_string()) {
            out.push(Candidate::new(*word, *word, CandidateKind::Keyword, ""));
        }
    }
    if out.is_empty() { None } else { Some((typed, out)) }
}

/// What a query on one value looks like in each language (Swift's
/// `DatabaseSession.selector`): Loki's stream selector, Tempo's TraceQL
/// (`status` and `kind` are words, not strings; a bare tag is any scope's),
/// else a Prometheus series with the label.
pub fn selector(kind: crate::connection::Kind, name: &str, value: &str) -> String {
    use crate::connection::Kind;
    let quoted = format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""));
    match kind {
        Kind::Loki => format!("{{{name}={quoted}}}"),
        Kind::Tempo => {
            let bare = ["status", "kind", "span:status", "span:kind"].contains(&name);
            let whole = name.contains('.') || name.contains(':') || bare;
            let name = if whole { name.to_owned() } else { format!(".{name}") };
            format!("{{ {name} = {} }}", if bare { value } else { &quoted })
        }
        _ => format!("{name}{{{value}!=\"\"}}"),
    }
}
