//! A request's responses this session (Swift's `APIHistory`, API-G3): what
//! each summary line says, its headers and its body as the pane showed it,
//! cut at [`BODY_LIMIT`]. In memory only — nothing of it is written
//! anywhere, and it is gone when Overterm quits.

use overterm_api::response::{format, format_duration, status_text};

use crate::execution::RunResult;
use crate::line_diff::{self, Unified};

/// How many responses a request keeps.
pub const PER_REQUEST: usize = 20;
/// How much of a body each keeps, in characters.
pub const BODY_LIMIT: usize = 200_000;

/// One response a request got.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    /// When it was sent, in the caller's clock: the menu says it as a time.
    pub sent: jiff::Timestamp,
    pub environment_name: Option<String>,
    pub method: Option<String>,
    pub status: Option<u16>,
    pub status_text: String,
    /// In milliseconds.
    pub duration: Option<f64>,
    pub size: Option<usize>,
    pub error: Option<String>,
    pub passed: usize,
    pub tests: usize,
    pub headers: Vec<(String, String)>,
    pub body: String,
    /// The body was longer than `BODY_LIMIT`.
    pub cut: bool,
}

impl Entry {
    pub fn new(result: &RunResult, sent: jiff::Timestamp) -> Entry {
        let response = result.response.as_ref();
        let shown = response.map(|it| format(&it.body).0).unwrap_or_default();
        let cut = shown.chars().count() > BODY_LIMIT;
        let body = if cut {
            shown.char_indices().nth(BODY_LIMIT).map_or(shown.clone(), |(at, _)| shown[..at].into())
        } else {
            shown
        };
        Entry {
            sent,
            environment_name: result.environment_name.clone(),
            method: result.plan.as_ref().map(|it| it.method.clone()),
            status: response.map(|it| it.status),
            status_text: response.map(|it| status_text(it.status).to_owned()).unwrap_or_default(),
            duration: response.map(|it| it.duration),
            size: response.map(|it| it.body.len()),
            error: result.error.clone(),
            passed: result.passed(),
            tests: result.tests.len(),
            headers: response.map(|it| it.headers.clone()).unwrap_or_default(),
            body,
            cut,
        }
    }

    /// The menu's line: when, then the status (or the error), the time it
    /// took and its tests — `time` saying when as the menu does (the
    /// computer's own way: Swift's `APIHistory.time`).
    pub fn title(&self, time: impl Fn(jiff::Timestamp) -> String) -> String {
        let time = time(self.sent);
        let Some(status) = self.status else {
            return format!("{time} — {}", self.error.as_deref().unwrap_or("No response"));
        };
        let took =
            self.duration.map(|it| format!(" · {}", format_duration(it))).unwrap_or_default();
        let checks = if self.tests > 0 {
            format!(" · {}/{} passed", self.passed, self.tests)
        } else {
            String::new()
        };
        format!("{time} — {status} {}{took}{checks}", self.status_text)
    }

    /// What two responses are compared by: the status, the headers, then
    /// the body.
    pub fn comparable(&self) -> String {
        let mut lines = vec![match self.status {
            Some(status) => format!("{status} {}", self.status_text),
            None => format!("Error: {}", self.error.as_deref().unwrap_or("no response")),
        }];
        lines.extend(self.headers.iter().map(|(name, value)| format!("{name}: {value}")));
        lines.push(String::new());
        let cut =
            if self.cut { format!("\n… cut at {BODY_LIMIT} characters") } else { String::new() };
        lines.push(format!("{}{cut}", self.body));
        lines.join("\n")
    }
}

/// `list` with `entry` in front, the oldest past [`PER_REQUEST`] dropped.
pub fn adding(entry: Entry, list: &[Entry]) -> Vec<Entry> {
    std::iter::once(entry).chain(list.iter().cloned()).take(PER_REQUEST).collect()
}

/// The difference from `older` to `newer`, as the changes pane writes one —
/// "response at <time>" on each side, `time` saying a response's time as the
/// menu does (the computer's own way: Swift's `APIHistory.time`) — with three
/// lines of context; empty text when they are the same.
pub fn difference(
    older: &Entry,
    newer: &Entry,
    time: impl Fn(jiff::Timestamp) -> String,
) -> Unified {
    line_diff::unified(
        &older.comparable(),
        &newer.comparable(),
        &format!("response at {}", time(older.sent)),
        &format!("response at {}", time(newer.sent)),
        3,
    )
}

