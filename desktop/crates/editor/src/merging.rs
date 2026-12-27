//! A merge's conflicts, in the file itself: whose lines are whose is shaded,
//! and over the text a bar goes from one to the next and takes a side of it.
//! They are read beside the interface when the file is opened, and again
//! after an edit that touched a mark or brought one; any other edit only
//! moves them.
//!
//! Nothing is told to git from here. How many are left the pane's owner hears
//! ([`EditorEvent::Conflicts`]), and "Mark Resolved" is there only for an owner
//! that does something about it ([`EditorPane::offer_mark_resolved`]).

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Hsla, Role, SharedString, Task, WeakEntity, Window, prelude::*,
};
use gpui_base::input::{LineDecoration, LineDecorationCollection, LineDecorationProvider};
use overterm_text::{
    Cancel, Edit, Kind, MARK_SIZE, MergeConflict, Selection, Sides, Splice, Taken, Unclear,
    has_mark, may_begin_conflict, position,
};

use crate::bridge::Moved;
use crate::keys;
use crate::pane::{EditorEvent, EditorPane};

/// An edit of more is not looked through for marks: the text is read again.
const LOOKED_THROUGH: usize = 64 << 10;
const SPLICES: usize = 500;
/// So many lines over a conflict that one goes to.
const OVER: f64 = 2.;

const NONE: &str = "There is no conflict in this text";

#[derive(Default)]
pub(crate) struct Merging {
    /// In the text's order. While it is read again, those that were, where
    /// they are by now.
    pub conflicts: Vec<MergeConflict>,
    /// How many signs a mark has in this file, once that was worth asking.
    size: Option<usize>,
    reading: Option<Reading>,
    /// There was one: a mark that stands alone is what is left of it.
    had: bool,
    /// There are such marks, and none of them is among `conflicts`.
    passes_over: bool,
    offers: bool,
    /// How many the owner was told of.
    told: usize,
    shades: Option<LineDecorationCollection>,
    /// How often the text was read.
    #[cfg(test)]
    pub read: usize,
    /// How often the view asked for the shades.
    #[cfg(test)]
    pub shaded: std::cell::Cell<usize>,
}

struct Reading {
    cancel: Cancel,
    _task: Task<()>,
}

impl Drop for Reading {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

impl Merging {
    #[cfg(test)]
    pub fn is_read(&self) -> bool {
        self.reading.is_none() && self.read > 0
    }

    /// The one that `caret` is in; else the next below it, else the last.
    fn current(&self, caret: usize) -> Option<usize> {
        let next = self.conflicts.partition_point(|one| one.place.end <= caret);
        Some(next.min(self.conflicts.len().checked_sub(1)?))
    }

    /// The next one from `caret`, or the one before, and around.
    fn step(&self, caret: usize, next: bool) -> Option<usize> {
        let all = &self.conflicts;
        let last = all.len().checked_sub(1)?;
        Some(if next {
            let next = all.partition_point(|one| one.place.start <= caret);
            if next > last { 0 } else { next }
        } else {
            all.partition_point(|one| one.place.end <= caret).checked_sub(1).unwrap_or(last)
        })
    }

    /// Whether an edit did something to a mark, which `text` is the text after.
    fn is_touched(&self, splices: &[Splice], text: &overterm_text::Rope) -> bool {
        if self.passes_over || splices.len() > SPLICES {
            return true;
        }
        let has_touched = |splice: &Splice| {
            let first = self.conflicts.partition_point(|one| one.place.end < splice.start);
            let near = self.conflicts[first..].iter();
            let near = near.take_while(|one| one.place.start <= splice.old_end);
            let touches =
                |mark: &Selection| mark.start <= splice.old_end && mark.end >= splice.start;
            near.flat_map(MergeConflict::marks).any(|mark| touches(&mark))
        };
        let mut grown = 0;
        let brings = |splice: &Splice| {
            let new = splice.start.saturating_add_signed(grown)
                ..splice.new_end.saturating_add_signed(grown);
            grown += splice.new_end as isize - splice.old_end as isize;
            new.len() > LOOKED_THROUGH
                || has_mark(text, new.clone(), self.size.unwrap_or(MARK_SIZE))
                || self.size.is_none() && may_begin_conflict(text, new, &Cancel::default())
        };
        splices.iter().any(has_touched) || splices.iter().rev().any(brings)
    }
}

fn why(why: Unclear) -> &'static str {
    match why {
        Unclear::NotClosed => "it doesn’t end",
        Unclear::NotOpened => "it doesn’t begin",
        Unclear::Nested => "another one is within it",
        Unclear::Uneven => "where one side ends isn’t clear",
        Unclear::Alone => "this mark is all there is of it",
    }
}

