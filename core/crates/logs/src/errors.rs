//! A busy log's errors held still: the newest error-level lines, by source
//! and time, for the Errors strip; and a pin — a line and the lines around
//! it, kept as they were while the log goes on scrolling past.

use unicode_segmentation::UnicodeSegmentation;

use crate::line::{Level, LogLine};
use crate::stamp::is_number;

/// What the strip lists at most, newest first.
pub const LIMIT: usize = 20;
/// The lines either side of an error a pin keeps.
pub const AROUND: usize = 5;
/// Pins held at once; a new one drops the oldest.
pub const MAX_PINS: usize = 3;

/// An error of the strip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its place in the feed's lines when read.
    pub index: usize,
    pub line: LogLine,
}

impl Entry {
    /// `api · 10:42:01`: its source, then its time of day as written.
    pub fn label(&self) -> String {
        let time = self.line.timestamp.as_deref().and_then(time_of_day);
        [self.line.source.clone(), time].into_iter().flatten().collect::<Vec<_>>().join(" · ")
    }
}

/// The newest `limit` lines at error level or worse, newest first — read
/// from the end, so a full feed costs only as far back as they go. A limit
/// of 0 is none: every one.
pub fn recent(lines: &[LogLine], limit: usize) -> Vec<Entry> {
    let mut found = Vec::new();
    for (index, line) in lines.iter().enumerate().rev() {
        if !line.level.is_some_and(|level| level >= Level::Error) {
            continue;
        }
        found.push(Entry { index, line: line.clone() });
        if found.len() == limit {
            break;
        }
    }
    found
}

/// `2026-10-27T10:42:01.123Z` → `10:42:01`; `None` for what isn't one.
pub fn time_of_day(stamp: &str) -> Option<String> {
    let t = stamp.grapheme_indices(true).find(|(_, g)| *g == "T")?.0;
    let time: Vec<&str> = stamp[t + 1..].graphemes(true).take(8).collect();
    (time.len() == 8 && time.iter().all(|g| is_number(g) || *g == ":")).then(|| time.concat())
}

/// A line held in place, with the lines around it as they were.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub title: String,
    /// The lines, as plain text; `marked` is the one pinned.
    pub lines: Vec<String>,
    pub marked: Option<usize>,
}

/// An error of the strip pinned: it, and `around` lines either side of it
/// from the same source when the feed is merged — a busy neighbour would fill
/// them otherwise. `None` when it is no longer in `lines`.
pub fn pin(entry: &Entry, lines: &[LogLine], around: usize) -> Option<Pin> {
    // The feed may have moved since the strip was read: found again.
    let index = if lines.get(entry.index) == Some(&entry.line) {
        entry.index
    } else {
        lines.iter().rposition(|line| *line == entry.line)?
    };
    let source = entry.line.source.as_deref();
    let same = |at: usize| source.is_none() || lines[at].source.as_deref() == source;
    let mut before = Vec::new();
    let mut cursor = index;
    while cursor > 0 && before.len() < around {
        cursor -= 1;
        if same(cursor) {
            before.insert(0, cursor);
        }
    }
    let mut after = Vec::new();
    let mut cursor = index + 1;
    while cursor < lines.len() && after.len() < around {
        if same(cursor) {
            after.push(cursor);
        }
        cursor += 1;
    }
    let marked = before.len();
    let label = entry.label();
    let picked = before.into_iter().chain([index]).chain(after);
    Some(Pin {
        title: format!("Pinned: {}", if label.is_empty() { "an error" } else { &label }),
        lines: picked.map(|at| lines[at].plain()).collect(),
        marked: Some(marked),
    })
}

/// Lines picked in the log, pinned as they are: split at each `\n` (a
/// `\r\n` is one character, and not split), `None` when all of them are
/// blank.
pub fn pin_text(text: &str) -> Option<Pin> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (at, grapheme) in text.grapheme_indices(true) {
        if grapheme == "\n" {
            lines.push(text[start..at].to_owned());
            start = at + 1;
        }
    }
    lines.push(text[start..].to_owned());
    let blank = |line: &String| line.chars().all(|c| c == '\t' || is_space_separator(c));
    if lines.iter().all(blank) {
        return None;
    }
    let count = lines.len();
    Some(Pin {
        title: if count == 1 { "Pinned line".to_owned() } else { format!("Pinned {count} lines") },
        lines,
        marked: (count == 1).then_some(0),
    })
}

/// Unicode's space separators (Zs), which Foundation's `.whitespaces` holds
/// with the tab.
fn is_space_separator(c: char) -> bool {
    matches!(
        c,
        ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// `pins` with `pin` added last, the oldest dropped past `MAX_PINS`.
pub fn adding(pin: Pin, pins: &[Pin]) -> Vec<Pin> {
    let mut all = pins.to_vec();
    all.push(pin);
    let extra = all.len().saturating_sub(MAX_PINS);
    all.drain(..extra);
    all
}
