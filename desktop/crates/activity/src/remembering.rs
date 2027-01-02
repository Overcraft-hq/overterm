//! How the page was looked at last, kept for the next window and the next start:
//! the section, what the lists are arranged by, their columns and the detail's
//! width. A tab and a checkout are this start's: of the scopes only "All tabs" is
//! kept.

use gpui::{App, Context};
use overterm_activity::list::{Grouping, Scope};
use overterm_activity::page::Section;
use overterm_resource_list::Arranged;
use overterm_window::{forget_look, keep_look, look};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::page::ActivityPage;
use crate::rows::{Col, columns};

const PAGE: &str = "activity";
const ARRANGED: &str = "arranged";
const DETAIL: &str = "detail";

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Order {
    /// Its place in [`Section::ALL`].
    section: usize,
    grouping: Grouping,
    is_tree: bool,
    folds_ended: bool,
    /// Of each section.
    all_tabs: [bool; 3],
}

impl Default for Order {
    fn default() -> Self {
        Self {
            section: 0,
            grouping: Grouping::default(),
            is_tree: true,
            folds_ended: false,
            all_tabs: [false; 3],
        }
    }
}

/// `None`: as the page comes by itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Looks {
    arranged: Option<Order>,
    lists: [Option<Arranged<Col>>; 3],
    detail: Option<f32>,
}

fn name(section: Section) -> &'static str {
    match section {
        Section::Processes => "processes",
        Section::LeftBehind => "leftBehind",
        Section::Listening => "listening",
    }
}

fn keep<T: Serialize + PartialEq>(name: &str, now: &Option<T>, before: &Option<T>, cx: &mut App) {
    match now {
        _ if now == before => {}
        Some(value) => keep_look(PAGE, name, value, cx),
        None => forget_look(PAGE, name, cx),
    }
}

fn kept<T: DeserializeOwned>(name: &str, cx: &App) -> Option<T> {
    look(PAGE, name, cx)
}

impl ActivityPage {
    /// As it is now, but for what is under the pointer's drag: that stays as it was.
    fn looks(&self) -> Looks {
        let arranged = Order {
            section: self.section as usize,
            grouping: self.grouping,
            is_tree: self.is_tree,
            folds_ended: self.folds_ended,
            all_tabs: [0, 1, 2].map(|at| self.parts[at].scope == Scope::AllTabs),
        };
        let list = |at: usize| {
            let Some(now) = self.parts[at].listing.arranged() else {
                return self.looks.lists[at].clone();
            };
            let own = columns(Section::ALL[at]).arranged();
            Some(now).filter(|it| own.as_ref() != Some(it))
        };
        Looks {
            arranged: Some(arranged).filter(|it| *it != Order::default()),
            lists: [0, 1, 2].map(list),
            detail: if self.detail.is_dragged() { self.looks.detail } else { self.detail.wanted },
        }
    }

    /// After whatever changed on the page; mostly it is as it was.
    pub(crate) fn remember(&mut self, cx: &mut Context<Self>) {
        let now = self.looks();
        if now == self.looks {
            return;
        }
        let before = std::mem::replace(&mut self.looks, now.clone());
        keep(ARRANGED, &now.arranged, &before.arranged, cx);
        for section in Section::ALL {
            let at = section as usize;
            keep(name(section), &now.lists[at], &before.lists[at], cx);
        }
        keep(DETAIL, &now.detail, &before.detail, cx);
    }

    pub(crate) fn recall(&mut self, cx: &App) {
        let Order { section, grouping, is_tree, folds_ended, all_tabs } =
            kept(ARRANGED, cx).unwrap_or_default();
        self.section = Section::ALL.get(section).copied().unwrap_or(self.section);
        (self.grouping, self.is_tree, self.folds_ended) = (grouping, is_tree, folds_ended);
        for (at, part) in self.parts.iter_mut().enumerate() {
            if all_tabs[at] {
                part.scope = Scope::AllTabs;
            }
            if let Some(by) = kept(name(Section::ALL[at]), cx) {
                part.listing.arrange(by);
            }
        }
        self.detail.wanted = kept(DETAIL, cx).filter(|it: &f32| it.is_finite());
        self.looks = self.looks();
    }
}
