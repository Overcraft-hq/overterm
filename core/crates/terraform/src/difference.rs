//! One resource's attributes, before and after: those that change, how many don't, which of
//! them force a replacement, and a long text by its lines. What is masked in the plan is a
//! value of its own here too, and never one that could be read.

use overterm_text::{Cancel, Fingerprint, Rope};
use serde_json::value::RawValue;

use crate::json::Json;
use crate::plan::ResourceChange;
use crate::said::{cut, escaped};
use crate::value::{Path, Step, Value};

/// So many attributes are listed; of the rest is said that there are more.
const MOST: usize = 200;
/// Of a value: how deep it is gone into, and how many items a list may have for each to be a
/// line of its own.
const DEEPEST: usize = 12;
const MOST_ITEMS: usize = 64;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attributes<'c> {
    /// In the order of their names, and of their places in a list.
    pub changed: Vec<Attribute<'c>>,
    /// How many stay as they are.
    pub unchanged: usize,
    /// More change than are listed here.
    pub are_more: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Attribute<'c> {
    pub path: Path,
    /// `None` where there is none.
    pub before: Option<&'c Value>,
    pub after: Option<&'c Value>,
    /// It can't be changed in place.
    pub forces: bool,
    /// Of a text that is long, or has JSON in it: what is other in it.
    pub lines: Option<Vec<Line>>,
}

/// One line of a text's difference.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Same(String),
    Gone(String),
    New(String),
    /// Lines that are the same on both sides are left out.
    Gap,
}

impl<'c> Attributes<'c> {
    pub fn of(change: &'c ResourceChange) -> Self {
        let mut changed: Vec<&Path> = change.changed.iter().collect();
        changed.sort_unstable();
        let mut walk = Walk {
            changed,
            replace: &change.replace_paths,
            path: Vec::new(),
            found: Self { changed: Vec::new(), unchanged: 0, are_more: change.more_changed },
        };
        walk.values(change.before.as_ref(), change.after.as_ref());
        walk.found
    }
}

struct Walk<'c> {
    /// Sorted, so that what is below a path comes right after it.
    changed: Vec<&'c Path>,
    replace: &'c [Path],
    path: Vec<Step>,
    found: Attributes<'c>,
}

impl<'c> Walk<'c> {
    fn values(&mut self, before: Option<&'c Value>, after: Option<&'c Value>) {
        // Nothing beside a list or an object: each of its parts is there on one side alone.
        let is_none = |value: Option<&Value>| value.is_none_or(|value| *value == Value::Null);
        let is_deep = self.path.len() >= DEEPEST;
        match (before, after) {
            (Some(Value::Object(fields)), other) if !is_deep && !fields.is_empty() => match other {
                Some(Value::Object(others)) => return self.fields(fields, others),
                other if is_none(other) => return self.fields(fields, &[]),
                _ => {}
            },
            (other, Some(Value::Object(fields))) if !is_deep && !fields.is_empty() => {
                if is_none(other) || matches!(other, Some(Value::Object(_))) {
                    return self.fields(&[], fields);
                }
            }
            (Some(Value::List(items)), Some(Value::List(others)))
                if !is_deep && are_short(items, others) =>
            {
                return self.items(items, others);
            }
            (Some(Value::List(items)), other)
                if !is_deep && are_short(items, &[]) && is_none(other) =>
            {
                return self.items(items, &[]);
            }
            (other, Some(Value::List(items)))
                if !is_deep && are_short(&[], items) && is_none(other) =>
            {
                return self.items(&[], items);
            }
            _ => {}
        }
        // The two may say the same and not be: a masked value, one that is cut.
        let after_it = self.changed.partition_point(|one| one.0 < self.path);
        let is_below = self.changed.get(after_it).is_some_and(|one| one.0.starts_with(&self.path));
        if before == after && !is_below || self.path.is_empty() {
            self.found.unchanged += usize::from(!self.path.is_empty());
            return;
        }
        if self.found.changed.len() == MOST {
            self.found.are_more = true;
            return;
        }
        let forces = |one: &Path| self.path.starts_with(&one.0) || one.0.starts_with(&self.path);
        let lines = match (before, after) {
            (Some(Value::Text(before)), Some(Value::Text(after)))
                if is_long(before) || is_long(after) =>
            {
                Some(lines(before, after))
            }
            _ => None,
        };
        self.found.changed.push(Attribute {
            path: Path(self.path.clone()),
            before,
            after,
            forces: self.replace.iter().any(forces),
            lines,
        });
    }

