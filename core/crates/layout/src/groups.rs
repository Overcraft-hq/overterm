//! Islands of tabs, over the one ordered list.
//!
//! An island owns nothing: its tabs stay in the list, in one run, each with
//! the island's id. Whatever walks the tabs needn't know that there are any,
//! and the strip reads them straight off the order.

use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::activity::{Activity, Mark};
use crate::color::TabColor;
use crate::ids::{GroupId, TabId};
use crate::placement::{Opening, Placement, placement};
use crate::tabs::{Tab, Tabs};

/// A named island: a repository, a task, a machine — whatever several
/// terminals are kept open for at once.
#[derive(Clone, Debug)]
pub struct Group {
    pub id: GroupId,
    pub name: String,
    pub color: TabColor,
    pub(crate) collapsed: bool,
    pub(crate) stashed: Option<SystemTime>,
    /// Opening this folder, or one under it, opens its tab here. None binds
    /// nothing, and New Tab never reads it.
    pub folder: Option<PathBuf>,
    /// Whether a tab opened from one of its tabs joins it. None: nobody has
    /// said, since it was never the whole strip.
    pub takes_new_tabs: Option<bool>,
    /// Whether its tabs are opened again when the app starts.
    pub restores: bool,
}

impl Group {
    pub fn new(name: impl Into<String>, color: TabColor) -> Self {
        Self {
            id: GroupId::new(),
            name: name.into(),
            color,
            collapsed: false,
            stashed: None,
            folder: None,
            takes_new_tabs: None,
            restores: true,
        }
    }

    /// Drawn as its chip alone; its tabs run on.
    pub fn is_collapsed(&self) -> bool {
        self.collapsed
    }

    /// Out of the strip entirely, its programs untouched.
    pub fn is_stashed(&self) -> bool {
        self.stashed.is_some()
    }

    pub fn stashed_at(&self) -> Option<SystemTime> {
        self.stashed
    }

    /// For a session coming back, before it has tabs.
    pub fn restored(mut self, collapsed: bool, stashed: Option<SystemTime>) -> Self {
        self.collapsed = collapsed;
        self.stashed = stashed;
        self
    }

    /// What a new one is called: its folder's name, else "Group".
    pub fn name_for(folder: Option<&Path>) -> String {
        let name = folder.and_then(Path::file_name);
        name.map_or_else(|| "Group".into(), |it| it.to_string_lossy().into())
    }

    /// "2 h ago": coarse on purpose.
    pub fn stashed_ago(then: SystemTime, now: SystemTime) -> String {
        let seconds = now.duration_since(then).unwrap_or_default().as_secs();
        match seconds {
            0..60 => "just now".into(),
            60..3600 => format!("{} m ago", seconds / 60),
            3600..86_400 => format!("{} h ago", seconds / 3600),
            86_400..172_800 => "yesterday".into(),
            _ => format!("{} days ago", seconds / 86_400),
        }
    }
}

/// The strip read in order: islands, and the tabs between them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Piece {
    Loose(TabId),
    Group(GroupId, Vec<TabId>),
}

impl Tabs {
    // Reading.

    pub fn groups(&self) -> &[Group] {
        &self.groups
    }

    pub fn group(&self, id: GroupId) -> Option<&Group> {
        self.groups.iter().find(|it| it.id == id)
    }

    /// For its name, its colour and what it was told about new tabs.
    pub fn group_mut(&mut self, id: GroupId) -> Option<&mut Group> {
        self.groups.iter_mut().find(|it| it.id == id)
    }

    pub fn group_of(&self, tab: TabId) -> Option<&Group> {
        self.group(self.get(tab)?.group?)
    }

