//! The panes of a window that printed a query (Swift's `PaneTextSearch`,
//! `PaneMatch`): each pane's lines that hold it, case and accents aside, and
//! the newest one as context, cut around the match.

use unicode_segmentation::UnicodeSegmentation;

use crate::{folded, is_space};

/// One pane's text as ⌘F read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Source {
    pub tab_id: String,
    pub pane_index: usize,
    pub tab_title: String,
    pub pane_count: usize,
    pub text: String,
    /// Its lines are counted, never shown.
    pub hides_text: bool,
}

/// A pane that printed the query.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PaneMatch {
    pub tab_id: String,
    /// Reading order within its tab.
    pub pane_index: usize,
    pub tab_title: String,
    pub pane_count: usize,
    /// Lines that hold the query.
    pub lines: usize,
    /// The newest matching line, trimmed and cut — none where the pane's text
    /// isn't shown.
    pub context: Option<String>,
}

impl PaneMatch {
    /// The row's title: the tab, and the pane when it has others.
    pub fn title(&self) -> String {
        if self.pane_count > 1 {
            format!("{} · pane {} of {}", self.tab_title, self.pane_index + 1, self.pane_count)
        } else {
            self.tab_title.clone()
        }
    }
}

/// The longest context line shown, in characters.
pub const CONTEXT_LENGTH: usize = 160;

/// Where in `text` (in characters) `needle` first stands, case and accents
/// aside.
fn find(text: &str, needle: &str) -> Option<usize> {
    let needle = folded(needle);
    if needle.is_empty() {
        return None;
    }
    text.grapheme_indices(true).position(|(at, _)| folded(&text[at..]).starts_with(&needle))
}

/// Every pane whose text holds `query`, in the order given. Under two
/// characters, none.
pub fn matches(query: &str, sources: &[Source]) -> Vec<PaneMatch> {
    let needle = query.trim_matches(is_space);
    if needle.graphemes(true).count() < 2 {
        return Vec::new();
    }
    let folded_needle = folded(needle);
    let mut found = Vec::new();
    for source in sources {
        let mut count = 0;
        let mut newest: Option<&str> = None;
        for line in lines(&source.text) {
            if folded(line).contains(&folded_needle) {
                count += 1;
                newest = Some(line);
            }
        }
        let Some(newest) = newest else { continue };
        found.push(PaneMatch {
            tab_id: source.tab_id.clone(),
            pane_index: source.pane_index,
            tab_title: source.tab_title.clone(),
            pane_count: source.pane_count,
            lines: count,
            context: (!source.hides_text).then(|| context(newest, needle)),
        });
    }
    found
}

/// The lines of a pane's text as a Swift string splits them on `\n`: a
/// `\r\n` is one character, not split, and empty lines are left out.
fn lines(text: &str) -> Vec<&str> {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut start = 0;
    for (at, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' && (at == 0 || bytes[at - 1] != b'\r') {
            out.push(&text[start..at]);
            start = at + 1;
        }
    }
    out.push(&text[start..]);
    out.into_iter().filter(|it| !it.is_empty()).collect()
}

/// The line trimmed, cut around the match when it is long.
pub fn context(line: &str, needle: &str) -> String {
    let trimmed = line.trim_matches(is_space);
    let characters: Vec<&str> = trimmed.graphemes(true).collect();
    if characters.len() <= CONTEXT_LENGTH {
        return trimmed.to_string();
    }
    let Some(lead) = find(trimmed, needle) else {
        return format!("{}…", characters[..CONTEXT_LENGTH].concat());
    };
    let start = lead.saturating_sub(CONTEXT_LENGTH / 3);
    let end = (start + CONTEXT_LENGTH).min(characters.len());
    format!(
        "{}{}{}",
        if start > 0 { "…" } else { "" },
        characters[start..end].concat(),
        if end < characters.len() { "…" } else { "" }
    )
}
