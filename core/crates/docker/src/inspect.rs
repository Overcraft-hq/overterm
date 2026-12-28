//! A container's Inspect: the engine's JSON as the tab shows it — its env's
//! secrets taken out ([`redacted`]) — and folded by its structure and
//! searched ([`Outline`]). Swift's `ContainerSession.redacted(inspect:)` and
//! `DockerInspectOutline`; pure.

use std::collections::{BTreeMap, BTreeSet};

use overterm_masking::names;
use serde_json::Value;

/// Inspect's text with its env's secrets taken out — the env read from the
/// same text, so a detail read apart that hasn't come yet can't leave it
/// unmasked — and every address's password.
pub fn redacted(text: &str) -> String {
    let json: Option<Value> = serde_json::from_str(text).ok();
    let env = json.as_ref().and_then(|it| it.get("Config")?.get("Env")?.as_array().cloned());
    let env: Vec<(String, String)> = env
        .unwrap_or_default()
        .iter()
        .filter_map(Value::as_str)
        .map(|entry| match entry.split_once('=') {
            Some((key, value)) => (key.to_owned(), value.to_owned()),
            None => (entry.to_owned(), String::new()),
        })
        .collect();
    // The text is JSON: a `"` or `\` in a value is written escaped.
    let mut values: Vec<String> = Vec::new();
    for value in names::values(&env, &[]) {
        values.push(value.to_owned());
        if let Ok(quoted) = serde_json::to_string(&[value])
            && quoted.chars().count() > 4
        {
            let escaped = &quoted[2..quoted.len() - 2];
            if escaped != value {
                values.push(escaped.to_owned());
            }
        }
    }
    let values: Vec<&str> = values.iter().map(String::as_str).collect();
    names::mask_urls(&names::redact(text, &values))
}

/// A line as shown: the text's line it stands for, its words, and how many
/// lines a fold hides behind it (`None` when it hides none).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub source: usize,
    pub text: String,
    pub hidden: Option<usize>,
}

/// Inspect's JSON as the engine's pretty-printed text, folded by its
/// structure: each object or array that opens at a line's end
/// (`"Config" : {`) closes at the line that starts with its bracket; folded,
/// it is one line — `"Config" : { … },` — unless a line inside matches what
/// is searched, which keeps it open.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outline {
    pub lines: Vec<String>,
    /// Each opening line's closing line.
    pub blocks: BTreeMap<usize, usize>,
    /// Each opening line's depth: the outer object's is 0.
    pub depths: BTreeMap<usize, usize>,
}

/// As Foundation's `.whitespaces`: spaces and tabs, not line ends.
fn trimmed(line: &str) -> &str {
    line.trim_matches(|it: char| it == ' ' || it == '\t' || (it.is_whitespace() && it != '\n'))
}

impl Outline {
    pub fn new(text: &str) -> Self {
        let lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
        let (mut blocks, mut depths, mut open) = (BTreeMap::new(), BTreeMap::new(), Vec::new());
        for (index, line) in lines.iter().enumerate() {
            let line = trimmed(line);
            if (line.starts_with('}') || line.starts_with(']'))
                && let Some(opener) = open.pop()
            {
                blocks.insert(opener, index);
            }
            if line.ends_with('{') || line.ends_with('[') {
                depths.insert(index, open.len());
                open.push(index);
            }
        }
        depths.retain(|opener, _| blocks.contains_key(opener));
        Self { lines, blocks, depths }
    }

    /// Whether a line holds what is searched: any case.
    pub fn holds(line: &str, query: &str) -> bool {
        !query.is_empty() && line.to_lowercase().contains(&query.to_lowercase())
    }

    /// The text's lines that hold `query`.
    pub fn matches(&self, query: &str) -> Vec<usize> {
        if query.is_empty() {
            return Vec::new();
        }
        (0..self.lines.len()).filter(|it| Self::holds(&self.lines[*it], query)).collect()
    }

    /// The openers deeper than `depth`, folded: 1 shows the top-level keys
    /// alone. `None` folds none.
    pub fn folds(&self, deeper_than: Option<usize>) -> BTreeSet<usize> {
        let Some(depth) = deeper_than else { return BTreeSet::new() };
        self.depths.iter().filter(|it| *it.1 >= depth).map(|it| *it.0).collect()
    }

    /// The blocks a match is inside: never shown folded.
    pub fn opened(&self, matches: &[usize]) -> BTreeSet<usize> {
        let mut opened = BTreeSet::new();
        for matched in matches {
            for (opener, closer) in &self.blocks {
                if opener < matched && matched <= closer {
                    opened.insert(*opener);
                }
            }
        }
        opened
    }

    /// The lines as shown, `folded` folded, those around a match of `query` open.
    pub fn visible(&self, folded: &BTreeSet<usize>, query: &str) -> Vec<Line> {
        let open = self.opened(&self.matches(query));
        let mut shown = Vec::new();
        let mut index = 0;
        while index < self.lines.len() {
            let closer = self.blocks.get(&index).copied().filter(|it| *it > index);
            match closer {
                Some(closer) if folded.contains(&index) && !open.contains(&index) => {
                    let close = trimmed(&self.lines[closer]);
                    let text = format!("{} … {close}", self.lines[index]);
                    shown.push(Line { source: index, text, hidden: Some(closer - index) });
                    index = closer + 1;
                }
                _ => {
                    let text = self.lines[index].clone();
                    shown.push(Line { source: index, text, hidden: None });
                    index += 1;
                }
            }
        }
        shown
    }
}