    /// Both in the order of their names.
    fn fields(&mut self, before: &'c [(String, Value)], after: &'c [(String, Value)]) {
        let (mut old, mut new) = (before.iter().peekable(), after.iter().peekable());
        loop {
            let name = match (old.peek(), new.peek()) {
                (Some(old), Some(new)) => (&old.0).min(&new.0),
                (Some(one), None) | (None, Some(one)) => &one.0,
                (None, None) => return,
            };
            let before = old.next_if(|one| one.0 == *name).map(|one| &one.1);
            let after = new.next_if(|one| one.0 == *name).map(|one| &one.1);
            self.path.push(Step::Name(name.clone()));
            self.values(before, after);
            self.path.pop();
        }
    }

    fn items(&mut self, before: &'c [Value], after: &'c [Value]) {
        for at in 0..before.len().max(after.len()) {
            self.path.push(Step::Place(at));
            self.values(before.get(at), after.get(at));
            self.path.pop();
        }
    }
}

/// Whether each of their items is a line of its own. Two empty ones have none.
fn are_short(items: &[Value], others: &[Value]) -> bool {
    let most = items.len().max(others.len());
    most > 0 && most <= MOST_ITEMS
}

/// One that is hard to read on a line.
fn is_long(text: &str) -> bool {
    const LONG: usize = 80;
    text.contains('\n') || text.chars().nth(LONG).is_some() || pretty(text).is_some()
}

/// What is other in `after`, by lines, with two around it. A policy that is written as JSON
/// on one line is laid out first.
pub fn lines(before: &str, after: &str) -> Vec<Line> {
    const AROUND: usize = 2;
    const MOST_LINES: usize = 120;
    const LONGEST: usize = 400;
    let laid_out = |text: &str| pretty(text).unwrap_or_else(|| text.to_owned());
    let (before, after) = (laid_out(before), laid_out(after));
    let fingerprint = |text: &str| Fingerprint::of(&Rope::from_str(text));
    let changed = fingerprint(&before).changed_in(&fingerprint(&after), &Cancel::default());
    let (old, new): (Vec<&str>, Vec<&str>) = (before.lines().collect(), after.lines().collect());
    let of =
        |all: &[&str], at: usize| all.get(at).map(|line| cut(&escaped(line), LONGEST).into_owned());
    let mut found = Vec::new();
    // Up to where the new text was gone through.
    let mut shown = 0;
    let changed = changed.unwrap_or_default();
    for (at, part) in changed.iter().enumerate() {
        let from = part.now.start.saturating_sub(AROUND).max(shown);
        if from > shown {
            found.push(Line::Gap);
        }
        found.extend((from..part.now.start).filter_map(|at| of(&new, at)).map(Line::Same));
        found.extend(part.before.clone().filter_map(|at| of(&old, at)).map(Line::Gone));
        found.extend(part.now.clone().filter_map(|at| of(&new, at)).map(Line::New));
        // Not into the next part, whose lines aren't the same.
        let next = changed.get(at + 1).map_or(new.len(), |next| next.now.start);
        shown = (part.now.end + AROUND).min(next).max(part.now.end);
        found.extend((part.now.end..shown).filter_map(|at| of(&new, at)).map(Line::Same));
        if found.len() >= MOST_LINES {
            break;
        }
    }
    if shown < new.len() && !found.is_empty() {
        found.push(Line::Gap);
    }
    if found.len() > MOST_LINES {
        found.truncate(MOST_LINES - 1);
        found.push(Line::Gap);
    }
    found
}

/// JSON on lines of its own, in the order of its names; `None` for any other text. A number
/// stays as it is written.
fn pretty(text: &str) -> Option<String> {
    const MOST: usize = 1 << 20;
    let text = text.trim();
    if !text.starts_with(['{', '[']) || text.len() > MOST {
        return None;
    }
    let raw: &RawValue = serde_json::from_str(text).ok()?;
    let mut out = String::new();
    lay_out(&Json::read(raw).ok()?, 0, &mut out);
    Some(out)
}

fn lay_out(json: &Json, depth: usize, out: &mut String) {
    let quoted = |text: &str| serde_json::to_string(text).unwrap_or_default();
    let line = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    let next = |out: &mut String, at: usize| {
        if at > 0 {
            out.push(',');
        }
        line(out, depth + 1);
    };
    match json {
        Json::Null => out.push_str("null"),
        Json::Bool(is_so) => out.push_str(if *is_so { "true" } else { "false" }),
        Json::Number(number) => out.push_str(number),
        Json::Text(text) => out.push_str(&quoted(text)),
        Json::List(items) if items.is_empty() => out.push_str("[]"),
        Json::Object(fields) if fields.is_empty() => out.push_str("{}"),
        Json::List(items) => {
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                next(out, at);
                lay_out(item, depth + 1, out);
            }
            line(out, depth);
            out.push(']');
        }
        Json::Object(fields) => {
            out.push('{');
            for (at, (name, value)) in fields.iter().enumerate() {
                next(out, at);
                out.push_str(&quoted(&name.0));
                out.push_str(": ");
                lay_out(value, depth + 1, out);
            }
            line(out, depth);
            out.push('}');
        }
    }
}
