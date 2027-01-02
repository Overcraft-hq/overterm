//! What an edit is, and how places move through one.

use std::fmt;
use std::ops::Range;

use ropey::Rope;

use crate::position::{self, Point};

/// A selection as its start and end; a caret is an empty one.
pub type Selection = Range<usize>;

/// One replacement, in the text as it was before the edit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub range: Range<usize>,
    pub text: String,
}

impl Change {
    pub fn new(range: Range<usize>, text: impl Into<String>) -> Self {
        Self { range, text: text.into() }
    }

    /// What the text grows by.
    pub(crate) fn growth(&self) -> isize {
        self.text.len() as isize - self.range.len() as isize
    }
}

/// Changes made together and undone together: in the text's order, none over
/// another, all in the text as it was. And the selections they leave, in the
/// text as it becomes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Edit {
    pub changes: Vec<Change>,
    pub selections: Vec<Selection>,
}

impl Edit {
    /// `changes`, with `selections` of the text as it was carried through.
    pub fn carrying(changes: Vec<Change>, selections: &[Selection]) -> Self {
        let selections = carry(selections, &changes);
        Self { changes, selections }
    }

    pub(crate) fn check(&self, text: &Rope) -> Result<(), BadEdit> {
        let mut end = 0;
        for (index, change) in self.changes.iter().enumerate() {
            let Range { start, end: stop } = change.range;
            if start > stop || stop > text.len() || (index > 0 && start < end) {
                return Err(BadEdit);
            }
            if !text.is_char_boundary(start) || !text.is_char_boundary(stop) {
                return Err(BadEdit);
            }
            end = stop;
        }
        Ok(())
    }
}

/// An edit that isn't of this text: past its end, inside a character, or
/// changes out of order. Nothing of it was made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BadEdit;

impl fmt::Display for BadEdit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the edit is not of this text")
    }
}

impl std::error::Error for BadEdit {}

/// A replacement as it was made, for what follows the text (the syntax tree,
/// the view): each in the text as it was just before it, so they are followed
/// one after another in the order given.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Splice {
    pub start: usize,
    pub old_end: usize,
    pub new_end: usize,
    pub start_point: Point,
    pub old_end_point: Point,
    pub new_end_point: Point,
}

/// Makes the changes, last first, so that none moves another.
pub(crate) fn splice(text: &mut Rope, changes: &[Change]) -> Vec<Splice> {
    let mut splices = Vec::with_capacity(changes.len());
    for change in changes.iter().rev() {
        let Range { start, end } = change.range;
        if start == end && change.text.is_empty() {
            continue;
        }
        let start_point = position::point(text, start);
        let old_end_point = position::point(text, end);
        text.remove(start..end);
        text.insert(start, &change.text);
        let new_end = start + change.text.len();
        splices.push(Splice {
            start,
            old_end: end,
            new_end,
            start_point,
            old_end_point,
            new_end_point: position::point(text, new_end),
        });
    }
    splices
}

/// The same changes to `text` as `most` at the most, neighbours made one with
/// the text between them put in again: a text takes many small ones in turn,
/// and what follows it does as well.
pub fn joined(changes: &[Change], text: &Rope, most: usize) -> Vec<Change> {
    let one = |together: &[Change]| {
        let (Some(first), Some(last)) = (together.first(), together.last()) else {
            return Change::new(0..0, "");
        };
        let mut new = String::new();
        let mut at = first.range.start;
        for change in together {
            text.slice(at..change.range.start).chunks().for_each(|chunk| new.push_str(chunk));
            new.push_str(&change.text);
            at = change.range.end;
        }
        Change::new(first.range.start..last.range.end, new)
    };
    changes.chunks(changes.len().div_ceil(most.max(1)).max(1)).map(one).collect()
}

