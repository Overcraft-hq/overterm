//! Which field of which kind a place in a manifest is, and where a field that is typed
//! would go.
//!
//! The text is one that somebody is writing, so mostly it isn't YAML yet: it is gone through
//! line by line, by how far each stands in. What is written in braces, and what a `|` begins,
//! is somebody's text and has no fields.

use std::collections::BTreeSet;
use std::ops::Range;

use super::{Document, Field, Looked, Named};

/// The step into a list, in a path.
pub const ITEM: &str = "[]";

/// A longer text isn't gone through.
const LONGEST: usize = 2 << 20;
const LINES: usize = 50_000;
const MARKS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Key {
    /// With its own name last.
    pub path: Vec<String>,
    /// Its letters, in bytes of the text.
    pub place: Range<usize>,
    line: usize,
    /// The line of what holds it.
    holder: Option<usize>,
}

/// One object of the text.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Part {
    pub place: Range<usize>,
    pub keys: Vec<Key>,
    api_version: Option<String>,
    kind: Option<String>,
}

impl Part {
    /// What it is, once it says so.
    pub fn named(&self) -> Option<Named> {
        Named::new(self.api_version.as_deref()?, self.kind.as_deref()?)
    }
}

/// Where a field that is typed goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Slot {
    pub kind: Named,
    /// What will hold it.
    pub holder: Vec<String>,
    /// The letters that are there of it.
    pub typed: Range<usize>,
    word: String,
    /// Those that stand beside it already.
    beside: BTreeSet<String>,
    /// Nothing follows on its line.
    pub is_last: bool,
}

struct Entry {
    indent: usize,
    step: String,
    is_item: bool,
    line: usize,
}

#[derive(Default)]
struct Scan {
    parts: Vec<Part>,
    now: Part,
    stack: Vec<Entry>,
    /// Lines that stand further in than this are somebody's text.
    text_under: Option<usize>,
}

/// Its lines, each with where it begins.
fn lines(text: &str) -> Option<Vec<(usize, &str)>> {
    if text.len() > LONGEST {
        return None;
    }
    let mut at = 0;
    let mut all = Vec::new();
    for line in text.split('\n') {
        all.push((at, line.strip_suffix('\r').unwrap_or(line)));
        at += line.len() + 1;
    }
    (all.len() <= LINES).then_some(all)
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start_matches(' ').len()
}

fn begins_a_part(line: &str) -> bool {
    line == "---" || line == "..." || line.starts_with("--- ") || line.starts_with("---\t")
}

/// The key at the start of `line[from..]`: its letters, and its value.
fn key(line: &str, from: usize) -> Option<(Range<usize>, &str)> {
    let rest = &line[from..];
    let first = rest.chars().next()?;
    let (letters, after) = if matches!(first, '"' | '\'') {
        let end = rest[1..].find(first)? + 1;
        let after = rest[end + 1..].trim_start_matches(' ').strip_prefix(':')?;
        (from + 1..from + end, after)
    } else {
        if "#{[&*!|>%@`,?".contains(first) {
            return None;
        }
        let ends = rest.match_indices(':').find(|(at, _)| {
            let next = rest[at + 1..].chars().next();
            next.is_none_or(|it| matches!(it, ' ' | '\t'))
        });
        let (at, _) = ends?;
        let name = rest[..at].trim_end_matches(' ');
        if name.contains(" #") {
            return None;
        }
        (from..from + name.len(), &rest[at + 1..])
    };
    let after = after.split_once(" #").map_or(after, |it| it.0);
    let after = if after.starts_with('#') { "" } else { after };
    (!letters.is_empty()).then_some((letters, after.trim()))
}

fn unquoted(value: &str) -> &str {
    let within = |quote| value.strip_prefix(quote).and_then(|it| it.strip_suffix(quote));
    within('"').or_else(|| within('\'')).unwrap_or(value)
}

/// Whether the lines under a value are its own.
fn opens_text(value: &str) -> bool {
    let is_open = || {
        let count = |of: [char; 2]| value.matches(of).count();
        count(['[', '{']) > count([']', '}'])
    };
    value.starts_with(['|', '>']) || (value.starts_with(['[', '{']) && is_open())
}

impl Scan {
    fn drops(&mut self, is_over: impl Fn(&Entry) -> bool) {
        while self.stack.last().is_some_and(&is_over) {
            self.stack.pop();
        }
    }

    fn item(&mut self, indent: usize, line: usize) {
        self.drops(|it| it.indent > indent || (it.indent == indent && it.is_item));
        self.stack.push(Entry { indent, step: ITEM.into(), is_item: true, line });
    }

    fn end_part(&mut self, at: usize) {
        self.now.place.end = at.max(self.now.place.start);
        self.parts.push(std::mem::take(&mut self.now));
        self.stack.clear();
    }

    fn take(&mut self, number: usize, start: usize, line: &str) {
        let indent = indent(line);
        if indent == line.len() || line[indent..].starts_with('#') {
            return;
        }
        if self.text_under.is_some_and(|under| indent > under) {
            return;
        }
        self.text_under = None;
        if begins_a_part(line) {
            self.end_part(start);
            self.now.place = start + line.len()..start + line.len();
            return;
        }
        let mut column = indent;
        while let Some(rest) = after_dash(&line[column..]) {
            self.item(column, number);
            column = line.len() - rest.len();
        }
        let Some((letters, value)) = key(line, column) else { return };
        let name = &line[letters.clone()];
        self.drops(|it| it.indent >= column);
        let path: Vec<_> =
            self.stack.iter().map(|it| it.step.clone()).chain([name.to_owned()]).collect();
        if path.len() == 1 && !value.is_empty() {
            match name {
                "apiVersion" => self.now.api_version = Some(unquoted(value).into()),
                "kind" => self.now.kind = Some(unquoted(value).into()),
                _ => {}
            }
        }
        self.now.keys.push(Key {
            path,
            place: start + letters.start..start + letters.end,
            line: number,
            holder: self.stack.last().map(|it| it.line),
        });
        self.stack.push(Entry { indent: column, step: name.into(), is_item: false, line: number });
        if opens_text(value) {
            self.text_under = Some(column);
        }
    }
}