fn words(index: usize, count: usize, conflict: &MergeConflict) -> String {
    let which = format!("Conflict {} of {count}", index + 1);
    match &conflict.sides {
        Ok(Sides { ours, theirs, .. }) if !ours.name.is_empty() && !theirs.name.is_empty() => {
            format!("{which} · ours {}, theirs {}", ours.name, theirs.name)
        }
        Ok(_) => which,
        Err(unclear) => format!("{which} can only be edited by hand: {}", why(*unclear)),
    }
}

/// Asked for the lines on the screen whenever they are drawn: they are always
/// those of the text as it is.
struct Shades(WeakEntity<EditorPane>);

impl LineDecorationProvider for Shades {
    fn line_decorations(&self, rows: Range<usize>, cx: &App) -> Vec<LineDecoration> {
        let Some(pane) = self.0.upgrade() else { return Vec::new() };
        let pane = pane.read(cx);
        #[cfg(test)]
        pane.merging.shaded.update(|it| it + 1);
        let shades = pane.shades(rows);
        shades
            .into_iter()
            .map(|(row, color)| LineDecoration::new(row).with_background(color))
            .collect()
    }
}

impl EditorPane {
    // Read

    /// Only a file's: whatever else is a text comes from no merge.
    pub(crate) fn read_conflicts(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.document.file().map(|file| file.path().to_owned()) else { return };
        let (text, cancel) = (self.text().clone(), Cancel::default());
        let (files, size) = (self.options.files.clone(), self.merging.size);
        #[cfg(test)]
        {
            self.merging.read += 1;
        }
        let cancelled = cancel.clone();
        let read = cx.background_executor().spawn(async move {
            let size = match (size, files) {
                (Some(size), _) => Some(size),
                (None, None) => Some(MARK_SIZE),
                (None, Some(files)) if may_begin_conflict(&text, 0..text.len(), &cancelled) => {
                    Some(files.mark_size(&file).await.unwrap_or(MARK_SIZE))
                }
                (None, Some(_)) => None,
            };
            let size_is = size.unwrap_or(MARK_SIZE);
            Some((size, MergeConflict::all_in(&text, size_is, &cancelled)?))
        });
        let task = cx.spawn(async move |pane, cx| {
            let Some((size, conflicts)) = read.await else { return };
            let _ = pane.update(cx, |pane, cx| {
                pane.merging.reading = None;
                pane.merging.size = size;
                pane.set_conflicts(conflicts, cx);
            });
        });
        self.merging.reading = Some(Reading { cancel, _task: task });
    }

    /// It is another file: one's marks may be of another size there, and whoever
    /// has a file marked resolved meant the one it was.
    pub(crate) fn read_conflicts_anew(&mut self, cx: &mut Context<Self>) {
        (self.merging.size, self.merging.offers) = (None, false);
        self.read_conflicts(cx);
    }

    fn set_conflicts(&mut self, mut conflicts: Vec<MergeConflict>, cx: &mut Context<Self>) {
        let merging = &mut self.merging;
        let is_alone = |one: &MergeConflict| one.sides == Err(Unclear::Alone);
        merging.had |= !conflicts.iter().all(is_alone);
        merging.passes_over = !(merging.had || merging.offers || conflicts.is_empty());
        if merging.passes_over {
            conflicts.clear();
        }
        if merging.conflicts != conflicts {
            merging.conflicts = conflicts;
            if merging.shades.is_none() {
                self.shade_lines(cx);
            }
            // The lines are shaded otherwise.
            self.view.update(cx, |_, cx| cx.notify());
            cx.notify();
        }
        let left = self.merging.conflicts.len();
        if std::mem::replace(&mut self.merging.told, left) != left {
            cx.emit(EditorEvent::Conflicts(left));
        }
    }

    fn shade_lines(&mut self, cx: &mut Context<Self>) {
        let shades = Rc::new(Shades(cx.weak_entity()));
        let shades =
            self.view.update(cx, |view, cx| view.create_line_decorations_collection(shades, cx));
        self.merging.shades = Some(shades);
    }

    /// Another view: the lines are shaded in that.
    pub(crate) fn merging_enters(&mut self, cx: &mut Context<Self>) {
        if self.merging.shades.is_some() {
            self.shade_lines(cx);
        }
    }

