//! The text, and every step back from it.

use std::ops::Range;
use std::sync::Arc;

use ropey::Rope;

use crate::edit::{self, BadEdit, Change, Edit, Selection, Splice};
use crate::position::{self, Point};

/// What the undo steps may hold together; past it the oldest go. Replacing
/// everything in a 50 MB file is one step of up to 100 MB.
const MAX_HISTORY_BYTES: usize = if cfg!(test) { 1 << 20 } else { 256 << 20 };

/// What an edit is, for undo: edits of one kind that go on from each other
/// are one step, as a run of typing is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Characters typed, or an input method's text as it is composed.
    Typing,
    /// Backspace, or Delete.
    Deleting,
    /// Anything else: a step of its own.
    Command,
}

/// Which text a buffer has, of all it has had: undone back to it, it is the
/// same one again. Of one buffer; another's say nothing of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct State(u64);

/// What an edit, an undo or a redo did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Applied {
    /// To follow one after another ([`Splice`]).
    pub splices: Vec<Splice>,
    pub selections: Vec<Selection>,
}

#[derive(Debug, Clone)]
struct Step {
    kind: Kind,
    /// In the text before the step.
    changes: Vec<Change>,
    /// What each change replaced.
    removed: Vec<String>,
    before: Vec<Selection>,
    /// Where the first of them was: a place in a text that is gone once the
    /// step is made.
    from: Point,
    after: Vec<Selection>,
    /// The text once it is made.
    state: State,
}

impl Step {
    fn bytes(&self) -> usize {
        let changes = self.changes.iter().map(|change| change.text.len());
        changes.chain(self.removed.iter().map(String::len)).sum::<usize>()
            + self.changes.len() * (size_of::<Change>() + size_of::<String>())
    }

    fn changes_nothing(&self) -> bool {
        self.changes.iter().map(|change| &change.text).eq(&self.removed)
    }

    /// Where each change's new text is, in the text after the step.
    fn places(&self) -> impl Iterator<Item = Range<usize>> {
        let mut growth = 0isize;
        self.changes.iter().map(move |change| {
            let start = change.range.start.saturating_add_signed(growth);
            growth += change.growth();
            start..start + change.text.len()
        })
    }

    /// What takes the step back, in the text after it.
    fn back(&self) -> Vec<Change> {
        self.places()
            .zip(&self.removed)
            .map(|(place, removed)| Change::new(place, removed.as_str()))
            .collect()
    }

    /// Takes `next` in, when it goes on from this step at every place this
    /// one changed: inside what it put in, or right beside what it took out.
    fn absorb(&mut self, next: &[Change], removed: &[String]) -> bool {
        if next.len() != self.changes.len() {
            return false;
        }
        let places: Vec<_> = self.places().collect();
        let goes_on = places.iter().zip(next).enumerate().all(|(index, (place, change))| {
            let Range { start, end } = change.range;
            let inside = place.start <= start && end <= place.end;
            let beside = place.is_empty() && (end == place.start || start == place.start);
            // What it takes out beside is of the text this step left as it
            // was: not of another place's, which this one's range can't hold.
            let after = index.checked_sub(1).map_or(0, |before| places[before].end);
            let until = places.get(index + 1).map_or(usize::MAX, |next| next.start);
            let between = after <= start && end <= until;
            inside || (beside && between && change.text.is_empty())
        });
        if !goes_on {
            return false;
        }
        for (index, place) in places.iter().enumerate() {
            let (change, taken) = (&next[index], &removed[index]);
            let ours = &mut self.changes[index];
            if place.start <= change.range.start && change.range.end <= place.end {
                let inside = change.range.start - place.start..change.range.end - place.start;
                ours.text.replace_range(inside, &change.text);
            } else if change.range.end == place.start {
                self.removed[index].insert_str(0, taken);
                ours.range.start -= taken.len();
            } else {
                self.removed[index].push_str(taken);
                ours.range.end += taken.len();
            }
        }
        true
    }
}

/// A text with its history. A clone shares both with this one, and is made in
/// no time.
#[derive(Debug, Clone)]
pub struct Buffer {
    text: Rope,
    version: u64,
    undo: Vec<Arc<Step>>,
    redo: Vec<Arc<Step>>,
    /// The state under the oldest step kept.
    base: State,
    states: u64,
    saved: Option<State>,
    /// The last step may take the next edit in.
    open: bool,
    bytes: usize,
}

