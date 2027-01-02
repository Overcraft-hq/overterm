//! The checkouts that the tabs are in, each asked about once by its folder and told again
//! whenever it is on another branch: nothing is read as one goes from tab to tab. Only the
//! tab in front says its branch in the strip: that is what you need while you are in it,
//! and beside every name it would crowd the names out.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use futures::StreamExt as _;
use futures::channel::mpsc::{self, UnboundedSender};
use gpui::{App, Context, Task};
use overterm_layout::{Tab, TabId};

use crate::panel::BranchNote;
use crate::workspace::Workspace;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    /// Its folder, as it is named above the one that was asked about.
    pub top: PathBuf,
    /// None while it is on none: at some commit, or in a rebase.
    pub branch: Option<String>,
    /// What the repository is called whose checkout it is: its first folder's name.
    pub repository: Option<String>,
}

/// Hears of a folder's checkout; None when it is in none.
pub type TellCheckout = UnboundedSender<Option<Checkout>>;

/// What is known of a folder that tabs are in.
pub(crate) struct Followed {
    /// None until something was told: that isn't known, and isn't no checkout.
    told: Option<Option<Checkout>>,
    /// Nobody tells of it any more, so it may be another by now.
    is_over: bool,
    _hearing: Task<()>,
}

pub(crate) type Follows = HashMap<PathBuf, Followed>;

impl Workspace {
    /// Follows the checkouts of all its tabs, a folder that several are in once.
    pub(crate) fn follow_checkouts(&mut self, cx: &mut Context<Self>) {
        let folders = |tabs: &overterm_layout::Tabs| -> HashSet<PathBuf> {
            tabs.iter().filter_map(|it| it.directory.clone()).collect()
        };
        let wanted = folders(&self.tabs);
        self.followed.retain(|folder, _| wanted.contains(folder));
        let tabs = &self.tabs;
        self.checkouts.retain(|tab, _| tabs.get(*tab).is_some());
        for folder in wanted {
            if !self.followed.contains_key(&folder) {
                self.follow(folder, cx);
            }
        }
        // One that came to a folder that is known already.
        let come = self.tabs.iter().filter_map(|tab| {
            let told = self.followed.get(tab.directory.as_ref()?)?.told.clone()?;
            Some((tab.id, told))
        });
        self.checkouts.extend(come.collect::<Vec<_>>());
    }

    fn follow(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let (tell, mut told) = mpsc::unbounded();
        let telling = self.host.tell_checkout(folder.clone(), tell, cx);
        let of = folder.clone();
        let hearing = cx.spawn(async move |this, cx| {
            let _telling = telling;
            while let Some(checkout) = told.next().await {
                let heard = this.update(cx, |this, cx| this.is_in(&of, checkout, cx));
                if heard.is_err() {
                    return;
                }
            }
            // Another one in its place would have ended this.
            let _ = this.update(cx, |this, _| {
                if let Some(followed) = this.followed.get_mut(&of) {
                    followed.is_over = true;
                }
            });
        });
        let followed = Followed { told: None, is_over: false, _hearing: hearing };
        self.followed.insert(folder, followed);
    }

    /// A command ended in a tab: `git init`, say, where there was no checkout
    /// to follow.
    pub(crate) fn may_have_made_a_checkout(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let folder = self.tabs.get(tab).and_then(|it| it.directory.clone());
        let Some(folder) = folder else { return };
        if self.followed.get(&folder).is_some_and(|it| it.is_over) {
            self.follow(folder, cx);
        }
    }

    fn is_in(&mut self, folder: &Path, checkout: Option<Checkout>, cx: &mut Context<Self>) {
        let is_there = |it: &&Tab| it.directory.as_deref() == Some(folder);
        let tabs: Vec<TabId> = self.tabs.iter().filter(is_there).map(|it| it.id).collect();
        let mut is_new = false;
        for tab in tabs {
            is_new |= self.checkouts.insert(tab, checkout.clone()).as_ref() != Some(&checkout);
        }
        if let Some(followed) = self.followed.get_mut(folder) {
            followed.told = Some(checkout);
        }
        if is_new {
            cx.notify();
        }
    }

    /// The branch a tab says: what was last heard, while it is asked anew too,
    /// but not outside of that checkout.
    pub fn branch(&self, tab: &Tab) -> Option<&str> {
        self.checkout(tab)?.branch.as_deref()
    }

    /// The checkout that the tab is in, once it is known.
    pub fn checkout(&self, tab: &Tab) -> Option<&Checkout> {
        let checkout = self.checkouts.get(&tab.id)?.as_ref()?;
        let is_in = tab.directory.as_ref().is_some_and(|it| it.starts_with(&checkout.top));
        is_in.then_some(checkout)
    }

    /// What a note is kept for: the repository and the branch of the tab in front.
    pub fn front_branch(&self) -> Option<(&str, &str)> {
        let on = self.checkout(self.tabs.selected()?)?;
        on.repository.as_deref().zip(on.branch.as_deref())
    }

    /// The note there is for a branch, whichever panel has it.
    pub fn branch_note(&self, repository: &str, branch: &str, cx: &App) -> Option<BranchNote> {
        self.panels.iter().find_map(|it| it.branch_note(repository, branch, cx))
    }

    /// Whether it is known which checkout the tab is in, or that it is in none.
    pub fn knows_checkout(&self, tab: &Tab) -> bool {
        let of = |it: &PathBuf| self.followed.get(it).is_some_and(|it| it.told.is_some());
        self.checkout(tab).is_some() || tab.directory.as_ref().is_some_and(of)
    }
}