    pub(crate) fn conflicts_follow(&mut self, splices: &[Splice], cx: &mut Context<Self>) {
        if self.document.file().is_none() {
            return;
        }
        let is_touched = self.merging.is_touched(splices, self.document.buffer().text());
        let mut moved = Moved::new(splices);
        for one in &mut self.merging.conflicts {
            one.go(|place| moved.go(place, false));
        }
        // What is being read is another text by now.
        if is_touched || self.merging.reading.is_some() {
            self.read_conflicts(cx);
        }
    }

    /// Has those of the text as it is, for whoever does something to one;
    /// false in the moment in which git is still asked about them.
    fn has_conflicts_read(&mut self, cx: &mut Context<Self>) -> bool {
        if self.merging.reading.is_none() {
            return true;
        }
        let Some(size) = self.merging.size else { return false };
        self.merging.reading = None;
        let read = MergeConflict::all_in(self.text(), size, &Cancel::default());
        self.set_conflicts(read.unwrap_or_default(), cx);
        true
    }

    // Gone to, and taken

    fn current_conflict(&self, cx: &App) -> Option<usize> {
        self.merging.current(self.standing(cx)[0].0.start)
    }

    pub(crate) fn next_conflict(
        &mut self,
        _: &keys::NextConflict,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_to_conflict(true, cx);
    }

    pub(crate) fn previous_conflict(
        &mut self,
        _: &keys::PreviousConflict,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_to_conflict(false, cx);
    }

    fn step_to_conflict(&mut self, next: bool, cx: &mut Context<Self>) {
        let caret = self.standing(cx)[0].0.start;
        match self.merging.step(caret, next) {
            Some(index) => {
                self.leave_place(cx);
                self.go_to_conflict(index, cx);
            }
            None => self.say(NONE, cx),
        }
    }

    /// The caret goes before it, and as much of it is seen as there is room for.
    fn go_to_conflict(&mut self, index: usize, cx: &mut Context<Self>) {
        let place = self.merging.conflicts[index].place.clone();
        self.go(vec![(place.start..place.start, false)], cx);
        let last = position::letter_before(self.text(), place.end);
        let (Some((top, height)), Some((bottom, _))) =
            (self.height_above(place.start, cx), self.height_above(last, cx))
        else {
            return;
        };
        let view = self.view.read(cx);
        let above = -view.scroll_y_f64();
        let seen = above..above + f64::from(f32::from(view.input_bounds().size.height));
        if top < seen.start || bottom + height > seen.end {
            self.scroll_to((top - OVER * height).max(0.), place.start, cx);
        }
    }

    pub(crate) fn accept_ours(
        &mut self,
        _: &keys::AcceptOurs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_side(Taken::Ours, window, cx);
    }

    pub(crate) fn accept_theirs(
        &mut self,
        _: &keys::AcceptTheirs,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_side(Taken::Theirs, window, cx);
    }

    pub(crate) fn accept_both(
        &mut self,
        _: &keys::AcceptBoth,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.take_side(Taken::Both, window, cx);
    }

    /// Of the one the bar tells of, as one step to undo; then on to the next.
    fn take_side(&mut self, taken: Taken, window: &mut Window, cx: &mut Context<Self>) {
        if !self.has_conflicts_read(cx) {
            return self.say("This text is still looked through for conflicts", cx);
        }
        let Some(index) = self.current_conflict(cx) else { return self.say(NONE, cx) };
        let conflict = &self.merging.conflicts[index];
        let Some(changes) = conflict.take(taken) else {
            return self.say(words(index, self.merging.conflicts.len(), conflict), cx);
        };
        let at = conflict.place.start;
        let edit = Edit { changes, selections: std::iter::once(at..at).collect() };
        self.document.buffer_mut().end_step();
        self.edit(edit, Kind::Command, window, cx);
        self.document.buffer_mut().end_step();
        if self.has_conflicts_read(cx)
            && let Some(next) = self.current_conflict(cx)
        {
            self.go_to_conflict(next, cx);
        }
    }

    // Resolved