// MARK: A baseline

/// What a value of an ignored field reads as.
pub const IGNORED: &str = "‹ignored›";

/// A response kept as a request's baseline (Swift's `APIBaseline`, API-N1):
/// what the endpoint answered before a change, for the answers after it to
/// be compared with — the status, the content type and the headers asked
/// for, and the body, the fields named in `ignored` left out. In memory,
/// for the session.
#[derive(Clone, Debug, PartialEq)]
pub struct Baseline {
    pub entry: Entry,
    /// JSON fields left out: `id` anywhere, `user.id` at a path's end, `*`
    /// any one key — arrays' indices aren't part of a path.
    pub ignored: Vec<String>,
    /// Headers compared besides Content-Type, by name.
    pub headers: Vec<String>,
}

/// What a field list typed reads as: names split at commas, spaces and new
/// lines, each once.
pub fn fields(text: &str) -> Vec<String> {
    let mut seen = Vec::new();
    for name in text.split(|c: char| c == ',' || c.is_whitespace()).filter(|it| !it.is_empty()) {
        if !seen.iter().any(|it: &String| it == name) {
            seen.push(name.to_owned());
        }
    }
    seen
}

/// Whether `path` ends with `pattern`, `*` standing for any one key.
pub fn matches(pattern: &[&str], path: &[String]) -> bool {
    pattern.len() <= path.len()
        && pattern
            .iter()
            .zip(&path[path.len() - pattern.len()..])
            .all(|(want, key)| *want == "*" || want == key)
}

fn blank(
    value: &serde_json::Value,
    path: &mut Vec<String>,
    patterns: &[Vec<&str>],
) -> serde_json::Value {
    match value {
        serde_json::Value::Object(object) => {
            // Keys sorted, as Swift's `.sortedKeys` writes them — whatever
            // order the map keeps (`preserve_order` may be on in a build).
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort();
            let mut out = serde_json::Map::new();
            for (key, item) in keys.into_iter().map(|key| (key, &object[key])) {
                path.push(key.clone());
                let blanked = if patterns.iter().any(|it| matches(it, path)) {
                    serde_json::Value::String(IGNORED.into())
                } else {
                    blank(item, path, patterns)
                };
                path.pop();
                out.insert(key.clone(), blanked);
            }
            serde_json::Value::Object(out)
        }
        serde_json::Value::Array(items) => {
            serde_json::Value::Array(items.iter().map(|it| blank(it, path, patterns)).collect())
        }
        other => other.clone(),
    }
}

/// A body as compared: JSON with its keys sorted and the ignored fields
/// blanked, anything else as it came.
pub fn compared_body(text: &str, ignored: &[String]) -> String {
    let Ok(json) = serde_json::from_str::<serde_json::Value>(text) else { return text.to_owned() };
    let patterns: Vec<Vec<&str>> = ignored
        .iter()
        .map(|it| it.split('.').filter(|part| !part.is_empty()).collect::<Vec<_>>())
        .filter(|it| !it.is_empty())
        .collect();
    let blanked = blank(&json, &mut Vec::new(), &patterns);
    serde_json::to_string_pretty(&blanked).unwrap_or_else(|_| text.to_owned())
}

/// A header's value as compared: a credential's masked.
fn masked(name: &str, value: &str) -> String {
    let credential = ["cookie", "set-cookie", "proxy-authorization"];
    if overterm_masking::names::is_secret(name)
        || credential.contains(&name.to_lowercase().as_str())
    {
        overterm_masking::names::mask(value)
    } else {
        value.to_owned()
    }
}

impl Baseline {
    pub fn new(entry: Entry, ignored: Vec<String>, headers: Vec<String>) -> Baseline {
        Baseline { entry, ignored, headers }
    }