/// Two lists of changes made one after the other as one: `next` is of the text
/// as `first` leaves it, what comes back of the text before both. What `next`
/// takes out of what `first` put in was never there.
pub fn compose(first: &[Change], next: &[Change]) -> Vec<Change> {
    let mut made = Vec::with_capacity(first.len().max(next.len()));
    // How much the text between has grown over the one before, so far.
    let mut growth = 0isize;
    let (mut ours, mut theirs) = (first.iter().peekable(), next.iter().peekable());
    let place = |change: &Change, growth: isize| {
        let start = change.range.start.saturating_add_signed(growth);
        start..start + change.text.len()
    };
    loop {
        // One change for all that touch, in the text between.
        let (one, other) = (ours.peek(), theirs.peek());
        let starts = one.map(|one| place(one, growth).start).into_iter();
        let Some(start) = starts.chain(other.map(|other| other.range.start)).min() else { break };
        let before = start.saturating_add_signed(-growth);
        let (mut end, mut at) = (start, start);
        let mut kept: Vec<(Range<usize>, &str)> = Vec::new();
        let mut text = String::new();
        loop {
            if let Some(one) = ours.next_if(|one| place(one, growth).start <= end) {
                let place = place(one, growth);
                end = end.max(place.end);
                growth += one.growth();
                kept.push((place, &one.text));
            } else if let Some(other) = theirs.next_if(|other| other.range.start <= end) {
                keep(&mut kept, at..other.range.start, &mut text);
                text.push_str(&other.text);
                at = other.range.end;
                end = end.max(at);
            } else {
                break;
            }
        }
        keep(&mut kept, at..end, &mut text);
        made.push(Change::new(before..end.saturating_add_signed(-growth), text));
    }
    made
}

/// What is in `range` of the texts put in, each with its place; those before
/// its end are done with.
fn keep(texts: &mut Vec<(Range<usize>, &str)>, range: Range<usize>, into: &mut String) {
    texts.retain(|(place, text)| {
        let (start, end) = (place.start.max(range.start), place.end.min(range.end));
        if start < end {
            into.push_str(&text[start - place.start..end - place.start]);
        }
        place.end > range.end
    });
}

/// Selections taken through changes: a caret goes along with what is put in
/// at it; a selection takes in what is put in inside it, not at its edges.
pub fn carry(selections: &[Selection], changes: &[Change]) -> Vec<Selection> {
    selections
        .iter()
        .map(|selection| {
            if selection.is_empty() {
                let at = carry_place(selection.start, changes, true);
                return at..at;
            }
            let start = carry_place(selection.start, changes, false);
            start..carry_place(selection.end, changes, true).max(start)
        })
        .collect()
}

/// `after`: a place at an insertion, or inside what is replaced, goes after
/// the new text; otherwise before it.
pub(crate) fn carry_place(place: usize, changes: &[Change], after: bool) -> usize {
    let passed = changes.partition_point(|change| {
        change.range.end < place || (change.range.end == place && !change.range.is_empty())
    });
    let growth: isize = changes[..passed].iter().map(Change::growth).sum();
    let moved = |place: usize| place.saturating_add_signed(growth);
    match changes.get(passed) {
        Some(change) if change.range.start <= place => {
            moved(change.range.start) + if after { change.text.len() } else { 0 }
        }
        _ => moved(place),
    }
}

/// Selections in order, those that overlap or say the same made one.
pub fn merged(selections: impl IntoIterator<Item = Selection>) -> Vec<Selection> {
    let mut sorted: Vec<_> = selections.into_iter().collect();
    sorted.sort_by_key(|selection| (selection.start, selection.end));
    let mut result: Vec<Selection> = Vec::with_capacity(sorted.len());
    for next in sorted {
        match result.last_mut() {
            Some(last)
                if next.start < last.end
                    || next == *last
                    || (next.start == last.end
                        && next.start < next.end
                        && last.start < last.end) =>
            {
                last.end = last.end.max(next.end);
            }
            _ => result.push(next),
        }
    }
    result
}
