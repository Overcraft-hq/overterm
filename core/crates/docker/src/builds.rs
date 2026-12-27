//! Builds: buildx's records and a record's detail, and BuildKit's
//! `--progress rawjson` folded into steps as its plain printer folds them.
//!
//! Times are Swift's `Date`: seconds since 2001 as a double, so that sums
//! and differences round as the Swift app's do.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::Deserialize;
use serde_json::{Map, Value};

use crate::tar::base64;

/// Seconds between 1970 and 2001, Foundation's reference date.
pub const REFERENCE: f64 = 978_307_200.0;

/// A time, as Swift's `Date` holds it.
#[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
pub struct Time(pub f64);

impl Time {
    /// Go's zero time and Foundation's `distantPast`.
    pub const DISTANT_PAST: Time = Time(-63_114_076_800.0);

    pub fn from_unix(seconds: f64) -> Time {
        Time(seconds - REFERENCE)
    }

    pub fn unix(self) -> f64 {
        self.0 + REFERENCE
    }

    pub fn since(self, earlier: Time) -> f64 {
        self.0 - earlier.0
    }

    fn key(self) -> u64 {
        self.0.to_bits()
    }
}

/// `2026-10-28T10:00:00Z` or with an offset, no fraction: its whole second.
fn whole_second(text: &str) -> Option<i64> {
    let stamp: jiff::Timestamp = text.parse().ok()?;
    (stamp.subsec_nanosecond() == 0).then(|| stamp.as_second())
}

/// `as? Int` from Foundation's JSON: a whole number, a boolean as 0 or 1.
fn as_int(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64().or_else(|| {
            let float = number.as_f64()?;
            (float.fract() == 0.0 && float.abs() < 9.2e18).then_some(float as i64)
        }),
        Value::Bool(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

fn text(value: Option<&Value>) -> Option<String> {
    value?.as_str().map(str::to_owned)
}

static FRACTION: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(\.\d{3})\d+").expect("a pattern of our own"));

/// A build, as `docker buildx history ls --format json` lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuildRecord {
    /// `builder/node/id`.
    pub r#ref: String,
    pub name: String,
    /// `Completed`, `Error`, `Running`, `Canceled`.
    pub status: String,
    pub created_at: String,
    pub completed_at: Option<String>,
    pub total_steps: i64,
    pub cached_steps: i64,
    pub completed_steps: i64,
}

impl BuildRecord {
    /// The record's own id, as `buildx history` commands take it.
    pub fn short_ref(&self) -> String {
        self.r#ref.split('/').rfind(|it| !it.is_empty()).unwrap_or(&self.r#ref).to_owned()
    }

    pub fn failed(&self) -> bool {
        self.status.to_lowercase() == "error"
    }

    pub fn running(&self) -> bool {
        self.status.to_lowercase() == "running"
    }

    /// Seconds from start to end, when it ended.
    pub fn duration(&self) -> Option<f64> {
        let start = Self::date(&self.created_at)?;
        let end = Self::date(self.completed_at.as_deref()?)?;
        Some(end.since(start))
    }

    /// Seconds since it started, never below 0.
    pub fn elapsed(&self, now: Time) -> f64 {
        Self::date(&self.created_at).map_or(0.0, |start| now.since(start).max(0.0))
    }

    /// buildx's time, to the millisecond.
    pub fn date(stamp: &str) -> Option<Time> {
        let trimmed = FRACTION.replace(stamp, "$1");
        if let Some(dot) = trimmed.find('.') {
            let digits: String =
                trimmed[dot + 1..].chars().take_while(char::is_ascii_digit).collect();
            if !digits.is_empty() {
                let whole = format!("{}{}", &trimmed[..dot], &trimmed[dot + 1 + digits.len()..]);
                if let Some(second) = whole_second(&whole) {
                    let fraction: f64 = format!("0.{digits}").parse().unwrap_or(0.0);
                    return Some(Time(second as f64 - REFERENCE + fraction));
                }
            }
        }
        whole_second(stamp).map(|second| Time(second as f64 - REFERENCE))
    }

    /// The listing, running ones first, then newest first; lines that aren't
    /// a record are skipped.
    pub fn parse(output: &str) -> Vec<BuildRecord> {
        let mut records: Vec<BuildRecord> = output
            .split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}'])
            .filter(|it| !it.is_empty())
            .filter_map(|line| {
                let json: Map<String, Value> = serde_json::from_str(line).ok()?;
                let r#ref = text(json.get("ref"))?;
                Some(BuildRecord {
                    name: text(json.get("name")).unwrap_or_else(|| r#ref.clone()),
                    r#ref,
                    status: text(json.get("status")).unwrap_or_default(),
                    created_at: text(json.get("created_at")).unwrap_or_default(),
                    completed_at: text(json.get("completed_at")),
                    total_steps: as_int(json.get("total_steps")).unwrap_or(0),
                    cached_steps: as_int(json.get("cached_steps")).unwrap_or(0),
                    completed_steps: as_int(json.get("completed_steps")).unwrap_or(0),
                })
            })
            .collect();
        records.sort_by(|a, b| {
            b.running().cmp(&a.running()).then_with(|| b.created_at.cmp(&a.created_at))
        });
        records
    }

    /// `6.9 s`, `2 min 14 s`.
    pub fn duration_text(seconds: f64) -> String {
        if seconds < 60.0 {
            format!("{seconds:.1} s")
        } else {
            let whole = seconds as i64;
            format!("{} min {} s", whole / 60, whole % 60)
        }
    }
}

/// What `buildx history inspect` adds: where it was built from, with what,
/// how it ended. Build args masked; a secret one's value taken out of the
/// rest.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BuildDetail {
    pub context: Option<String>,
    pub dockerfile: Option<String>,
    pub build_args: Vec<(String, String)>,
    pub repository: Option<String>,
    pub revision: Option<String>,
    pub error: Option<String>,
    /// `running`, `completed`, `failed`, `canceled`.
    pub status: Option<String>,
    pub error_step: Option<String>,
    pub error_source: Option<String>,
    /// The secret build args' values, in memory only.
    pub secrets: Vec<String>,
    pub platforms: Vec<String>,
}