/// What follows a list's `- `.
fn after_dash(rest: &str) -> Option<&str> {
    let after = rest.strip_prefix('-')?;
    (after.is_empty() || after.starts_with(' ')).then(|| after.trim_start_matches(' '))
}

/// The objects of a text, and the fields of each.
pub fn parts(text: &str) -> Vec<Part> {
    let Some(lines) = lines(text) else { return Vec::new() };
    let mut scan = Scan::default();
    for (number, (start, line)) in lines.into_iter().enumerate() {
        scan.take(number, start, line);
    }
    scan.end_part(text.len());
    scan.parts
}

fn part_at(parts: &[Part], at: usize) -> Option<&Part> {
    parts.iter().find(|it| (it.place.start..=it.place.end).contains(&at))
}

/// The field at a place: whose letters are there, or whose value.
pub fn at(text: &str, at: usize) -> Option<(Named, Vec<String>)> {
    let at = text.floor_char_boundary(at);
    let parts = parts(text);
    let part = part_at(&parts, at)?;
    let line = text[..at].matches('\n').count();
    let is_at = |it: &&Key| (it.place.start..=it.place.end).contains(&at);
    let key = part.keys.iter().find(is_at);
    let key = key.or_else(|| part.keys.iter().rfind(|it| it.line == line))?;
    Some((part.named()?, key.path.clone()))
}

/// The first object that says what it is.
pub fn first(text: &str) -> Option<Named> {
    parts(text).iter().find_map(Part::named)
}

fn is_letter(it: char) -> bool {
    it.is_ascii_alphanumeric() || matches!(it, '_' | '-' | '$')
}

/// Where a field typed at the caret goes: only at a line's beginning, after its `- `.
pub fn slot(text: &str, caret: usize) -> Option<Slot> {
    if !text.is_char_boundary(caret) {
        return None;
    }
    let lines = lines(text)?;
    let number = lines.partition_point(|it| it.0 <= caret).checked_sub(1)?;
    let (start, line) = lines[number];
    let before = line.get(..caret - start)?;
    let mut scan = Scan::default();
    for (number, (start, line)) in lines[..number].iter().enumerate() {
        scan.take(number, *start, line);
    }
    let mut column = indent(before);
    if scan.text_under.is_some_and(|under| column > under) {
        return None;
    }
    let mut is_new_item = false;
    while let Some(rest) = after_dash(&before[column..]).filter(|_| before.len() > column + 1) {
        scan.item(column, number);
        column = before.len() - rest.len();
        is_new_item = true;
    }
    let word = &before[column..];
    if !word.chars().all(is_letter) {
        return None;
    }
    scan.drops(|it| it.indent >= column);
    let holder = scan.stack.last().map(|it| it.line);
    let parts = parts(text);
    let part = part_at(&parts, caret)?;
    let beside = part.keys.iter().filter(|it| it.holder == holder && it.line != number);
    let beside = beside.filter(|_| !is_new_item).filter_map(|it| it.path.last().cloned());
    Some(Slot {
        kind: part.named()?,
        holder: scan.stack.iter().map(|it| it.step.clone()).collect(),
        typed: start + column..caret,
        word: word.to_ascii_lowercase(),
        beside: beside.collect(),
        is_last: line[before.len()..].trim().is_empty(),
    })
}

impl Slot {
    /// What it may become, the likeliest first.
    pub fn offers(&self, document: &Document) -> Vec<Field> {
        let Looked::Found(holder) = document.look(&self.kind, &self.holder) else {
            return Vec::new();
        };
        let has = |name: &str| {
            let mut letters = name.chars();
            self.word.chars().all(|it| letters.any(|of| of.to_ascii_lowercase() == it))
        };
        let mut all = holder.fields;
        all.retain(|it| !self.beside.contains(&it.name) && has(&it.name));
        let begins = |it: &Field| it.name.to_ascii_lowercase().starts_with(&self.word);
        all.sort_by_key(|it| (!begins(it), !it.is_required, it.name.clone()));
        all
    }
}

/// A field that the cluster doesn't know.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    pub place: Range<usize>,
    pub words: String,
}

/// `documents`: what was read of a kind's, if it was. Nothing is said of the others.
pub fn marks<'a>(
    text: &str,
    source: &str,
    documents: impl Fn(&Named) -> Option<&'a Document>,
) -> Vec<Mark> {
    let mut marks = Vec::new();
    for part in parts(text) {
        let Some(kind) = part.named() else { continue };
        let Some(document) = documents(&kind) else { continue };
        if !document.has(&kind) {
            let named = part.keys.iter().find(|it| it.path == ["kind"]);
            marks.extend(named.map(|it| Mark {
                place: it.place.clone(),
                words: format!("{source} serves no {} at {}.", kind.kind, kind.api_version()),
            }));
            continue;
        }
        for key in &part.keys {
            if marks.len() >= MARKS {
                return marks;
            }
            // Under one that isn't known the others aren't said.
            if let Looked::Unknown { at, holder } = document.look(&kind, &key.path)
                && at + 1 == key.path.len()
                && let Some(name) = key.path.last()
            {
                let words = format!("Unknown field “{name}”: {holder} has none in {source}.");
                marks.push(Mark { place: key.place.clone(), words });
            }
        }
    }
    marks
}
