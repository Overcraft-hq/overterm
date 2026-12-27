//! A tab, or an island with all its tabs, from one window to another. Nothing
//! is closed: what runs in them runs on, and they keep what is said of them.

use crate::closing::Closing;
use crate::groups::Group;
use crate::ids::{GroupId, TabId};
use crate::tabs::{Tab, Tabs};

/// What goes to another window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Goes {
    Tab(TabId),
    Group(GroupId),
}

/// It, on its way.
#[derive(Debug, Default)]
pub struct Moving {
    tabs: Vec<Tab>,
    group: Option<Group>,
    /// Those closed a moment ago in a window that went with its last tab: they
    /// run on, and come back in the other.
    closing: Vec<Closing>,
}

impl Moving {
    /// All that goes, the closed ones too.
    pub fn tabs(&self) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().chain(self.closing.iter().map(|it| &it.tab))
    }

    pub fn is_empty(&self) -> bool {
        self.tabs.is_empty()
    }
}

impl Tabs {
    /// The tabs it is about, none for one that isn't here. An island on the
    /// shelf goes nowhere: it is brought back first.
    pub fn going(&self, goes: Goes) -> Vec<TabId> {
        match goes {
            Goes::Tab(id) => self.get(id).map(|it| it.id).into_iter().collect(),
            Goes::Group(id) if self.group(id).is_some_and(Group::is_stashed) => Vec::new(),
            Goes::Group(id) => self.in_group(id).map(|it| it.id).collect(),
        }
    }

    /// Whether it can have a window of its own: with all there is in this one,
    /// one window would only stand in another's place.
    pub fn can_have_its_own(&self, goes: Goes) -> bool {
        (1..self.len()).contains(&self.going(goes).len())
    }

    /// Takes it out of here. The closed ones go along when nothing stays.
    pub fn leave_with(&mut self, goes: Goes) -> Moving {
        let ids = self.going(goes);
        let group = match goes {
            Goes::Group(id) if !ids.is_empty() => self.group(id).cloned(),
            _ => None,
        };
        let mut tabs: Vec<Tab> = ids.into_iter().filter_map(|it| self.remove(it)).collect();
        if group.is_none() {
            tabs.iter_mut().for_each(|it| it.group = None);
        }
        let closing = match self.is_empty() {
            true => std::mem::take(&mut self.closing),
            false => Vec::new(),
        };
        Moving { tabs, group, closing }
    }

    /// Puts it at the end of the strip, the island open and in it, the last of
    /// the tabs selected. Gives the closed ones there is no room for: they end
    /// now.
    pub fn arrive(&mut self, moving: Moving) -> Vec<Tab> {
        let Moving { tabs, group, closing } = moving;
        let joins = group.as_ref().map(|it| it.id);
        let before = std::mem::replace(&mut self.restoring, true);
        self.groups.extend(group.map(|it| Group { collapsed: false, stashed: None, ..it }));
        for tab in tabs {
            let last = self.tabs.last().map(|it| it.id);
            self.insert(tab, last, joins);
        }
        self.restoring = before;
        self.normalize();
        if let Some(id) = self.selected {
            self.show(id);
        }
        self.closing.extend(closing);
        self.closing.sort_by_key(|it| it.until);
        let over = self.closing.len().saturating_sub(Self::MOST_CLOSING);
        self.closing.drain(..over).map(|it| it.tab).collect()
    }
}