fn secrets_of(raw: &[(String, String)]) -> Vec<String> {
    overterm_masking::names::values(raw, &[]).into_iter().map(str::to_owned).collect()
}

fn redact(text: &str, secrets: &[String]) -> String {
    let values: Vec<&str> = secrets.iter().map(String::as_str).collect();
    overterm_masking::names::redact(text, &values)
}

fn masked_args(raw: &[(String, String)]) -> Vec<(String, String)> {
    raw.iter()
        .map(|(key, value)| (key.clone(), overterm_masking::names::masked(key, value)))
        .collect()
}

static ARGS_HEADER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^BUILD ARG[\t ]+VALUE[\t ]*$").expect("a pattern of our own"));

impl BuildDetail {
    /// `buildx history inspect <ref> --format json`, read.
    pub fn parse(output: &str) -> Option<BuildDetail> {
        let json: Map<String, Value> = serde_json::from_str(output).ok()?;
        let raw: Vec<(String, String)> = match json.get("BuildArgs") {
            Some(Value::Array(args)) if args.iter().all(Value::is_object) => args
                .iter()
                .filter_map(|arg| {
                    Some((text(arg.get("Name"))?, text(arg.get("Value")).unwrap_or_default()))
                })
                .collect(),
            _ => Vec::new(),
        };
        let secrets = secrets_of(&raw);
        let failure = json.get("Error").and_then(Value::as_object);
        let shown = |text: Option<String>| text.map(|it| redact(&it, &secrets));
        let sources = failure
            .and_then(|it| it.get("Sources"))
            .and_then(Value::as_str)
            .and_then(base64)
            .map(|it| String::from_utf8_lossy(&it).into_owned());
        let platforms = match json.get("Platform") {
            Some(Value::Array(items)) if items.iter().all(Value::is_string) => {
                items.iter().filter_map(|it| it.as_str().map(str::to_owned)).collect()
            }
            Some(Value::String(one)) => vec![one.clone()],
            _ => Vec::new(),
        };
        Some(BuildDetail {
            context: text(json.get("Context")),
            dockerfile: text(json.get("Dockerfile")),
            build_args: masked_args(&raw),
            repository: text(json.get("VCSRepository")),
            revision: text(json.get("VCSRevision")),
            error: shown(
                text(failure.and_then(|it| it.get("Message"))).or_else(|| text(json.get("Error"))),
            ),
            status: text(json.get("Status")),
            error_step: shown(text(failure.and_then(|it| it.get("Name")))),
            error_source: shown(sources),
            platforms,
            secrets,
        })
    }