    /// `entry` as it is compared: the status (or the error), the content
    /// type and the headers asked for — credentials masked —, then the body.
    pub fn comparable(&self, entry: &Entry) -> String {
        let mut lines = vec![match entry.status {
            Some(status) => format!("{status} {}", entry.status_text),
            None => format!("Error: {}", entry.error.as_deref().unwrap_or("no response")),
        }];
        let wanted: Vec<String> = std::iter::once("content-type".to_owned())
            .chain(self.headers.iter().map(|it| it.to_lowercase()))
            .collect();
        for (name, value) in &entry.headers {
            if wanted.contains(&name.to_lowercase()) {
                lines.push(format!("{}: {}", name.to_lowercase(), masked(name, value)));
            }
        }
        lines.push(String::new());
        let cut =
            if entry.cut { format!("\n… cut at {BODY_LIMIT} characters") } else { String::new() };
        lines.push(format!("{}{cut}", compared_body(&entry.body, &self.ignored)));
        lines.join("\n")
    }

    /// The difference from the baseline to `latest`; empty text when they
    /// are the same, ignored fields aside.
    pub fn difference(&self, latest: &Entry, time: impl Fn(jiff::Timestamp) -> String) -> Unified {
        line_diff::unified(
            &self.comparable(&self.entry),
            &self.comparable(latest),
            &format!("baseline at {}", time(self.entry.sent)),
            &format!("response at {}", time(latest.sent)),
            3,
        )
    }

    /// What the comparison leaves out, said under it.
    pub fn note(&self) -> String {
        let mut parts = Vec::new();
        if !self.ignored.is_empty() {
            parts.push(format!("Ignoring {}", self.ignored.join(", ")));
        }
        let headers: Vec<String> =
            std::iter::once("Content-Type".to_owned()).chain(self.headers.clone()).collect();
        parts.push(format!("headers compared: {}", headers.join(", ")));
        parts.join(" · ")
    }
}

/// What `api_compare` tells an agent (Swift's `APIMCP.compare`): `latest`
/// against the request's baseline — else its previous response, else it
/// becomes the baseline. `ignored`, `headers`: given, they replace the
/// baseline's. The text, and the baseline to keep afterwards, if any.
pub fn compare(
    latest: &Entry,
    kept: Option<&Baseline>,
    previous: Option<&Entry>,
    ignored: Option<Vec<String>>,
    headers: Option<Vec<String>>,
    keep: bool,
    time: impl Fn(jiff::Timestamp) -> String,
) -> (String, Option<Baseline>) {
    let status = match latest.status {
        Some(status) => format!("{status} {}", latest.status_text),
        None => latest.error.clone().unwrap_or_else(|| "no response".into()),
    };
    let changes = ignored.is_some() || headers.is_some();
    let (reference, against, mut keeping) = match (kept, previous) {
        (Some(kept), _) => {
            let reference = Baseline::new(
                kept.entry.clone(),
                ignored.clone().unwrap_or_else(|| kept.ignored.clone()),
                headers.clone().unwrap_or_else(|| kept.headers.clone()),
            );
            let against = format!("the baseline kept at {}", time(kept.entry.sent));
            let keeping = changes.then(|| reference.clone());
            (reference, against, keeping)
        }
        (None, Some(previous)) => {
            let reference = Baseline::new(
                previous.clone(),
                ignored.clone().unwrap_or_default(),
                headers.clone().unwrap_or_default(),
            );
            let against =
                format!("the previous response, at {} (no baseline is kept)", time(previous.sent));
            (reference, against, None)
        }
        (None, None) => {
            let baseline = Baseline::new(
                latest.clone(),
                ignored.unwrap_or_default(),
                headers.unwrap_or_default(),
            );
            return (
                format!(
                    "{status}. Nothing to compare it with yet: this response is now the request's baseline. Make the change, then call api_compare again."
                ),
                Some(baseline),
            );
        }
    };
    let difference = reference.difference(latest, &time);
    let mut lines = vec![format!("{status}, compared with {against} — {}.", reference.note())];
    lines.push(if difference.text.is_empty() {
        "The same status, headers and body.".to_owned()
    } else {
        format!(
            "Different: +{} −{} lines.\n\n{}",
            difference.added, difference.removed, difference.text
        )
    });
    if keep && kept.is_some() {
        lines.push("The baseline kept is left as it is: an agent keeps one only where the request has none — the person replaces it from the response's history menu.".into());
    } else if keep {
        keeping = Some(Baseline::new(
            latest.clone(),
            reference.ignored.clone(),
            reference.headers.clone(),
        ));
        lines.push("This response is now the baseline.".into());
    }
    (lines.join("\n"), keeping)
}
