//! What changed in a checkout, by why it was changed, so that one reason can be committed
//! alone.
//!
//! Each change goes to the newest edit whose lines it touches. Where an edit's lines are
//! now says its own patch and those that came after it: it is a guess, for what a person
//! typed in between isn't counted. What no edit touches stands apart, and is given to
//! nobody.

use std::collections::{HashMap, HashSet};
use std::ops::RangeInclusive;
use std::sync::Arc;

use jiff::Timestamp;

use crate::edits::{Edit, Reason};
use crate::spending::Agent;

/// A file with changes that aren't staged.
#[derive(Debug, Clone, Copy)]
pub struct Changed<'a> {
    /// As git names it.
    pub file: &'a str,
    /// The heads of its hunks: `@@ -3,2 +3,4 @@`. `None`: git doesn't know the file yet.
    pub hunks: Option<&'a [&'a str]>,
}

/// One hunk of a file, or a file that git doesn't know, whole.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub file: String,
    /// Which one of the file's. `None`: all of the file.
    pub hunk: Option<usize>,
    /// Its lines in the file as it is now.
    pub lines: Option<RangeInclusive<u32>>,
}

impl Item {
    /// `src/main.rs:12–18`.
    pub fn label(&self) -> String {
        match &self.lines {
            None => self.file.clone(),
            Some(lines) if lines.start() == lines.end() => {
                format!("{}:{}", self.file, lines.start())
            }
            Some(lines) => format!("{}:{}–{}", self.file, lines.start(), lines.end()),
        }
    }
}

/// What was changed for one reason.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Two agents that say the same have a reason each. `None`: nobody said why.
    pub reason: Option<(Agent, Arc<Reason>)>,
    /// When it was last changed for that.
    pub at: Option<Timestamp>,
    pub items: Vec<Item>,
}

/// The lines that a hunk covers in the file as it is now, by its head. Where it only takes
/// lines away, the one before and the one after them.
fn lines(head: &str) -> Option<RangeInclusive<u32>> {
    let (_, new) = head.strip_prefix("@@ -")?.split_once(" +")?;
    let new = new.split(' ').next()?;
    let (start, count) = new.split_once(',').unwrap_or((new, "1"));
    let (start, count): (u32, u32) = (start.parse().ok()?, count.parse().ok()?);
    Some(match count {
        0 => start.max(1)..=start.saturating_add(1),
        _ => start..=start.saturating_add(count - 1),
    })
}

/// Where the lines of each edit are now. `edits` are one file's, the newest first.
fn lines_now(edits: &[Edit]) -> Vec<Vec<(i64, i64)>> {
    let last = |start: u32, lines: u32| i64::from(start) + i64::from(lines.max(1)) - 1;
    let now = edits.iter().enumerate().map(|(place, edit)| {
        let own = edit.hunks.iter();
        let own = own.map(|it| (i64::from(it.new_start), last(it.new_start, it.new_lines)));
        edits[..place].iter().rev().fold(own.collect(), |lines: Vec<_>, later| {
            let moved = lines.into_iter().map(|(first, end)| {
                let above = later.hunks.iter();
                let above = above.filter(|it| last(it.old_start, it.old_lines) < first);
                let by = above.map(|it| i64::from(it.new_lines) - i64::from(it.old_lines));
                let by: i64 = by.sum();
                (first + by, end + by)
            });
            moved.collect()
        })
    });
    now.collect()
}