    /// What buildx 0.20's `history inspect` prints, which has no `--format`:
    /// `Key:` and its value a line, then a `BUILD ARG  VALUE` table. None
    /// for output that isn't one.
    pub fn parse_plain(output: &str) -> Option<BuildDetail> {
        let pad = |it: char| it == '\t' || it == ' ';
        let cells = |line: &str| -> (String, String) {
            match line.find(pad) {
                Some(cut) => {
                    (line[..cut].to_owned(), line[cut..].trim_start_matches(pad).to_owned())
                }
                None => (line.to_owned(), String::new()),
            }
        };
        let mut fields: BTreeMap<String, String> = BTreeMap::new();
        let mut raw: Vec<(String, String)> = Vec::new();
        let mut in_args = false;
        for line in output.split('\n') {
            let line = line.strip_suffix('\r').unwrap_or(line);
            if in_args {
                if line.chars().all(char::is_whitespace) {
                    in_args = false;
                } else {
                    raw.push(cells(line));
                }
            } else if ARGS_HEADER.is_match(line) {
                in_args = true;
            } else if let Some(colon) = line.find(":\t")
                && !line[..colon].contains('\t')
            {
                fields.insert(
                    line[..colon].to_owned(),
                    line[colon + 2..].trim_start_matches(pad).to_owned(),
                );
            }
        }
        if !fields.contains_key("Started")
            && !fields.contains_key("Duration")
            && !fields.contains_key("Build Steps")
        {
            return None;
        }
        let secrets = secrets_of(&raw);
        // `Error:	Unknown process "…" did not complete…`: its gRPC code first.
        let error = fields.get("Error").map(|said| last_of_two(said).unwrap_or(said).to_owned());
        let status = if fields.get("Duration").is_some_and(|it| it.ends_with("(running)")) {
            "running"
        } else if fields.get("Status").is_some_and(|it| it.to_lowercase() == "canceled") {
            "canceled"
        } else if error.is_some() {
            "failed"
        } else {
            "completed"
        };
        Some(BuildDetail {
            context: fields.get("Context").cloned(),
            dockerfile: fields.get("Dockerfile").cloned(),
            build_args: masked_args(&raw),
            repository: fields.get("VCS Repository").cloned(),
            revision: fields.get("VCS Revision").cloned(),
            error: error.map(|it| redact(&it, &secrets)),
            status: Some(status.to_owned()),
            error_step: None,
            error_source: None,
            platforms: fields
                .get("Platform")
                .map(|it| {
                    it.split(',')
                        .map(|part| part.trim_matches([' ', '\t']).to_owned())
                        .filter(|part| !part.is_empty())
                        .collect()
                })
                .unwrap_or_default(),
            secrets,
        })
    }
}

/// Swift's `split(separator: " ", maxSplits: 1).last`: empty pieces left
/// out, the rest after the first piece kept whole.
fn last_of_two(text: &str) -> Option<&str> {
    let mut start = 0;
    let bytes = text.as_bytes();
    let mut first: Option<&str> = None;
    for (at, byte) in bytes.iter().enumerate() {
        if *byte == b' ' {
            if at > start {
                first = Some(&text[start..at]);
                start = at + 1;
                break;
            }
            start = at + 1;
        }
    }
    let rest = &text[start.min(text.len())..];
    match first {
        Some(first) if rest.is_empty() => Some(first),
        Some(_) => Some(rest),
        None if rest.is_empty() => None,
        None => Some(rest),
    }
}

// MARK: BuildKit's progress

/// Go's RFC3339Nano, the fraction added to the whole second; Go's zero time
/// is `distantPast`.
pub fn solve_time(text: &str) -> Option<Time> {
    if text.starts_with("0001-01-01T00:00:00") {
        return Some(Time::DISTANT_PAST);
    }
    let mut whole = text.to_owned();
    let mut fraction = 0.0;
    if let Some(dot) = text.find('.') {
        let digits: String = text[dot + 1..].chars().take_while(char::is_ascii_digit).collect();
        fraction = format!("0.{digits}").parse().unwrap_or(0.0);
        whole = format!("{}{}", &text[..dot], &text[dot + 1 + digits.len()..]);
    }
    let second = whole_second(&whole)?;
    Some(Time(second as f64 - REFERENCE + fraction))
}

#[derive(Deserialize)]
struct RawStatus {
    vertexes: Option<Vec<RawVertex>>,
    statuses: Option<Vec<RawSubStatus>>,
    logs: Option<Vec<RawLog>>,
    warnings: Option<Vec<RawWarning>>,
}

#[derive(Deserialize)]
struct RawVertex {
    digest: String,
    #[allow(dead_code)]
    inputs: Option<Vec<String>>,
    name: Option<String>,
    started: Option<String>,
    completed: Option<String>,
    cached: Option<bool>,
    error: Option<String>,
}

#[derive(Deserialize)]
struct RawSubStatus {
    id: String,
    vertex: Option<String>,
    #[allow(dead_code)]
    name: Option<String>,
    total: Option<i64>,
    current: Option<i64>,
    timestamp: Option<String>,
    started: Option<String>,
    completed: Option<String>,
}

#[derive(Deserialize)]
struct RawLog {
    vertex: Option<String>,
    stream: Option<i64>,
    data: String,
    timestamp: Option<String>,
}

#[derive(Deserialize)]
struct RawWarning {
    vertex: Option<String>,
    #[allow(dead_code)]
    level: Option<i64>,
    short: Option<String>,
    detail: Option<Vec<String>>,
    url: Option<String>,
    #[serde(rename = "sourceInfo")]
    source_info: Option<RawSourceInfo>,
    range: Option<Vec<RawRange>>,
}