impl Default for Buffer {
    fn default() -> Self {
        Self::new(Rope::new())
    }
}

impl Buffer {
    /// A text as it was saved, with nothing to undo.
    pub fn new(text: impl Into<Rope>) -> Self {
        let base = State(0);
        Self {
            text: text.into(),
            version: 0,
            undo: Vec::new(),
            redo: Vec::new(),
            base,
            states: 0,
            saved: Some(base),
            open: false,
            bytes: 0,
        }
    }

    pub fn text(&self) -> &Rope {
        &self.text
    }

    /// Another one after every change, undone ones too: what was made from an
    /// older text is known by it.
    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn state(&self) -> State {
        self.undo.last().map_or(self.base, |step| step.state)
    }

    /// Not what was saved. Undone back to it, it is again.
    pub fn is_edited(&self) -> bool {
        self.saved != Some(self.state())
    }

    /// `state` is what the file has, even if the text went on since.
    pub fn mark_saved(&mut self, state: State) {
        self.saved = Some(state);
        // Undo comes back to what was saved, not past it.
        self.open = false;
    }

    /// No state of this text is what the file has.
    pub fn mark_unsaved(&mut self) {
        self.saved = None;
    }

    /// Becomes `later`: a clone of this one, changed on another thread while
    /// this one was not. What the file has is what is known of it here.
    pub fn go_on_as(&mut self, later: Self) {
        *self = Self { saved: self.saved, ..later };
    }

    /// The next edit is a step of its own: the caret went elsewhere, or the
    /// person did something between.
    pub fn end_step(&mut self) {
        self.open = false;
    }

    /// Makes `edit`, or nothing when it isn't of this text. `before`: the
    /// selections undo puts back.
    pub fn edit(
        &mut self,
        edit: Edit,
        kind: Kind,
        before: &[Selection],
    ) -> Result<Applied, BadEdit> {
        edit.check(&self.text)?;
        let from = before.first().map_or(0, |first| first.start);
        let from = position::point(&self.text, from);
        let Edit { mut changes, selections } = edit;
        changes.retain(|change| !change.range.is_empty() || !change.text.is_empty());
        if changes.is_empty() {
            return Ok(Applied { splices: Vec::new(), selections });
        }
        let removed: Vec<_> = changes
            .iter()
            .map(|change| self.text.slice(change.range.clone()).to_string())
            .collect();
        let splices = edit::splice(&mut self.text, &changes);
        self.version += 1;
        self.bytes -= self.redo.drain(..).map(|step| step.bytes()).sum::<usize>();
        self.states += 1;
        let state = State(self.states);

        let last = self.undo.last_mut().filter(|step| {
            self.open && kind != Kind::Command && step.kind == kind && step.after == before
        });
        let held = last.as_ref().map_or(0, |step| step.bytes());
        if let Some(step) = last.map(Arc::make_mut)
            && step.absorb(&changes, &removed)
        {
            step.after.clone_from(&selections);
            step.state = state;
            self.bytes = self.bytes - held + step.bytes();
            if step.changes_nothing() {
                // An input method's text, given up before it was one.
                self.bytes -= step.bytes();
                self.undo.pop();
            }
        } else {
            let after = selections.clone();
            let before = before.to_vec();
            let step = Step { kind, changes, removed, before, from, after, state };
            self.bytes += step.bytes();
            self.undo.push(Arc::new(step));
        }
        self.open = kind != Kind::Command;
        self.forget_oldest();
        Ok(Applied { splices, selections })
    }

    /// The last step taken back; nothing when there is none.
    pub fn undo(&mut self) -> Option<Applied> {
        let step = self.undo.pop()?;
        let splices = edit::splice(&mut self.text, &step.back());
        let selections = step.before.clone();
        self.redo.push(step);
        self.version += 1;
        self.open = false;
        Some(Applied { splices, selections })
    }

    /// The last step undone made again.
    pub fn redo(&mut self) -> Option<Applied> {
        let step = self.redo.pop()?;
        let splices = edit::splice(&mut self.text, &step.changes);
        let selections = step.after.clone();
        self.undo.push(step);
        self.version += 1;
        self.open = false;
        Some(Applied { splices, selections })
    }