/// What changed, by the reason, that which was changed last first and what nobody said why
/// of last. `edits` are those of each file, the newest first
/// ([`Found::files`](crate::edits::Found::files)).
pub fn groups(changed: &[Changed], edits: &HashMap<String, Vec<Edit>>) -> Vec<Group> {
    let mut groups: Vec<Group> = Vec::new();
    let mut places: HashMap<(Agent, &str), usize> = HashMap::new();
    let mut others = Vec::new();
    for Changed { file, hunks } in changed {
        let edits = edits.get(*file).map_or(&[][..], Vec::as_slice);
        // With no patch of any of them nobody knows better than the newest.
        let has_places = edits.iter().any(|edit| !edit.hunks.is_empty());
        let now = if hunks.is_some() && has_places { lines_now(edits) } else { Vec::new() };
        let whole = Item { file: (*file).to_owned(), hunk: None, lines: None };
        let of_hunk = |(place, head): (usize, &&str)| {
            let (hunk, lines) = (Some(place), lines(head));
            Item { hunk, lines, ..whole.clone() }
        };
        let items = match hunks {
            None => vec![whole.clone()],
            Some(heads) => heads.iter().enumerate().map(of_hunk).collect(),
        };
        for item in items {
            let touches = |its: &Vec<(i64, i64)>| {
                let lines = item.lines.as_ref();
                let ends = lines.map(|it| (i64::from(*it.start()), i64::from(*it.end())));
                ends.is_some_and(|(first, end)| {
                    its.iter().any(|(from, to)| *from <= end && first <= *to)
                })
            };
            let edit = match item.hunk.is_some() && has_places {
                true => now.iter().position(touches).map(|place| &edits[place]),
                false => edits.first(),
            };
            let Some(edit) = edit else {
                others.push(item);
                continue;
            };
            let place = *places.entry((edit.agent, &edit.reason.text)).or_insert_with(|| {
                let reason = Some((edit.agent, edit.reason.clone()));
                groups.push(Group { reason, at: None, items: Vec::new() });
                groups.len() - 1
            });
            groups[place].at = groups[place].at.max(edit.at);
            groups[place].items.push(item);
        }
    }
    groups.sort_by_key(|group| std::cmp::Reverse(group.at));
    if !others.is_empty() {
        groups.push(Group { reason: None, at: None, items: others });
    }
    groups
}

/// Why a file was changed: of its edits, the newest first, the `most` newest that say
/// something else each.
pub fn differing(edits: &[Edit], most: usize) -> Vec<&Edit> {
    let mut said = HashSet::new();
    let news = edits.iter().filter(|edit| said.insert((edit.agent, edit.reason.text.as_str())));
    news.take(most).collect()
}

/// So long a commit's first line may be, in characters.
const SUBJECT: usize = 72;

/// How an agent begins that says what it does, and no commit's message does.
const OPENINGS: [&str; 10] = [
    "Now let me ",
    "Now I'll ",
    "Now I will ",
    "Let me ",
    "I'll ",
    "I will ",
    "Now ",
    "Next, ",
    "OK, ",
    "Okay, ",
];

/// A commit's first line from a reason: its first sentence, without how it begins.
/// Empty where there is none.
pub fn subject(reason: &str) -> String {
    let line = reason.lines().map(str::trim).find(|line| !line.is_empty()).unwrap_or_default();
    let text = OPENINGS.iter().find_map(|it| line.strip_prefix(it)).unwrap_or(line);
    let text = [". ", ": "].iter().find_map(|end| Some(text.split_once(end)?.0)).unwrap_or(text);
    let mut text = text.trim_end_matches(['.', ':', ';', ',']);
    if let Some((end, _)) = text.char_indices().nth(SUBJECT) {
        text = &text[..end];
        // Not in the middle of a word, if there is another before it.
        text = text.rsplit_once(' ').map_or(text, |(text, _)| text).trim_end();
    }
    let first = text.split(' ').next().unwrap_or_default().trim_end_matches(',');
    let mut letters = text.chars();
    match letters.next() {
        // A name stays as it is: `main.rs`, `isReady`.
        Some(letter) if first.chars().all(char::is_lowercase) => {
            letter.to_uppercase().chain(letters).collect()
        }
        _ => text.to_owned(),
    }
}

impl Group {
    /// How many files are in it.
    pub fn files(&self) -> usize {
        self.items.iter().map(|item| &item.file).collect::<HashSet<_>>().len()
    }

    /// The first line of a commit of it alone. A title says what the whole session was
    /// for: good enough.
    pub fn subject(&self) -> String {
        self.reason.as_ref().map(|(_, reason)| subject(&reason.text)).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests;
