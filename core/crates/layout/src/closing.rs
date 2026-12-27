//! Tabs that were closed: for a short grace they run on, out of the strip, and
//! come back as they were; after that a tab can only be opened again anew.

use std::time::{Duration, Instant};

use crate::groups::Group;
use crate::ids::TabId;
use crate::tabs::{Tab, Tabs};

/// How long a closed tab's programs run on.
pub const GRACE: Duration = Duration::from_secs(30);

/// A tab closed a moment ago, its programs running until its time is out.
#[derive(Clone, Debug)]
pub struct Closing {
    pub tab: Tab,
    /// By the clock of whoever closed it, which should stand still while the
    /// computer sleeps, as the programs do.
    pub until: Instant,
    /// The tab before it in the strip, to go back next to.
    after: Option<TabId>,
    /// Its island when it was the last tab in it: gone from the strip with
    /// it, and back with it.
    island: Option<Group>,
}

impl Tabs {
    /// The most closed tabs kept running: one more ends the oldest.
    pub const MOST_CLOSING: usize = 5;

    pub fn closing(&self) -> &[Closing] {
        &self.closing
    }

    /// Takes a tab out of the strip with nothing in it ended. Gives the one
    /// that has to end now to make room.
    pub fn withdraw(&mut self, id: TabId, until: Instant) -> Option<Tab> {
        let index = self.index(id)?;
        let after = index.checked_sub(1).map(|it| self.tabs[it].id);
        let island = self.group_of(id).filter(|it| self.in_group(it.id).count() == 1).cloned();
        let tab = self.remove(id)?;
        self.closing.push(Closing { tab, until, after, island });
        (self.closing.len() > Self::MOST_CLOSING).then(|| self.closing.remove(0).tab)
    }

    /// No longer running out its grace: it is to end.
    pub fn end_closing(&mut self, id: TabId) -> Option<Tab> {
        let index = self.closing.iter().position(|it| it.tab.id == id)?;
        Some(self.closing.remove(index).tab)
    }

    /// The same tab back where it was, its island too. That island gone or
    /// put away meanwhile, it comes back loose.
    pub fn bring_back(&mut self, id: TabId) -> bool {
        let Some(index) = self.closing.iter().position(|it| it.tab.id == id) else { return false };
        let Closing { mut tab, after, island, .. } = self.closing.remove(index);
        if let Some(island) = island.filter(|it| self.group(it.id).is_none()) {
            self.groups.push(Group { collapsed: false, stashed: None, ..island });
        }
        let open = |it: &Group| !it.is_stashed() && !it.is_collapsed();
        tab.group = tab.group.filter(|&it| self.group(it).is_some_and(open));
        let (group, first) = (tab.group, after.is_none());
        let anchor = after.filter(|&it| self.index(it).is_some());
        self.insert(tab, anchor.or(self.tabs.last().map(|it| it.id)), group);
        if first {
            let ids: Vec<TabId> = self.tabs.iter().map(|it| it.id).filter(|it| *it != id).collect();
            self.reorder(std::iter::once(id).chain(ids));
            self.normalize();
        }
        true
    }
}

/// "0:24": never "0:00" while it still runs.
pub fn grace_words(left: Duration) -> String {
    let seconds = left.as_secs() + u64::from(left.subsec_nanos() > 0);
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

/// What the question says of tabs that run something, after naming them.
/// `back`: how one is brought back.
pub fn close_words(busy: usize, grace: Duration, back: &str) -> String {
    let time = match grace.as_secs() {
        1 => "1 second".into(),
        seconds => format!("{seconds} seconds"),
    };
    if busy == 1 {
        return format!("It keeps running for {time}: {back} brings it back. Then it is ended.");
    }
    let (first, last) = if busy > Tabs::MOST_CLOSING {
        let most = Tabs::MOST_CLOSING;
        (format!("The last {most} keep running"), "Then they are ended; the others end now.")
    } else {
        ("They keep running".into(), "Then they are ended.")
    };
    format!("{first} for {time}: {back} brings them back. {last}")
}

/// What the question says of the tabs that the same verb would reach but for
/// the strip hiding them. `why`: where they are.
pub fn hidden_words(count: usize, busy: usize, why: &[String]) -> String {
    let (more, they) = match count {
        1 => ("a tab".into(), "It stays"),
        _ => (format!("{count} more tabs"), "They stay"),
    };
    let runs = match busy {
        0 => "",
        _ if busy == count => ", still running",
        _ => &format!(", {busy} still running"),
    };
    format!("The strip hides {more}: {}{runs}. {they} unless you close all.", why.join("; "))
}

/// What a window's close and quitting say of the tabs still in their grace:
/// they end with it.
pub fn ending_words(titles: &[&str]) -> String {
    let named: Vec<String> = titles.iter().take(3).map(|it| format!("“{it}”")).collect();
    match titles.len() {
        0 => String::new(),
        1 => format!("{}, closed a moment ago, still runs and ends too.", named[0]),
        count => {
            let more = if count > 3 { format!(" and {} more", count - 3) } else { String::new() };
            format!("{}{more}, closed a moment ago, still run and end too.", named.join(", "))
        }
    }
}

/// The tabs that ended, enough of each to open it again: newest last, the
/// oldest forgotten.
#[derive(Debug)]
pub struct Recent<T>(Vec<T>);

impl<T> Default for Recent<T> {
    fn default() -> Self {
        Self(Vec::new())
    }
}

impl<T> Recent<T> {
    pub const LIMIT: usize = 10;

    pub fn push(&mut self, closed: T) {
        self.0.push(closed);
        self.0.drain(..self.0.len().saturating_sub(Self::LIMIT));
    }

    /// What another window has closed, as if it were after this one's.
    pub fn extend(&mut self, other: Self) {
        other.0.into_iter().for_each(|it| self.push(it));
    }

    pub fn pop(&mut self) -> Option<T> {
        self.0.pop()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }
}
