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