    pub fn in_group(&self, id: GroupId) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().filter(move |it| it.group == Some(id))
    }

    fn first_in(&self, id: GroupId) -> Option<TabId> {
        self.in_group(id).next().map(|it| it.id)
    }

    /// Without what is stashed: islands and the loose tabs between them.
    pub fn strip(&self) -> Vec<Piece> {
        let mut pieces: Vec<Piece> = Vec::new();
        for tab in &self.tabs {
            match (tab.group, pieces.last_mut()) {
                (Some(group), Some(Piece::Group(last, run))) if *last == group => run.push(tab.id),
                (Some(group), _) => pieces.push(Piece::Group(group, vec![tab.id])),
                (None, _) => pieces.push(Piece::Loose(tab.id)),
            }
        }
        pieces.retain(|piece| match piece {
            Piece::Loose(_) => true,
            Piece::Group(id, _) => self.group(*id).is_some_and(|it| !it.is_stashed()),
        });
        pieces
    }

    /// What the strip draws: focus narrows it to one island.
    pub fn focused_strip(&self) -> Vec<Piece> {
        let mut pieces = self.strip();
        if let Some(focused) = self.focused {
            pieces.retain(|it| matches!(it, Piece::Group(id, _) if *id == focused));
        }
        pieces
    }

    /// The tabs the strip draws, in order: none of a stashed island, none of
    /// a collapsed one, and only its own while an island is focused. What
    /// moves between tabs or acts on "the others" goes by these: the keyboard
    /// never lands on a tab nobody sees.
    pub fn drawn(&self) -> Vec<TabId> {
        let mut drawn = Vec::with_capacity(self.tabs.len());
        for piece in self.focused_strip() {
            match piece {
                Piece::Loose(tab) => drawn.push(tab),
                Piece::Group(id, run) if self.group(id).is_some_and(|it| !it.collapsed) => {
                    drawn.extend(run);
                }
                Piece::Group(..) => {}
            }
        }
        drawn
    }

    pub fn is_drawn(&self, id: TabId) -> bool {
        self.drawn().contains(&id)
    }

    /// Why some tabs aren't in the strip, for a question about them:
    /// `“shop-api” (stashed)`, `“web” (collapsed)`, `“docs”, 2 loose tabs
    /// (outside the focused “api”)`. Nothing of those that are.
    pub fn why_hidden(&self, tabs: &[TabId]) -> Vec<String> {
        let drawn = self.drawn();
        let hidden = self.tabs.iter().filter(|it| tabs.contains(&it.id) && !drawn.contains(&it.id));
        let (mut said, mut outside, mut loose) = (Vec::new(), Vec::new(), 0);
        let mut seen = Vec::new();
        let focused = self.focused_group();
        for tab in hidden {
            let Some(group) = self.group_of(tab.id) else {
                loose += 1;
                continue;
            };
            if seen.contains(&group.id) {
                continue;
            }
            seen.push(group.id);
            if group.is_stashed() {
                said.push(format!("“{}” (stashed)", group.name));
            } else if focused.is_some_and(|it| it.id != group.id) {
                outside.push(format!("“{}”", group.name));
            } else {
                said.push(format!("“{}” (collapsed)", group.name));
            }
        }
        match loose {
            0 => {}
            1 => outside.push("a loose tab".into()),
            count => outside.push(format!("{count} loose tabs")),
        }
        if let Some(focused) = focused.filter(|_| !outside.is_empty()) {
            said.push(format!("{} (outside the focused “{}”)", outside.join(", "), focused.name));
        }
        said
    }

    /// The island a tab opened in `directory` should join: the one bound to
    /// that folder or to one above it, the nearest of them.
    pub fn group_for(&self, directory: Option<&Path>) -> Option<GroupId> {
        let directory = directory?;
        let bound = |it: &&Group| {
            !it.is_stashed() && it.folder.as_ref().is_some_and(|it| directory.starts_with(it))
        };
        let depth = |it: &&Group| it.folder.as_ref().map(|it| it.components().count());
        self.groups.iter().filter(bound).max_by_key(depth).map(|it| it.id)
    }

    /// Where a tab opened from `anchor`, in `directory`, belongs.
    pub fn placement(
        &self,
        opening: Opening,
        anchor: Option<TabId>,
        directory: Option<&Path>,
    ) -> Placement {
        let anchor = anchor.and_then(|it| self.get(it)?.group);
        let shown =
            |it: &&Tab| !it.group.and_then(|it| self.group(it)).is_some_and(|it| it.is_stashed());
        placement(
            opening,
            anchor,
            self.focused,
            self.group_for(directory),
            anchor.and_then(|it| self.group(it)?.takes_new_tabs),
            // A pinned tab counts: it is always in the strip and never in an
            // island, so it is somewhere for a loose tab to belong.
            self.tabs.iter().filter(shown).any(|it| it.group != anchor),
        )
    }

    // Making and unmaking.

    /// Puts tabs in a new island, in the order the strip has them, where the
    /// first of them is now. It is named by the folder they share, but not
    /// bound to it: that is a decision, and offered as one.
    pub fn add_to_new_group(
        &mut self,
        members: &[TabId],
        name: Option<String>,
        folder: Option<&Path>,
    ) -> Option<GroupId> {
        self.tabs.iter().find(|it| members.contains(&it.id))?;
        let used: Vec<TabColor> = self.groups.iter().map(|it| it.color).collect();
        let name = name.unwrap_or_else(|| Group::name_for(folder));
        let group = Group::new(name, TabColor::after(&used));
        let id = group.id;
        self.groups.push(group);
        self.add_to_group(members, id);
        Some(id)
    }

    /// Moves tabs into an island, at its end, unpinned.
    pub fn add_to_group(&mut self, members: &[TabId], id: GroupId) {
        if self.group(id).is_none() {
            return;
        }
        let joins = |it: &Tab| members.contains(&it.id) && it.group != Some(id);
        let Some(first) = self.tabs.iter().position(joins) else { return };
        let (mut joining, mut rest): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(&mut self.tabs).into_iter().partition(joins);
        for tab in &mut joining {
            tab.group = Some(id);
            tab.pinned = false;
        }
        // After its last tab; a new one appears where its first member was.
        let last = rest.iter().rposition(|it| it.group == Some(id));
        let at = last.map_or(first.min(rest.len()), |it| it + 1);
        rest.splice(at..at, joining);
        self.tabs = rest;
        self.normalize();
        self.keep_selection_drawn();
    }

    /// Out of their island, next to it.
    pub fn remove_from_group(&mut self, members: &[TabId]) {
        for tab in self.tabs.iter_mut().filter(|it| members.contains(&it.id)) {
            tab.group = None;
        }
        self.normalize();
        self.keep_selection_drawn();
    }

    /// The island goes, and its tabs stay where they are.
    pub fn ungroup(&mut self, id: GroupId) {
        self.groups.retain(|it| it.id != id);
        self.normalize();
        self.keep_selection_drawn();
    }

    /// An island with no tab left is none — but not while a session comes
    /// back: the first tab of the first island took the others with it.
    pub(crate) fn prune(&mut self) {
        if !self.restoring {
            let tabs = &self.tabs;
            self.groups.retain(|group| tabs.iter().any(|it| it.group == Some(group.id)));
        }
        self.focused = self.focused.filter(|&it| self.group(it).is_some());
    }

    /// Between these two an island may have no tabs.
    pub fn restore(&mut self, groups: Vec<Group>, tabs: impl FnOnce(&mut Self)) {
        self.restoring = true;
        self.groups.extend(groups);
        tabs(self);
        self.restoring = false;
        self.normalize();
        self.keep_selection_drawn();
    }

    // Moving, collapsing, stashing, focusing.

    /// Moves a whole island to where another is.
    pub fn move_group(&mut self, id: GroupId, before: GroupId) {
        if id == before {
            return;
        }
        let (moving, mut rest): (Vec<Tab>, Vec<Tab>) =
            std::mem::take(&mut self.tabs).into_iter().partition(|it| it.group == Some(id));
        let at = rest.iter().position(|it| it.group == Some(before)).unwrap_or(rest.len());
        rest.splice(at..at, moving);
        self.tabs = rest;
        self.normalize();
    }

    /// The selection moves out of an island that is collapsed: a selected tab
    /// nobody sees would take the keys.
    pub fn set_collapsed(&mut self, id: GroupId, collapsed: bool) {
        let Some(group) = self.group_mut(id).filter(|it| it.collapsed != collapsed) else { return };
        group.collapsed = collapsed;
        if collapsed {
            self.leave(id);
        }
        self.keep_selection_drawn();
    }

    /// Out of the strip; its programs carry on.
    pub fn stash(&mut self, id: GroupId, now: SystemTime) {
        let Some(group) = self.group_mut(id).filter(|it| !it.is_stashed()) else { return };
        group.stashed = Some(now);
        self.leave(id);
    }

    /// Back in the strip, its first tab selected.
    pub fn unstash(&mut self, id: GroupId) {
        let Some(group) = self.group_mut(id).filter(|it| it.is_stashed()) else { return };
        group.stashed = None;
        if let Some(first) = self.first_in(id) {
            self.reveal(first);
        }
    }

    /// The selection out of an island that isn't drawn any more: to the first
    /// tab outside it, and focus with it.
    fn leave(&mut self, id: GroupId) {
        self.focused = self.focused.filter(|it| *it != id);
        if self.selected().is_some_and(|it| it.group == Some(id))
            && let Some(first) = self.drawn().first().copied()
        {
            self.select(first);
        }
    }

    pub fn stashed(&self) -> impl Iterator<Item = &Group> {
        self.groups.iter().filter(|it| it.is_stashed())
    }

    /// "4 tabs · 1 waiting · 1 working".
    pub fn group_words(&self, id: GroupId) -> String {
        let tabs: Vec<&Activity> = self.in_group(id).map(|it| &it.activity).collect();
        let count = |of: &dyn Fn(&Activity) -> bool| tabs.iter().filter(|it| of(it)).count();
        let said = [
            (count(&|it| it.mark() == Mark::Waiting), "waiting"),
            (count(&Activity::is_working), "working"),
            (count(&|it| it.mark() == Mark::Failed), "failed"),
        ];
        let mut parts =
            vec![format!("{} tab{}", tabs.len(), if tabs.len() == 1 { "" } else { "s" })];
        parts.extend(
            said.iter().filter(|it| it.0 > 0).map(|(count, word)| format!("{count} {word}")),
        );
        if parts.len() == 1 && !tabs.is_empty() {
            parts.push("all idle".into());
        }
        parts.join(" · ")
    }

    /// Whether a tab's news waits until focus is left: it is outside the
    /// focused island, and doesn't wait for you. What does always comes
    /// through — a question costs more by standing than by interrupting.
    pub fn is_held(&self, tab: &Tab) -> bool {
        self.focused.is_some_and(|it| tab.group != Some(it))
            && matches!(tab.activity.mark(), Mark::Failed | Mark::Done)
    }

    pub fn focused_group(&self) -> Option<&Group> {
        self.group(self.focused?)
    }

    /// Only this island in the strip, the rest out of the way without being
    /// stashed; None shows everything again. The selection moves into it.
    pub fn set_focused(&mut self, id: Option<GroupId>) {
        if self.focused == id || id.is_some_and(|it| self.group(it).is_none()) {
            return;
        }
        self.focused = id;
        let Some(id) = id else { return self.keep_selection_drawn() };
        if let Some(group) = self.group_mut(id) {
            group.stashed = None;
            group.collapsed = false;
        }
        if self.selected().is_none_or(|it| it.group != Some(id))
            && let Some(first) = self.first_in(id)
        {
            self.select(first);
        }
    }

    // Moving between the drawn tabs.

    /// The `index`th drawn tab, counted from 0; past them, the last.
    pub fn select_drawn(&mut self, index: usize) {
        let drawn = self.drawn();
        if let Some(&id) = drawn.get(index).or(drawn.last()) {
            self.select(id);
        }
    }

    /// The next or the one before among the drawn tabs, around the ends.
    pub fn select_adjacent(&mut self, by: isize) {
        let drawn = self.drawn();
        let here = drawn.iter().position(|it| Some(*it) == self.selected);
        let next = match here {
            Some(here) => (here as isize + by).rem_euclid(drawn.len() as isize) as usize,
            None if by < 0 => drawn.len().saturating_sub(1),
            None => 0,
        };
        if let Some(&id) = drawn.get(next) {
            self.select(id);
        }
    }

    /// Whether another tab can be gone to: the ones drawn are more than one,
    /// or the one drawn isn't selected.
    pub fn can_step(&self) -> bool {
        let drawn = self.drawn();
        drawn.len() > 1 || drawn.first().is_some_and(|it| Some(*it) != self.selected)
    }

    /// Brings a tab into the strip and selects it: its island back from the
    /// shelf and open, and focus left when it is elsewhere.
    pub fn reveal(&mut self, id: TabId) -> bool {
        self.show(id);
        self.select(id)
    }

    pub(crate) fn show(&mut self, id: TabId) {
        let Some(group) = self.get(id).map(|it| it.group) else { return };
        if let Some(group) = group.and_then(|it| self.group_mut(it)) {
            group.stashed = None;
            group.collapsed = false;
        }
        if self.focused.is_some() && self.focused != group {
            self.focused = None;
        }
    }

    /// Why each of `tabs` isn't in the strip, by island, for a question about
    /// them: `“shop-api” (stashed)`, `“web” (collapsed)`, `“docs”, 2 loose
    /// tabs (outside the focused “api”)`. Empty when all of them are drawn.
    pub fn hidden_summary(&self, tabs: &[TabId]) -> Vec<String> {
        let drawn = self.drawn();
        let mut said = Vec::new();
        let mut outside = Vec::new();
        let mut loose = 0;
        let mut seen = Vec::new();
        for tab in self.tabs.iter().filter(|it| tabs.contains(&it.id) && !drawn.contains(&it.id)) {
            let Some(group) = tab.group.and_then(|it| self.group(it)) else {
                loose += 1;
                continue;
            };
            if seen.contains(&group.id) {
                continue;
            }
            seen.push(group.id);
            if group.is_stashed() {
                said.push(format!("“{}” (stashed)", group.name));
            } else if self.focused.is_some_and(|it| it != group.id) {
                outside.push(format!("“{}”", group.name));
            } else {
                said.push(format!("“{}” (collapsed)", group.name));
            }
        }
        match loose {
            0 => {}
            1 => outside.push("a loose tab".into()),
            _ => outside.push(format!("{loose} loose tabs")),
        }
        if let (false, Some(focused)) = (outside.is_empty(), self.focused_group()) {
            said.push(format!("{} (outside the focused “{}”)", outside.join(", "), focused.name));
        }
        said
    }
}