#[derive(Deserialize)]
struct RawSourceInfo {
    filename: Option<String>,
    data: Option<String>,
    #[allow(dead_code)]
    language: Option<String>,
}

#[derive(Deserialize)]
struct RawRange {
    start: Option<RawPosition>,
    #[allow(dead_code)]
    end: Option<RawPosition>,
}

#[derive(Deserialize)]
struct RawPosition {
    line: Option<i64>,
    #[allow(dead_code)]
    character: Option<i64>,
}

/// One line of BuildKit's rawjson, its times and bytes read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SolveStatus {
    pub vertexes: Vec<Vertex>,
    pub statuses: Vec<SubStatus>,
    pub logs: Vec<Log>,
    pub warnings: Vec<RawWarningRead>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Vertex {
    pub digest: String,
    pub name: Option<String>,
    pub started: Option<Time>,
    pub completed: Option<Time>,
    pub cached: Option<bool>,
    pub error: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SubStatus {
    pub id: String,
    pub vertex: Option<String>,
    pub total: Option<i64>,
    pub current: Option<i64>,
    pub timestamp: Option<Time>,
    pub started: Option<Time>,
    pub completed: Option<Time>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Log {
    pub vertex: Option<String>,
    pub stream: Option<i64>,
    pub data: Vec<u8>,
    pub timestamp: Option<Time>,
}

/// A Dockerfile check's warning, as it came.
#[derive(Clone, Debug, PartialEq)]
pub struct RawWarningRead {
    pub vertex: Option<String>,
    pub short: Vec<u8>,
    pub detail: Vec<Vec<u8>>,
    pub url: Option<String>,
    pub file: Option<String>,
    pub source: Option<Vec<u8>>,
    pub line: Option<i64>,
}

fn time(text: Option<String>) -> Result<Option<Time>, ()> {
    text.map(|it| solve_time(&it).ok_or(())).transpose()
}

fn bytes(text: Option<String>) -> Result<Option<Vec<u8>>, ()> {
    text.map(|it| base64(&it).ok_or(())).transpose()
}

impl SolveStatus {
    /// One line, or None when it isn't one (a field of another type, a time
    /// or bytes that don't read): the whole line, as Swift's decoder.
    pub fn decode(line: &str) -> Option<SolveStatus> {
        let value: Value = serde_json::from_str(line).ok()?;
        if !value.is_object() {
            return None;
        }
        let raw: RawStatus = serde_json::from_value(value).ok()?;
        Self::read(raw).ok()
    }

    fn read(raw: RawStatus) -> Result<SolveStatus, ()> {
        let mut out = SolveStatus::default();
        for vertex in raw.vertexes.unwrap_or_default() {
            out.vertexes.push(Vertex {
                digest: vertex.digest,
                name: vertex.name,
                started: time(vertex.started)?,
                completed: time(vertex.completed)?,
                cached: vertex.cached,
                error: vertex.error,
            });
        }
        for status in raw.statuses.unwrap_or_default() {
            out.statuses.push(SubStatus {
                id: status.id,
                vertex: status.vertex,
                total: status.total,
                current: status.current,
                timestamp: time(status.timestamp)?,
                started: time(status.started)?,
                completed: time(status.completed)?,
            });
        }
        for log in raw.logs.unwrap_or_default() {
            out.logs.push(Log {
                vertex: log.vertex,
                stream: log.stream,
                data: base64(&log.data).ok_or(())?,
                timestamp: time(log.timestamp)?,
            });
        }
        for warning in raw.warnings.unwrap_or_default() {
            let (file, source) = match warning.source_info {
                Some(info) => (info.filename, bytes(info.data)?),
                None => (None, None),
            };
            let detail = warning
                .detail
                .unwrap_or_default()
                .into_iter()
                .map(|it| base64(&it).ok_or(()))
                .collect::<Result<_, _>>()?;
            out.warnings.push(RawWarningRead {
                vertex: warning.vertex,
                short: bytes(warning.short)?.unwrap_or_default(),
                detail,
                url: warning.url,
                file,
                source,
                line: warning
                    .range
                    .and_then(|it| it.into_iter().next())
                    .and_then(|it| it.start)
                    .and_then(|it| it.line),
            });
        }
        Ok(out)
    }
}

/// What a line of the stream says.
#[derive(Clone, Debug, PartialEq)]
pub enum Update {
    Status(SolveStatus),
    /// A line that isn't one: what buildx said.
    Said(String),
}

/// A line → what it says; None for an empty line.
pub fn decode(line: &str) -> Option<Update> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with('{')
        && let Some(status) = SolveStatus::decode(trimmed)
    {
        return Some(Update::Status(status));
    }
    Some(Update::Said(trimmed.to_owned()))
}

/// A step's state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StepState {
    Running,
    Done,
    Cached,
    Failed,
    Canceled,
    /// Still open when the stream broke off.
    Unknown,
}

