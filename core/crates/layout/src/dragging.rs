//! Where a tab or an island being dragged belongs, from where the others are
//! drawn.

use std::collections::HashMap;

use crate::ids::{GroupId, TabId};
use crate::tabs::Tabs;

/// How far something reaches along the strip — across for the strip, down for
/// the vertical list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Span {
    pub start: f32,
    pub end: f32,
}

impl Span {
    pub fn new(start: f32, end: f32) -> Self {
        Self { start, end }
    }

    pub fn middle(self) -> f32 {
        f32::midpoint(self.start, self.end)
    }

    /// Its edges belong to it: a drop right on a chip's edge is on it.
    pub fn contains(self, at: f32) -> bool {
        (self.start..=self.end).contains(&at)
    }

    /// From the first's start to the last's end, over all of them.
    pub fn over(spans: impl IntoIterator<Item = Self>) -> Option<Self> {
        spans.into_iter().reduce(|a, b| Self::new(a.start.min(b.start), a.end.max(b.end)))
    }
}

/// Where the strip drew its tabs and its islands' chips, a moment ago.
#[derive(Clone, Debug, Default)]
pub struct Frames {
    pub tabs: HashMap<TabId, Span>,
    pub chips: HashMap<GroupId, Span>,
}

impl Tabs {
    /// The island under `at`, if any: its chip and its tabs together.
    pub fn island_at(&self, at: f32, frames: &Frames) -> Option<GroupId> {
        let over = |it: &GroupId| self.island_span(*it, frames).is_some_and(|it| it.contains(at));
        self.groups.iter().filter(|it| !it.is_stashed()).map(|it| it.id).find(over)
    }

    /// Where an island is now; None when nothing of it is drawn.
    pub fn island_span(&self, id: GroupId, frames: &Frames) -> Option<Span> {
        let members = self.in_group(id).filter_map(|it| frames.tabs.get(&it.id));
        Span::over(members.chain(frames.chips.get(&id)).copied())
    }

    /// Where a dragged tab belongs for a pointer at `at`: after every other
    /// tab of its part (pinned or not) whose middle the pointer has passed.
    ///
    /// The same answer twice under frames a moment old, which is the point:
    /// swapping with the tab under the pointer saw the one just swapped with
    /// still there, and swapped back, thirty times in one drag.
    pub fn drag_move(&mut self, id: TabId, at: f32, frames: &Frames) {
        let Some(from) = self.index(id) else { return };
        let pinned = self.tabs[from].pinned;
        let tab = self.tabs.remove(from);
        // A tab of a collapsed island is where the island's chip is; one of a
        // stashed island is nowhere, and says nothing.
        let middle = |index: usize| {
            let tab = &self.tabs[index];
            let drawn = frames.tabs.get(&tab.id);
            drawn.or_else(|| frames.chips.get(&tab.group?)).map(|it| it.middle())
        };
        let part = (0..self.tabs.len()).filter(|&it| self.tabs[it].pinned == pinned);
        let start = if pinned { 0 } else { self.pinned_count() };
        let to = after_passed(part, middle, at).unwrap_or(start);
        self.tabs.insert(to, tab);
    }

    /// A tab dropped at `at`: into the island it is over, out of the one it
    /// was in when it is between them. Its place first, then the islands are
    /// pulled together around it, so that it keeps the place it was given.
    pub fn drop_tab(&mut self, id: TabId, at: f32, frames: &Frames) {
        if !self.get(id).is_some_and(|it| !it.pinned) {
            return self.drag_move(id, at, frames);
        }
        // Narrowed to one island there is no outside to drop it on.
        let group = self.focused.or_else(|| self.island_at(at, frames));
        if let Some(tab) = self.get_mut(id) {
            tab.group = group;
        }
        self.drag_move(id, at, frames);
        self.normalize();
        self.keep_selection_drawn();
    }

    /// The same while it is still held, so that what is seen is what letting
    /// go gives; the island it is over then. A collapsed one takes it only
    /// when it is let go: in it, it would be out of sight.
    pub fn drag_tab(&mut self, id: TabId, at: f32, frames: &Frames) -> Option<GroupId> {
        let loose = self.get(id).is_some_and(|it| !it.pinned) && self.focused.is_none();
        let over = self.island_at(at, frames).filter(|_| loose);
        if !over.and_then(|it| self.group(it)).is_some_and(|it| it.is_collapsed()) {
            self.drop_tab(id, at, frames);
        }
        over
    }

    /// A whole island dragged by its chip, past loose tabs and other islands
    /// alike. Moving its first tab alone left it where the rest of it was: it
    /// could go left and never right.
    pub fn drag_group(&mut self, id: GroupId, at: f32, frames: &Frames) {
        let mut pieces = self.pieces_unpinned();
        let group = |tab: TabId| self.get(tab).and_then(|it| it.group);
        let Some(from) = pieces.iter().position(|it| group(it[0]) == Some(id)) else { return };
        let moving = pieces.remove(from);
        let middle = |index: usize| {
            let first = pieces[index][0];
            let span = match group(first) {
                Some(group) => self.island_span(group, frames),
                None => frames.tabs.get(&first).copied(),
            };
            span.map(Span::middle)
        };
        let to = after_passed(0..pieces.len(), middle, at).unwrap_or(0);
        pieces.insert(to, moving);
        self.reorder(pieces.into_iter().flatten());
    }
}

/// The place after as many of the drawn ones as the pointer has passed.
/// Counted, not looked up: that is what makes it hold still under old frames.
fn after_passed(
    of: impl Iterator<Item = usize>,
    middle: impl Fn(usize) -> Option<f32>,
    at: f32,
) -> Option<usize> {
    let drawn: Vec<(usize, f32)> = of.filter_map(|it| Some((it, middle(it)?))).collect();
    let passed = drawn.iter().filter(|it| it.1 < at).count();
    passed.checked_sub(1).map(|it| drawn[it].0 + 1)
}
