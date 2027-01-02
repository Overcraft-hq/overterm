//! A security setting settings.json changed outside the Settings page, by
//! hand or by an agent, which can write the file as easily as a person
//! (Swift's `HeldSetting`). Held: the value before stays in effect until the
//! person keeps the new one, or reverts it. The change is said in words, each
//! name quoted and every character visible, never cut.

use crate::schema;
use crate::value::{Value, quoted};
use crate::visible;

/// One security setting waiting for Keep or Revert.
#[derive(Clone, Debug, PartialEq)]
pub struct Held {
    pub key: String,
    /// In effect now; `None`: the default.
    pub current: Option<Value>,
    /// What the file says now, as it would apply; `None`: unset, or a value
    /// the setting can't hold, so the default.
    pub proposed: Option<Value>,
    /// The file's own value before, not fitted: what Revert writes back.
    /// `None`: not set.
    pub before: Option<Value>,
    /// The file's own value now, not fitted; `None`: not set, or not a value.
    pub written: Option<Value>,
}

/// One thing a change does, in words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub text: String,
    /// Adds or loosens something (a name added, an entry changed or removed,
    /// a value set): listed before what only narrows.
    pub widens: bool,
}

impl Line {
    fn new(text: impl Into<String>, widens: bool) -> Line {
        Line { text: text.into(), widens }
    }
}

impl Held {
    /// The change in words, a line for each name or entry:
    /// `kubernetes.agentWrites: adds "acme-prod"`.
    pub fn lines(&self) -> Vec<Line> {
        let fallback = schema::spec(&self.key).and_then(schema::Spec::default_value);
        let mut found = change(
            self.current.as_ref().or(fallback.as_ref()),
            self.proposed.as_ref().or(fallback.as_ref()),
        );
        if self.written.is_some() && self.proposed.is_none() {
            found.insert(0, Line::new("the file's value can't be used, so its default", true));
        }
        found
            .into_iter()
            .map(|line| {
                Line::new(visible::displayed(&format!("{}: {}", self.key, line.text)), line.widens)
            })
            .collect()
    }
}

/// What changed from `old` to `new`: each name a list adds or removes, each
/// entry added, removed or changed field by field, else the two values.
pub fn change(old: Option<&Value>, new: Option<&Value>) -> Vec<Line> {
    if let (Some(before), Some(after)) =
        (old.and_then(Value::as_list), new.and_then(Value::as_list))
    {
        let added: Vec<Line> = after
            .iter()
            .filter(|it| !before.contains(it))
            .map(|it| Line::new(format!("adds {}", quoted(it)), true))
            .collect();
        let removed: Vec<Line> = before
            .iter()
            .filter(|it| !after.contains(it))
            .map(|it| Line::new(format!("removes {}", quoted(it)), false))
            .collect();
        let reordered = added.is_empty() && removed.is_empty();
        let mut lines = added;
        lines.extend(removed);
        if reordered {
            lines.push(Line::new("reordered", false));
        }
        return lines;
    }
    if let (Some(before), Some(after)) =
        (old.and_then(Value::as_entries), new.and_then(Value::as_entries))
    {
        let mut names: Vec<&String> = before.keys().chain(after.keys()).collect();
        names.sort();
        names.dedup();
        let mut lines = Vec::new();
        for name in names {
            match (before.get(name), after.get(name)) {
                (None, Some(added)) => {
                    let said = if added.is_empty() {
                        String::new()
                    } else {
                        format!(" ({})", fields(added))
                    };
                    lines.push(Line::new(format!("{} added{said}", quoted(name)), true));
                }
                (Some(removed), None) => {
                    let said = if removed.is_empty() {
                        String::new()
                    } else {
                        format!(" (it had {})", fields(removed))
                    };
                    lines.push(Line::new(format!("{} removed{said}", quoted(name)), true));
                }
                (Some(was), Some(now)) if was != now => {
                    let mut keys: Vec<&String> = was.keys().chain(now.keys()).collect();
                    keys.sort();
                    keys.dedup();
                    let said: Vec<String> = keys
                        .into_iter()
                        .filter(|key| was.get(*key) != now.get(*key))
                        .map(|key| {
                            let unset = || "unset".to_owned();
                            format!(
                                "{key} {} → {}",
                                was.get(key).map_or_else(unset, Value::json),
                                now.get(key).map_or_else(unset, Value::json)
                            )
                        })
                        .collect();
                    lines.push(Line::new(format!("{}: {}", quoted(name), said.join(", ")), true));
                }
                _ => {}
            }
        }
        if lines.is_empty() {
            lines.push(Line::new("unchanged", false));
        }
        return lines;
    }
    let said = |value: Option<&Value>| value.map_or_else(|| "unset".to_owned(), Value::json);
    vec![Line::new(format!("now {} (was {})", said(new), said(old)), true)]
}

fn fields(fields: &std::collections::BTreeMap<String, Value>) -> String {
    fields
        .iter()
        .map(|(name, value)| format!("{name}: {}", value.json()))
        .collect::<Vec<_>>()
        .join(", ")
}

/// Every line of what is held, untruncated: what widens first, then by key,
/// each setting's lines in their own order.
pub fn banner_lines<'a>(held: impl IntoIterator<Item = &'a Held>) -> Vec<String> {
    let mut held: Vec<&Held> = held.into_iter().collect();
    held.sort_by(|a, b| a.key.cmp(&b.key));
    let all: Vec<Line> = held.into_iter().flat_map(Held::lines).collect();
    let (widening, narrowing): (Vec<Line>, Vec<Line>) =
        all.into_iter().partition(|line| line.widens);
    widening.into_iter().chain(narrowing).map(|line| line.text).collect()
}

/// What the banner itself has room for: a few lines, each of a bounded
/// length. Anything left out or cut means Keep is not in the banner, and
/// the whole change is reviewed first: an agent decides what would fall
/// past a cut, and could put its production name there.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BannerSummary {
    /// The lines shown, a long one cut with `…`.
    pub shown: Vec<String>,
    /// Lines not shown.
    pub hidden: usize,
    /// Whether a shown line was cut.
    pub cut: bool,
}

impl BannerSummary {
    pub const MAX_LINES: usize = 6;
    pub const MAX_LENGTH: usize = 160;

    pub fn new(lines: &[String]) -> BannerSummary {
        let first = &lines[..lines.len().min(Self::MAX_LINES)];
        let long = |line: &String| line.chars().count() > Self::MAX_LENGTH;
        BannerSummary {
            shown: first
                .iter()
                .map(|line| match long(line) {
                    true => format!("{}…", line.chars().take(Self::MAX_LENGTH).collect::<String>()),
                    false => line.clone(),
                })
                .collect(),
            hidden: lines.len() - first.len(),
            cut: first.iter().any(long),
        }
    }

    /// Whether the banner shows the whole change, so Keep can be in it.
    pub fn keep_in_banner(&self) -> bool {
        self.hidden == 0 && !self.cut
    }
}

/// The review of a change too long for the banner: Keep only once every
/// line has been on screen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReviewProgress {
    count: usize,
    seen: std::collections::BTreeSet<usize>,
}

impl ReviewProgress {
    pub fn new(count: usize) -> ReviewProgress {
        ReviewProgress { count, seen: Default::default() }
    }

    pub fn saw(&mut self, index: usize) {
        if index < self.count {
            self.seen.insert(index);
        }
    }

    pub fn can_keep(&self) -> bool {
        self.count > 0 && self.seen.len() == self.count
    }
}