impl StepState {
    pub fn name(self) -> &'static str {
        match self {
            StepState::Running => "running",
            StepState::Done => "done",
            StepState::Cached => "cached",
            StepState::Failed => "failed",
            StepState::Canceled => "canceled",
            StepState::Unknown => "unknown",
        }
    }
}

/// A step's sub-progress.
#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub id: String,
    pub current: i64,
    pub total: Option<i64>,
    pub started: Option<Time>,
    pub completed: Option<Time>,
    pub timestamp: Option<Time>,
}

impl Status {
    /// As plain progress prints it: `sha256:… 3.64MB / 3.64MB 0.4s done`.
    pub fn plain(&self) -> String {
        let mut text = self.id.clone();
        match self.total {
            Some(total) if total != 0 => {
                text.push_str(&format!(" {} / {}", bytes_text(self.current), bytes_text(total)))
            }
            _ if self.current != 0 => text.push_str(&format!(" {}", bytes_text(self.current))),
            _ => {}
        }
        if let (Some(started), Some(end)) = (self.started, self.completed.or(self.timestamp)) {
            let seconds = end.since(started);
            if seconds > 0.01 {
                text.push_str(&format!(" {seconds:.1}s"));
            }
        }
        if self.completed.is_some() {
            text.push_str(" done");
        }
        text
    }
}

/// A line of a step's output.
#[derive(Clone, Debug, PartialEq)]
pub struct StepLine {
    /// Seconds since its step's most recent start.
    pub offset: f64,
    pub text: String,
    pub stderr: bool,
}

