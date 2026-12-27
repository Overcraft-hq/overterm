//! The checkout the tab in front is in, for the branch it says. Only that tab's
//! is asked for: a branch is what you need while you are in it, and beside
//! every name it would crowd the names out.

use std::path::PathBuf;

use futures::StreamExt as _;
use futures::channel::mpsc::{self, UnboundedSender};
use gpui::{Context, Task};
use overterm_layout::{Tab, TabId};

use crate::workspace::Workspace;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    /// Its folder, as it is named above the one that was asked about.
    pub top: PathBuf,
    /// None while it is on none: at some commit, or in a rebase.
    pub branch: Option<String>,
}

/// Hears of a folder's checkout; None when it is in none.
pub type TellCheckout = UnboundedSender<Option<Checkout>>;

/// The folder whose checkout is followed.
pub(crate) struct Followed {
    tab: TabId,
    directory: PathBuf,
    /// Nobody tells of it any more, so it may be another by now.
    is_over: bool,
    _hearing: Task<()>,
}

impl Workspace {
    /// Follows the checkout of the tab in front, and no other's.
    pub(crate) fn follow_checkout(&mut self, cx: &mut Context<Self>) {
        // A pinned one is an icon: it says no branch.
        let front = self.tabs.selected().filter(|it| !it.is_pinned());
        let wanted = front.and_then(|it| Some((it.id, it.directory.clone()?)));
        let is_it = |it: &Followed| {
            wanted
                .as_ref()
                .is_some_and(|(tab, directory)| it.tab == *tab && it.directory == *directory)
        };
        if self.followed.as_ref().is_some_and(is_it) {
            return;
        }
        let tabs = &self.tabs;
        self.checkouts.retain(|tab, _| tabs.get(*tab).is_some());
        self.followed = wanted.map(|(tab, directory)| {
            let (tell, mut told) = mpsc::unbounded();
            let telling = self.host.tell_checkout(directory.clone(), tell, cx);
            let hearing = cx.spawn(async move |this, cx| {
                let _telling = telling;
                while let Some(checkout) = told.next().await {
                    let heard = this.update(cx, |this, cx| this.is_in(tab, checkout, cx));
                    if heard.is_err() {
                        return;
                    }
                }
                // Another one in its place would have ended this.
                let _ = this.update(cx, |this, _| {
                    if let Some(followed) = &mut this.followed {
                        followed.is_over = true;
                    }
                });
            });
            Followed { tab, directory, is_over: false, _hearing: hearing }
        });
    }

    /// A command ended in a tab: `git init`, say, where there was no checkout
    /// to follow.
    pub(crate) fn may_have_made_a_checkout(&mut self, tab: TabId, cx: &mut Context<Self>) {
        if self.followed.as_ref().is_some_and(|it| it.tab == tab && it.is_over) {
            self.followed = None;
            self.follow_checkout(cx);
        }
    }

    fn is_in(&mut self, tab: TabId, checkout: Option<Checkout>, cx: &mut Context<Self>) {
        let before = match checkout.clone() {
            Some(checkout) => self.checkouts.insert(tab, checkout),
            None => self.checkouts.remove(&tab),
        };
        if before != checkout {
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
        let checkout = self.checkouts.get(&tab.id)?;
        let is_in = tab.directory.as_ref().is_some_and(|it| it.starts_with(&checkout.top));
        is_in.then_some(checkout)
    }
}
