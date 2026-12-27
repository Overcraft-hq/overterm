//! The ordered tabs of one window and which one is selected.
//!
//! What holds after every method: the pinned tabs come first, and none of
//! them is in an island; an island's tabs are one run; every island has a
//! tab; one tab is selected while there is any, and it is one the strip draws
//! while the strip draws one.

use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::activity::Activity;
use crate::closing::Closing;
use crate::color::TabColor;
use crate::groups::Group;
use crate::ids::{GroupId, PaneId, TabId};
use crate::name;
use crate::splits::{Direction, SplitTree};

/// A tab: what is said of it in the strip, and its panes.
#[derive(Clone, Debug)]
pub struct Tab {
    pub id: TabId,
    pub(crate) pinned: bool,
    pub(crate) group: Option<GroupId>,
    /// The mark a person gave it.
    pub color: Option<TabColor>,
    /// The name a person gave it, over whatever its shell says.
    pub custom_title: Option<String>,
    /// The title of the pane with the keyboard.
    pub shell_title: String,
    /// Where that pane is.
    pub directory: Option<PathBuf>,
    pub activity: Activity,
    /// Its marks are drawn quietly, and nobody is told of them.
    pub muted: bool,
    pub panes: SplitTree<PaneId>,
    /// The pane with the keyboard; always one of `panes`.
    pub focused: PaneId,
    /// The one pane shown alone, full size.
    pub zoomed: Option<PaneId>,
    /// The pane that last changed what the tab says of itself.
    pub said_by: Option<PaneId>,
}

impl Tab {
    /// A tab of one pane. Until its shell says more it is called by its
    /// folder.
    pub fn new(pane: PaneId, directory: Option<PathBuf>) -> Self {
        let folder = directory.as_ref().and_then(|it| it.file_name());
        let shell_title =
            folder.map_or_else(|| "Terminal".into(), |it| it.to_string_lossy().into());
        Self {
            id: TabId::new(),
            pinned: false,
            group: None,
            color: None,
            custom_title: None,
            shell_title,
            directory,
            activity: Activity::default(),
            muted: false,
            panes: SplitTree::Leaf(pane),
            focused: pane,
            zoomed: None,
            said_by: None,
        }
    }

    /// What the strip shows: the name it was given, else the shell's title
    /// cut to the folder itself.
    pub fn title(&self) -> &str {
        self.custom_title.as_deref().unwrap_or_else(|| name::shortened(&self.shell_title))
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned
    }

    pub fn group(&self) -> Option<GroupId> {
        self.group
    }

    pub fn is_split(&self) -> bool {
        matches!(self.panes, SplitTree::Split { .. })
    }

    /// The panes that are seen while the tab is: all of them, or the zoomed
    /// one.
    pub fn shown(&self) -> Vec<PaneId> {
        self.zoomed.map_or_else(|| self.panes.leaves(), |it| vec![it])
    }

    /// The pane its mark is about: the one that raised it, else the one with
    /// the keyboard.
    pub fn told_by(&self) -> PaneId {
        self.said_by.filter(|it| self.panes.contains(*it)).unwrap_or(self.focused)
    }

    /// The keyboard to one of its panes, which is seen from then on.
    pub fn go_to(&mut self, pane: PaneId) {
        if self.panes.contains(pane) {
            self.focused = pane;
            self.zoomed = self.zoomed.filter(|it| *it == pane);
        }
    }

    /// A new pane beside one of its own, half each, with the keyboard.
    pub fn split(&mut self, at: PaneId, new: PaneId, to: Direction) {
        self.panes = self.panes.clone().inserting(new, at, to);
        self.go_to(new);
    }

    /// One of its panes out of it, and the keyboard to the one that gets its
    /// room. False for the last, with which the tab goes.
    pub fn without(&mut self, pane: PaneId) -> bool {
        let beside = self.panes.beside(pane);
        let Some(rest) = self.panes.clone().removing(pane) else { return false };
        self.panes = rest;
        if self.focused == pane
            && let Some(beside) = beside
        {
            self.focused = beside;
        }
        self.zoomed = self.zoomed.filter(|it| *it != pane && self.is_split());
        true
    }