    /// Every step made since the text was `since` becomes one, undone and made
    /// again together: a Vim insert, from the command that began it to Esc.
    /// False when undo doesn't come back to `since`: nothing is joined then.
    pub fn join(&mut self, since: State) -> bool {
        let at = self.undo.iter().rposition(|step| step.state == since).map(|at| at + 1);
        let Some(first) = at.or((self.base == since).then_some(0)) else { return false };
        self.open = false;
        if self.undo.len() < first + 2 {
            return true;
        }
        let steps = self.undo.split_off(first);
        self.bytes -= steps.iter().map(|step| step.bytes()).sum::<usize>();
        let mut text = self.text.clone();
        for step in steps.iter().rev() {
            edit::splice(&mut text, &step.back());
        }
        let mut changes = Vec::new();
        for step in &steps {
            changes = edit::compose(&changes, &step.changes);
        }
        changes.retain(|change| text.slice(change.range.clone()) != change.text.as_str());
        let removed =
            changes.iter().map(|change| text.slice(change.range.clone()).to_string()).collect();
        let mut steps = steps.into_iter().map(Arc::unwrap_or_clone);
        let (Some(first), Some(last)) = (steps.next(), steps.next_back()) else { return true };
        if changes.is_empty() {
            // Typed and taken out again: the text is the one of `since`.
            if self.saved == Some(last.state) {
                self.saved = Some(since);
            }
            return true;
        }
        let Step { before, from, .. } = first;
        let Step { after, state, .. } = last;
        let step = Step { kind: Kind::Command, changes, removed, before, from, after, state };
        self.bytes += step.bytes();
        self.undo.push(Arc::new(step));
        true
    }

    /// The line and the column the last step was made from: after a redo,
    /// where Vim puts the cursor.
    pub fn made_from(&self) -> Option<Point> {
        self.undo.last().map(|step| step.from)
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }

    /// Everything becomes `text`, as one step: only what differs between the
    /// first and the last difference is touched, so the selections and the
    /// syntax tree keep what they can.
    pub fn replace_all(&mut self, text: &Rope, selections: &[Selection]) -> Applied {
        let start = common(self.text.bytes(), text.bytes(), usize::MAX);
        let start = self.text.floor_char_boundary(start).min(text.floor_char_boundary(start));
        let most = self.text.len().min(text.len()) - start;
        let (mut ours, mut theirs) =
            (self.text.bytes_at(self.text.len()), text.bytes_at(text.len()));
        let end =
            common(std::iter::from_fn(|| ours.prev()), std::iter::from_fn(|| theirs.prev()), most);
        // The end's first character whole, in both.
        let old_end = self.text.ceil_char_boundary(self.text.len() - end);
        let new_end = text.len() - (self.text.len() - old_end);
        let new = text.slice(start..new_end).to_string();
        let edit = Edit::carrying(vec![Change::new(start..old_end, new)], selections);
        self.edit(edit, Kind::Command, selections).expect("made of this text")
    }

    fn forget_oldest(&mut self) {
        let mut gone = 0;
        while self.bytes > MAX_HISTORY_BYTES && gone + 1 < self.undo.len() {
            self.bytes -= self.undo[gone].bytes();
            self.base = self.undo[gone].state;
            gone += 1;
        }
        self.undo.drain(..gone);
    }
}

fn common(ours: impl Iterator<Item = u8>, theirs: impl Iterator<Item = u8>, most: usize) -> usize {
    ours.zip(theirs).take(most).take_while(|(ours, theirs)| ours == theirs).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_bounded_and_the_oldest_goes() {
        let big = "x".repeat(MAX_HISTORY_BYTES / 6);
        let mut buffer = Buffer::default();
        for _ in 0..12 {
            let all = Change::new(0..buffer.text().len(), big.as_str());
            let edit = Edit { changes: vec![all], selections: vec![] };
            buffer.edit(edit, Kind::Command, &[]).expect("of this text");
        }
        assert!(buffer.bytes <= MAX_HISTORY_BYTES);
        assert_eq!(std::iter::from_fn(|| buffer.undo()).count(), 2);
        // What the oldest step left is not the text that was saved.
        assert!(buffer.is_edited());
    }
}