impl StepLine {
    /// Three decimals under 10 s, two under 100, then one.
    pub fn offset_text(&self) -> String {
        if self.offset < 10.0 {
            format!("{:.3}", self.offset)
        } else if self.offset < 100.0 {
            format!("{:.2}", self.offset)
        } else {
            format!("{:.1}", self.offset)
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Warning {
    pub short: String,
    pub detail: Vec<String>,
    pub url: Option<String>,
    pub file: Option<String>,
    pub line: Option<i64>,
    /// That line of the Dockerfile.
    pub source: Option<String>,
    /// The step's digest.
    pub step: Option<String>,
}

impl Warning {
    /// buildx's dedup ignores the vertex.
    pub fn same(&self, other: &Warning) -> bool {
        self.short == other.short && self.file == other.file && self.line == other.line
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub digest: String,
    /// The order steps first started; 0 for one not started yet.
    pub number: usize,
    pub name: String,
    pub cached: bool,
    pub error: Option<String>,
    /// Start → stop, by start (its bits, as a dictionary's key).
    intervals: BTreeMap<u64, (Time, Option<Time>)>,
    pub statuses: Vec<Status>,
    pub log: Vec<StepLine>,
    pub log_bytes: usize,
    pub clipped: bool,
    pub warnings: Vec<Warning>,
    pub last_output: Option<Time>,
}

impl Step {
    fn new(digest: &str) -> Step {
        Step {
            digest: digest.to_owned(),
            number: 0,
            name: String::new(),
            cached: false,
            error: None,
            intervals: BTreeMap::new(),
            statuses: Vec::new(),
            log: Vec::new(),
            log_bytes: 0,
            clipped: false,
            warnings: Vec::new(),
            last_output: None,
        }
    }

    /// `[internal]` and `[auth]`: BuildKit's own work.
    pub fn is_internal(&self) -> bool {
        self.name.starts_with("[internal]") || self.name.starts_with("[auth]")
    }

    pub fn state(&self, ended: bool, lost: bool) -> StepState {
        if let Some(error) = &self.error {
            return if error.ends_with("context canceled") {
                StepState::Canceled
            } else {
                StepState::Failed
            };
        }
        if self.cached {
            return StepState::Cached;
        }
        if self.merged().last().is_some_and(|it| it.1.is_none()) {
            return if ended {
                StepState::Canceled
            } else if lost {
                StepState::Unknown
            } else {
                StepState::Running
            };
        }
        StepState::Done
    }

    /// Its intervals merged, summed; an open one stops at `until`.
    pub fn duration(&self, until: Time) -> f64 {
        self.merged()
            .iter()
            .fold(0.0, |sum, (start, stop)| sum + stop.unwrap_or(until).since(*start).max(0.0))
    }

    /// Overlapping intervals as one, by start; an open one takes in every one
    /// after it.
    pub fn merged(&self) -> Vec<(Time, Option<Time>)> {
        let mut sorted: Vec<(Time, Option<Time>)> = self.intervals.values().copied().collect();
        sorted.sort_by(|a, b| a.0.0.total_cmp(&b.0.0));
        let Some(mut current) = sorted.first().copied() else { return Vec::new() };
        let mut out = Vec::new();
        for next in sorted.into_iter().skip(1) {
            let Some(stop) = current.1 else { break };
            if stop.0 < next.0.0 {
                out.push(current);
                current = next;
            } else if let Some(next_stop) = next.1 {
                current.1 = Some(if next_stop.0 > stop.0 { next_stop } else { stop });
            } else {
                current.1 = None;
                break;
            }
        }
        out.push(current);
        out
    }

    pub fn last_start(&self) -> Option<Time> {
        self.merged().last().map(|it| it.0)
    }

    pub fn started_at(&self) -> Option<Time> {
        self.intervals.values().map(|it| it.0).reduce(|a, b| if b.0 < a.0 { b } else { a })
    }

    fn set_interval(&mut self, started: Time, completed: Option<Time>) {
        self.intervals.insert(started.key(), (started, completed));
    }

    fn stops(&self) -> impl Iterator<Item = Time> + '_ {
        self.intervals.values().filter_map(|it| it.1)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Summary {
    pub steps: usize,
    pub running: usize,
    pub done: usize,
    pub cached: usize,
    pub failed: usize,
    pub canceled: usize,
    pub unknown: usize,
    pub started: Option<Time>,
    pub finished: Option<Time>,
}

/// A build's steps as BuildKit reports them, folded as its plain printer
/// folds them.
#[derive(Clone, Debug)]
pub struct BuildProgress {
    pub log_limit: usize,
    pub steps: Vec<Step>,
    /// Deduped, as buildx dedups them.
    pub warnings: Vec<Warning>,
    /// The last 20 lines that weren't a SolveStatus.
    pub said: Vec<String>,
    pub ended: bool,
    pub lost: bool,
    pub last_seen: Option<Time>,
    index: BTreeMap<String, usize>,
    waiting: BTreeMap<String, Step>,
    partial: BTreeMap<String, (Vec<u8>, f64, bool)>,
}

impl Default for BuildProgress {
    fn default() -> BuildProgress {
        BuildProgress::new(2 << 20)
    }
}

/// As plain progress (go-units, decimal): `214B`, `3.64MB`.
pub fn bytes_text(count: i64) -> String {
    if count < 1000 {
        return format!("{count}B");
    }
    let units = ["kB", "MB", "GB", "TB", "PB", "EB"];
    let mut value = count as f64;
    let mut unit = 0;
    loop {
        value /= 1000.0;
        unit += 1;
        if !(value >= 1000.0 && unit < units.len()) {
            break;
        }
    }
    format!("{value:.2}{}", units[unit - 1])
}

/// A time that was never set (Go's zero) is none.
fn when(time: Option<Time>) -> Option<Time> {
    time.filter(|it| it.0 > -REFERENCE)
}

/// A line as a person reads it: colour codes out, a progress bar redrawn
/// with `\r` as its last drawing.
fn line(data: &[u8], offset: f64, stderr: bool) -> StepLine {
    let text = overterm_logs::strip_ansi(&String::from_utf8_lossy(data));
    let drawn = if text.contains('\r') {
        text.split('\r').rfind(|it| !it.is_empty()).unwrap_or("").to_owned()
    } else {
        text
    };
    StepLine { offset, text: drawn, stderr }
}

impl BuildProgress {
    /// `log_limit`: bytes of output kept a step.
    pub fn new(log_limit: usize) -> BuildProgress {
        BuildProgress {
            log_limit,
            steps: Vec::new(),
            warnings: Vec::new(),
            said: Vec::new(),
            ended: false,
            lost: false,
            last_seen: None,
            index: BTreeMap::new(),
            waiting: BTreeMap::new(),
            partial: BTreeMap::new(),
        }
    }

    pub fn apply(&mut self, update: Update) {
        match update {
            Update::Said(line) => {
                self.said.push(line);
                if self.said.len() > 20 {
                    self.said.remove(0);
                }
            }
            Update::Status(status) => {
                for vertex in status.vertexes {
                    self.apply_vertex(vertex);
                }
                for status in status.statuses {
                    self.apply_status(status);
                }
                for warning in status.warnings {
                    self.apply_warning(warning);
                }
                for log in status.logs {
                    self.apply_log(log);
                }
            }
        }
    }

    /// Decode and apply.
    pub fn add(&mut self, line: &str) {
        if let Some(update) = decode(line) {
            self.apply(update);
        }
    }

    /// The stream is over: each half line is a last line.
    pub fn end(&mut self) {
        self.flush_partials();
        self.ended = true;
    }

    /// The stream broke off before the build's end.
    pub fn lose(&mut self) {
        self.flush_partials();
        self.lost = true;
    }

    fn flush_partials(&mut self) {
        for (digest, (data, offset, stderr)) in std::mem::take(&mut self.partial) {
            self.change(&digest, |step| step.log.push(line(&data, offset, stderr)));
        }
    }

    pub fn step(&self, digest: &str) -> Option<&Step> {
        self.index.get(digest).map(|at| &self.steps[*at])
    }

    pub fn state_of(&self, step: &Step) -> StepState {
        step.state(self.ended, self.lost)
    }

    /// The first that failed.
    pub fn failed_step(&self) -> Option<&Step> {
        self.steps.iter().find(|it| self.state_of(it) == StepState::Failed)
    }

    /// The step a detail shows unless one is picked.
    pub fn automatic_step(&self) -> Option<&Step> {
        if let Some(failed) = self.failed_step() {
            return Some(failed);
        }
        let mut writing: Option<&Step> = None;
        for step in self.steps.iter().filter(|it| self.state_of(it) == StepState::Running) {
            let Some(kept) = writing else {
                writing = Some(step);
                continue;
            };
            let later = match (kept.last_output, step.last_output) {
                (Some(x), Some(y)) if x != y => x.0 < y.0,
                (None, Some(_)) => true,
                (Some(_), None) => false,
                _ => kept.number < step.number,
            };
            if later {
                writing = Some(step);
            }
        }
        writing.or_else(|| self.steps.iter().rfind(|it| !it.log.is_empty())).or(self.steps.last())
    }

    pub fn summary(&self) -> Summary {
        let mut summary = Summary { steps: self.steps.len(), ..Summary::default() };
        for step in &self.steps {
            match self.state_of(step) {
                StepState::Running => summary.running += 1,
                StepState::Done => summary.done += 1,
                StepState::Cached => summary.cached += 1,
                StepState::Failed => summary.failed += 1,
                StepState::Canceled => summary.canceled += 1,
                StepState::Unknown => summary.unknown += 1,
            }
        }
        summary.started = self
            .steps
            .iter()
            .filter_map(Step::started_at)
            .reduce(|a, b| if b.0 < a.0 { b } else { a });
        summary.finished =
            self.steps.iter().flat_map(Step::stops).reduce(|a, b| if b.0 > a.0 { b } else { a });
        summary
    }

    /// The earliest start to the latest stop — or to `now`, while the stream
    /// goes on. Never below 0.
    pub fn elapsed(&self, now: Time) -> Option<f64> {
        let summary = self.summary();
        let started = summary.started?;
        let end = if self.ended || self.lost {
            summary.finished.unwrap_or(started)
        } else {
            let finished = summary.finished.unwrap_or(now);
            if now.0 >= finished.0 { now } else { finished }
        };
        Some(end.since(started).max(0.0))
    }

    /// The steps as `--progress plain` groups them; `secrets` taken out.
    /// `now` stands for the last time seen when none was.
    pub fn plain_text(&self, secrets: &[&str], now: Time) -> String {
        let blocks: Vec<String> = self
            .steps
            .iter()
            .map(|step| {
                let mark = format!("#{} ", step.number);
                let mut lines = vec![format!("{mark}{}", step.name)];
                lines.extend(step.statuses.iter().map(|it| format!("{mark}{}", it.plain())));
                lines.extend(step.warnings.iter().map(|it| format!("{mark}WARN: {}", it.short)));
                lines.extend(
                    step.log.iter().map(|it| format!("{mark}{} {}", it.offset_text(), it.text)),
                );
                match self.state_of(step) {
                    StepState::Running | StepState::Unknown => {}
                    StepState::Done => {
                        lines.push(format!(
                            "{mark}DONE {:.1}s",
                            step.duration(self.last_seen.unwrap_or(now))
                        ));
                    }
                    StepState::Cached => lines.push(format!("{mark}CACHED")),
                    StepState::Failed => {
                        lines.push(format!("{mark}ERROR: {}", step.error.as_deref().unwrap_or("")))
                    }
                    StepState::Canceled => lines.push(format!("{mark}CANCELED")),
                }
                lines.join("\n")
            })
            .collect();
        let text = blocks.join("\n\n") + if blocks.is_empty() { "" } else { "\n" };
        overterm_masking::names::redact(&text, secrets)
    }

    fn seen(&mut self, time: Option<Time>) {
        let Some(time) = when(time) else { return };
        if self.last_seen.is_none_or(|last| time.0 > last.0) {
            self.last_seen = Some(time);
        }
    }

    fn change(&mut self, digest: &str, body: impl FnOnce(&mut Step)) {
        if let Some(at) = self.index.get(digest) {
            body(&mut self.steps[*at]);
        } else if let Some(step) = self.waiting.get_mut(digest) {
            body(step);
        }
    }

    fn apply_vertex(&mut self, vertex: Vertex) {
        let started = when(vertex.started);
        let completed = when(vertex.completed);
        self.seen(started);
        self.seen(completed);
        if let Some(at) = self.index.get(&vertex.digest) {
            let step = &mut self.steps[*at];
            // A copy without `started` after it started doesn't reset it.
            if started.is_some() || step.intervals.is_empty() {
                if let Some(name) = vertex.name {
                    step.name = name;
                }
                step.cached = vertex.cached.unwrap_or(false);
                step.error = vertex.error;
            }
            if let Some(started) = started {
                step.set_interval(started, completed);
            }
            return;
        }
        let mut step =
            self.waiting.remove(&vertex.digest).unwrap_or_else(|| Step::new(&vertex.digest));
        if let Some(name) = vertex.name {
            step.name = name;
        }
        step.cached = vertex.cached.unwrap_or(false);
        step.error = vertex.error;
        if let Some(started) = started {
            step.set_interval(started, completed);
        }
        if started.is_none()
            && completed.is_none()
            && vertex.cached != Some(true)
            && step.error.is_none()
        {
            self.waiting.insert(vertex.digest, step);
            return;
        }
        step.number = self.steps.len() + 1;
        self.index.insert(vertex.digest, self.steps.len());
        self.steps.push(step);
    }

    fn apply_status(&mut self, status: SubStatus) {
        let Some(digest) = status.vertex.clone() else { return };
        self.seen(status.timestamp);
        let new = Status {
            id: status.id,
            current: status.current.unwrap_or(0),
            total: status.total,
            started: when(status.started),
            completed: when(status.completed),
            timestamp: when(status.timestamp),
        };
        self.change(&digest, |step| match step.statuses.iter().position(|it| it.id == new.id) {
            Some(at) => step.statuses[at] = new,
            None => step.statuses.push(new),
        });
    }

    fn apply_warning(&mut self, warning: RawWarningRead) {
        let source = warning.line.and_then(|line| {
            let data = warning.source.as_ref()?;
            if line <= 0 {
                return None;
            }
            let text = String::from_utf8_lossy(data);
            let lines: Vec<&str> = text.split('\n').collect();
            usize::try_from(line)
                .ok()
                .filter(|it| *it <= lines.len())
                .map(|it| lines[it - 1].to_owned())
        });
        let new = Warning {
            short: String::from_utf8_lossy(&warning.short).into_owned(),
            detail: warning
                .detail
                .iter()
                .map(|it| String::from_utf8_lossy(it).into_owned())
                .collect(),
            url: warning.url,
            file: warning.file,
            line: warning.line,
            source,
            step: warning.vertex.clone(),
        };
        if !self.warnings.iter().any(|it| it.same(&new)) {
            self.warnings.push(new.clone());
        }
        if let Some(digest) = warning.vertex {
            self.change(&digest, |step| {
                if !step.warnings.iter().any(|it| it.same(&new)) {
                    step.warnings.push(new);
                }
            });
        }
    }

    fn apply_log(&mut self, log: Log) {
        let Some(digest) = log.vertex.clone() else { return };
        if !self.index.contains_key(&digest) && !self.waiting.contains_key(&digest) {
            return;
        }
        let stamp = when(log.timestamp);
        self.seen(stamp);
        let limit = self.log_limit;
        let mut pending = self.partial.remove(&digest);
        self.change(&digest, |step| {
            if let Some(stamp) = stamp {
                step.last_output = Some(stamp);
            }
            if step.clipped {
                return;
            }
            let offset = stamp
                .and_then(|stamp| step.last_start().map(|start| stamp.since(start)))
                .unwrap_or(0.0);
            let mut data: &[u8] = &log.data;
            if step.log_bytes + data.len() > limit {
                data = &data[..limit.saturating_sub(step.log_bytes)];
                step.clipped = true;
            }
            step.log_bytes += data.len();
            let stderr = log.stream == Some(2);
            let mut rest = data;
            while let Some(newline) = rest.iter().position(|it| *it == b'\n') {
                let piece = &rest[..newline];
                if let Some((mut begun, begun_offset, begun_stderr)) = pending.take() {
                    begun.extend_from_slice(piece);
                    step.log.push(line(&begun, begun_offset, begun_stderr));
                } else {
                    step.log.push(line(piece, offset, stderr));
                }
                rest = &rest[newline + 1..];
            }
            if !rest.is_empty() {
                match &mut pending {
                    Some((begun, _, _)) => begun.extend_from_slice(rest),
                    None => pending = Some((rest.to_vec(), offset, stderr)),
                }
            }
        });
        if let Some(pending) = pending {
            self.partial.insert(digest, pending);
        }
    }
}