    /// Whether "Mark Resolved" is there once no conflict is left: for an owner
    /// that knows of the merge the file is in, and tells git
    /// ([`EditorEvent::Resolved`]).
    pub fn offer_mark_resolved(&mut self, offers: bool, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.merging.offers, offers) != offers {
            // One mark may be left over.
            self.read_conflicts(cx);
            cx.notify();
        }
    }

    pub(crate) fn mark_resolved(
        &mut self,
        _: &keys::MarkResolved,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.merging.offers {
            return self.say("No merge is known in which this file is", cx);
        }
        if !self.is_resolved(cx) {
            return self.say("Conflicts are left in this text", cx);
        }
        let saved = if self.is_unsaved() { self.save(window, cx) } else { Task::ready(true) };
        cx.spawn(async move |pane, cx| {
            if saved.await {
                let _ = pane.update(cx, |pane, cx| {
                    // It may have been edited since.
                    if pane.is_resolved(cx) && !pane.is_unsaved() {
                        cx.emit(EditorEvent::Resolved);
                    }
                });
            }
        })
        .detach();
    }

    fn is_resolved(&mut self, cx: &mut Context<Self>) -> bool {
        self.has_conflicts_read(cx) && self.merging.conflicts.is_empty()
    }

    // As it is drawn

    /// The lines among `rows` that belong to one, and their colours.
    pub(crate) fn shades(&self, rows: Range<usize>) -> Vec<(usize, Hsla)> {
        let (text, look) = (self.text(), &self.look);
        let seen = position::line_start(text, rows.start)..position::line_start(text, rows.end);
        let conflicts = &self.merging.conflicts;
        let first = conflicts.partition_point(|one| one.place.end <= seen.start);
        let mut shades = Vec::new();
        let mut shade = |lines: &Selection, color: Hsla| {
            if !lines.is_empty() && lines.start < seen.end && lines.end > seen.start {
                let from = position::line(text, lines.start).max(rows.start);
                let to = (position::line(text, lines.end - 1) + 1).min(rows.end);
                shades.extend((from..to).map(|row| (row, color)));
            }
        };
        for one in conflicts[first..].iter().take_while(|one| one.place.start < seen.end) {
            let mark =
                if one.sides.is_ok() { look.text.opacity(0.1) } else { look.error.opacity(0.16) };
            one.marks().iter().for_each(|lines| shade(lines, mark));
            if let Ok(Sides { ours, base, theirs }) = &one.sides {
                shade(&ours.lines, look.added.opacity(0.14));
                if let Some(base) = base {
                    shade(&base.lines, look.caution.opacity(0.1));
                }
                shade(&theirs.lines, look.note.opacity(0.14));
            }
        }
        shades
    }

    pub(crate) fn tells_of_conflicts(&self) -> bool {
        !self.merging.conflicts.is_empty() || self.merging.offers
    }

    pub(crate) fn merge_words(&self, cx: &App) -> SharedString {
        let conflicts = &self.merging.conflicts;
        match self.current_conflict(cx) {
            Some(index) => words(index, conflicts.len(), &conflicts[index]).into(),
            None => "No conflict is left in this file.".into(),
        }
    }

    pub(crate) fn merge_bar(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.tells_of_conflicts() {
            return None;
        }
        let current = self.current_conflict(cx).map(|index| &self.merging.conflicts[index]);
        let mut buttons = Vec::new();
        if current.is_some() {
            let step = |id, sign, name, next| {
                self.button(id, sign, name)
                    .flex_none()
                    .debug_selector(|| id.to_owned())
                    .on_click(cx.listener(move |pane, _, _, cx| pane.step_to_conflict(next, cx)))
                    .into_any_element()
            };
            buttons.push(step("previous-conflict", "‹", "Previous Conflict", false));
            buttons.push(step("next-conflict", "›", "Next Conflict", true));
        }
        if current.is_some_and(|one| one.sides.is_ok()) && self.can_edit() {
            buttons.push(self.choice("ours", "Accept Ours", cx, |pane, window, cx| {
                pane.take_side(Taken::Ours, window, cx);
            }));
            buttons.push(self.choice("theirs", "Accept Theirs", cx, |pane, window, cx| {
                pane.take_side(Taken::Theirs, window, cx);
            }));
            buttons.push(self.choice("both", "Accept Both", cx, |pane, window, cx| {
                pane.take_side(Taken::Both, window, cx);
            }));
        }
        if current.is_none() {
            buttons.push(self.choice("resolved", "Mark Resolved", cx, |pane, window, cx| {
                pane.mark_resolved(&keys::MarkResolved, window, cx);
            }));
        }
        let look = &self.look;
        // It says something else wherever the caret goes: nobody is alarmed.
        let bar = self.bar(self.merge_words(cx), buttons).id("merge").role(Role::Status);
        Some(bar.bg(look.background.blend(look.note.opacity(0.16))).into_any_element())
    }
}