    /// A pane alone, or all of them again.
    pub fn toggle_zoom(&mut self, pane: PaneId) {
        let alone = self.is_split() && self.zoomed.is_none() && self.panes.contains(pane);
        self.zoomed = None;
        self.go_to(pane);
        self.zoomed = alone.then_some(pane);
    }
}

#[derive(Clone, Debug, Default)]
pub struct Tabs {
    pub(crate) tabs: Vec<Tab>,
    pub(crate) groups: Vec<Group>,
    pub(crate) selected: Option<TabId>,
    /// ⌘-clicked, for what is done to several. Never the selected one, which
    /// is always part of it.
    marked: BTreeSet<TabId>,
    pub(crate) focused: Option<GroupId>,
    /// Closed a moment ago and still running, oldest first.
    pub(crate) closing: Vec<Closing>,
    /// A session is coming back: its islands are there before their tabs.
    pub(crate) restoring: bool,
}

impl Tabs {
    pub fn new() -> Self {
        Self::default()
    }

    // Reading.

    pub fn iter(&self) -> std::slice::Iter<'_, Tab> {
        self.tabs.iter()
    }

    pub fn len(&self) -> usize {
        self.tabs.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }

    pub fn get(&self, id: TabId) -> Option<&Tab> {
        self.tabs.iter().find(|it| it.id == id)
    }

    /// For what a tab says of itself. Its place, its pin and its island are
    /// the store's to change, and their fields can't be reached from outside.
    pub fn get_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        self.tabs.iter_mut().find(|it| it.id == id)
    }

    /// One in the strip, or one closed a moment ago that still runs.
    pub fn live_mut(&mut self, id: TabId) -> Option<&mut Tab> {
        let closing = self.closing.iter_mut().map(|it| &mut it.tab);
        self.tabs.iter_mut().chain(closing).find(|it| it.id == id)
    }

    /// The tab a pane is in, the closing ones among them: a program goes on
    /// saying things while its tab is on its way out.
    pub fn of_pane(&self, pane: PaneId) -> Option<&Tab> {
        let closing = self.closing.iter().map(|it| &it.tab);
        self.tabs.iter().chain(closing).find(|it| it.panes.contains(pane))
    }

    pub fn index(&self, id: TabId) -> Option<usize> {
        self.tabs.iter().position(|it| it.id == id)
    }

    pub fn selected(&self) -> Option<&Tab> {
        self.get(self.selected?)
    }

    pub fn selected_id(&self) -> Option<TabId> {
        self.selected
    }

    pub(crate) fn pinned_count(&self) -> usize {
        self.tabs.iter().take_while(|it| it.pinned).count()
    }

    // Opening, closing, selecting.

    /// Chrome's rule for the place: a new tab goes right after `anchor`, the
    /// one it was opened from — from a pinned one, first among the others.
    ///
    /// Which island it joins is `joining`, decided by [`placement`] and never
    /// taken from the anchor: an island that held every tab swallowed every
    /// new one silently. A tab that joins nothing goes after the anchor all
    /// the same, and is then slid past the anchor's island.
    ///
    /// [`placement`]: crate::placement()
    pub fn insert(&mut self, mut tab: Tab, after: Option<TabId>, joining: Option<GroupId>) {
        let id = tab.id;
        if let Some(group) = joining {
            tab.group = Some(group);
            tab.pinned = false;
        }
        let at = match after.and_then(|it| self.index(it)) {
            Some(index) if tab.pinned => (index + 1).min(self.pinned_count()),
            Some(index) => (index + 1).max(self.pinned_count()),
            None => self.tabs.len(),
        };
        self.tabs.insert(at, tab);
        self.selected = Some(id);
        self.marked.clear();
        self.normalize();
        if !self.restoring {
            self.show(id);
        }
    }

    /// Takes a tab out. The selection goes to its right neighbour, else the
    /// left one (Chrome's rule), among those the strip draws.
    pub fn remove(&mut self, id: TabId) -> Option<Tab> {
        let index = self.index(id)?;
        let next = (self.selected == Some(id)).then(|| {
            let drawn = self.drawn();
            let others = |it: &&TabId| **it != id;
            let right = drawn.iter().filter(others).find(|it| self.index(**it) > Some(index));
            let left = drawn.iter().rev().find(others);
            right.or(left).copied()
        });
        let tab = self.tabs.remove(index);
        self.marked.remove(&id);
        if let Some(next) = next {
            let fallback = || self.tabs.get(index.min(self.tabs.len().saturating_sub(1)));
            self.selected = next.or_else(|| fallback().map(|it| it.id));
        }
        self.prune();
        self.keep_selection_drawn();
        Some(tab)
    }

    /// Nothing when it is selected already: whoever follows the selection
    /// gives the pane the keyboard, and that ended a rename the moment it
    /// began. Whether the selection changed.
    pub fn select(&mut self, id: TabId) -> bool {
        // A plain press starts anew: what was ⌘-clicked goes.
        self.marked.clear();
        if self.selected == Some(id) || self.index(id).is_none() {
            return false;
        }
        self.selected = Some(id);
        true
    }

    /// ⌘-click: into the marked set or out of it. The selected tab is always
    /// part of what is done, and can't be unmarked.
    pub fn toggle_mark(&mut self, id: TabId) {
        if Some(id) != self.selected && self.index(id).is_some() && !self.marked.remove(&id) {
            self.marked.insert(id);
        }
    }

    pub fn clear_marks(&mut self) {
        self.marked.clear();
    }

    pub fn is_marked(&self, id: TabId) -> bool {
        self.marked.contains(&id)
    }

    /// What a command for several acts on: the marked tabs and the selected
    /// one, in the strip's order.
    pub fn chosen(&self) -> Vec<TabId> {
        let chosen = |it: &&Tab| self.marked.contains(&it.id) || self.selected == Some(it.id);
        self.tabs.iter().filter(chosen).map(|it| it.id).collect()
    }

    // Pinning and moving.

    /// Pinning puts it last of the pinned ones, out of its island; unpinning
    /// first after them.
    pub fn set_pinned(&mut self, id: TabId, pinned: bool) {
        let Some(index) = self.index(id).filter(|&it| self.tabs[it].pinned != pinned) else {
            return;
        };
        let mut tab = self.tabs.remove(index);
        tab.pinned = pinned;
        tab.group = None;
        self.tabs.insert(self.pinned_count(), tab);
        self.normalize();
        self.keep_selection_drawn();
    }

    /// Moves a tab to where `target` is, when both are pinned or neither is.
    pub fn move_to(&mut self, id: TabId, target: TabId) {
        let (Some(from), Some(to)) = (self.index(id), self.index(target)) else { return };
        if from != to && self.tabs[from].pinned == self.tabs[to].pinned {
            let tab = self.tabs.remove(from);
            self.tabs.insert(to, tab);
            self.normalize();
        }
    }

    /// Moves a tab by so many places, no further than its part goes: the
    /// pinned tabs, its island's, or the rest.
    pub fn move_by(&mut self, id: TabId, places: isize) {
        let Some(from) = self.index(id) else { return };
        let pinned = self.pinned_count();
        let (first, last) = match self.tabs[from].group {
            _ if self.tabs[from].pinned => (0, pinned - 1),
            Some(group) => {
                let mut run = (0..self.tabs.len()).filter(|&it| self.tabs[it].group == Some(group));
                let first = run.next().unwrap_or(from);
                (first, run.next_back().unwrap_or(first))
            }
            None => return self.move_loose_by(id, places),
        };
        let to = from.saturating_add_signed(places).clamp(first, last);
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
    }

    /// A loose tab steps over a whole island at a time: a place inside one
    /// isn't a place for it.
    fn move_loose_by(&mut self, id: TabId, places: isize) {
        let mut pieces = self.pieces_unpinned();
        let Some(from) = pieces.iter().position(|it| it[0] == id) else { return };
        let to = from.saturating_add_signed(places).min(pieces.len() - 1);
        let piece = pieces.remove(from);
        pieces.insert(to, piece);
        self.reorder(pieces.into_iter().flatten());
    }

    /// The tabs after the pinned ones as wholes: each island, each loose tab.
    pub(crate) fn pieces_unpinned(&self) -> Vec<Vec<TabId>> {
        let mut pieces: Vec<(Option<GroupId>, Vec<TabId>)> = Vec::new();
        for tab in self.tabs.iter().filter(|it| !it.pinned) {
            match pieces.last_mut() {
                Some((group, piece)) if group.is_some() && *group == tab.group => {
                    piece.push(tab.id)
                }
                _ => pieces.push((tab.group, vec![tab.id])),
            }
        }
        pieces.into_iter().map(|it| it.1).collect()
    }

    /// The pinned tabs as they are, and the others in the order given.
    pub(crate) fn reorder(&mut self, order: impl Iterator<Item = TabId>) {
        let order: Vec<TabId> = order.collect();
        let place = |it: &Tab| order.iter().position(|id| *id == it.id);
        self.tabs.sort_by_key(|it| if it.pinned { None } else { place(it).or(Some(usize::MAX)) });
    }

    // What holds.

    /// Puts the tabs back in order: the pinned first, then each island's in
    /// one run where its first tab is. Done twice it changes nothing: the
    /// strip says where things are a moment late, and a drag must not swing
    /// back and forth.
    pub fn normalize(&mut self) {
        let known: BTreeSet<GroupId> = self.groups.iter().map(|it| it.id).collect();
        for tab in &mut self.tabs {
            // One whose island is gone is loose — never dropped: its shell
            // would run on with nothing to show it.
            tab.group = tab.group.filter(|it| !tab.pinned && known.contains(it));
        }
        let mut first: Vec<(GroupId, usize)> = Vec::new();
        for (index, tab) in self.tabs.iter().enumerate() {
            if let Some(group) = tab.group
                && !first.iter().any(|it| it.0 == group)
            {
                first.push((group, index));
            }
        }
        let run = |tab: &Tab, index: usize| {
            first.iter().find(|it| Some(it.0) == tab.group).map_or(index, |it| it.1)
        };
        let keys: Vec<(bool, usize, usize)> = (self.tabs.iter().enumerate())
            .map(|(index, tab)| (!tab.pinned, run(tab, index), index))
            .collect();
        if !keys.is_sorted() {
            let mut paired: Vec<_> = keys.into_iter().zip(std::mem::take(&mut self.tabs)).collect();
            paired.sort_by_key(|it| it.0);
            self.tabs = paired.into_iter().map(|it| it.1).collect();
        }
        self.prune();
    }

    /// The selection is on a tab the strip draws, while it draws any: focus
    /// on an island is left when the selected tab is outside it, else the
    /// nearest drawn tab is selected.
    pub(crate) fn keep_selection_drawn(&mut self) {
        if self.restoring {
            return;
        }
        let Some(selected) = self.selected() else {
            self.selected = self.tabs.first().map(|it| it.id);
            return;
        };
        let (id, group) = (selected.id, selected.group);
        if self.focused.is_some() && self.focused != group {
            self.focused = None;
        }
        let drawn = self.drawn();
        if drawn.is_empty() || drawn.contains(&id) {
            return;
        }
        let at = self.index(id);
        let right = drawn.iter().find(|it| self.index(**it) > at);
        self.selected = right.or(drawn.last()).copied();
    }
}
