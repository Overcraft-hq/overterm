//! How the page was looked at last, kept for the next window and the next start:
//! the section, the scope, what Checkouts is grouped by, and the lists' columns.
//! One checkout that was looked at alone isn't: it is this start's.

use gpui::{App, Context};
use overterm_disk::checkouts::Grouping;
use overterm_resource_list::Arranged;
use overterm_window::{forget_look, keep_look, look};
use serde::{Deserialize, Serialize};

use crate::page::{DiskPage, Scope};
use crate::rows::{Col, Section, columns};

const PAGE: &str = "disk";
const ARRANGED: &str = "arranged";

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Order {
    /// Its place in [`Section::ALL`].
    section: usize,
    /// Its place in [`Grouping::ALL`].
    grouping: usize,
    follows_tab: bool,
    shows_map: bool,
}

/// `None`: as the page comes by itself.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Looks {
    arranged: Option<Order>,
    lists: [Option<Arranged<Col>>; Section::ALL.len()],
}

fn name(section: Section) -> &'static str {
    match section {
        Section::Checkouts => "checkouts",
        Section::Tools => "tools",
        Section::Folders => "folders",
        Section::Volume => "volume",
        Section::Agents => "agents",
        Section::Grew => "grew",
    }
}

fn keep<T: Serialize + PartialEq>(name: &str, now: &Option<T>, before: &Option<T>, cx: &mut App) {
    match now {
        _ if now == before => {}
        Some(value) => keep_look(PAGE, name, value, cx),
        None => forget_look(PAGE, name, cx),
    }
}

impl DiskPage {
    /// As it is now, but for what is under the pointer's drag: that stays as it was.
    fn looks(&self) -> Looks {
        let grouping = Grouping::ALL.iter().position(|it| *it == self.grouping);
        let arranged = Order {
            section: self.section as usize,
            grouping: grouping.unwrap_or_default(),
            follows_tab: self.scope == Scope::Tab,
            shows_map: self.shows_map,
        };
        let list = |section: Section| {
            let at = section as usize;
            let Some(now) = self.parts[at].listing.arranged() else {
                return self.looks.lists[at].clone();
            };
            Some(now).filter(|it| columns(section).arranged().as_ref() != Some(it))
        };
        Looks {
            arranged: Some(arranged).filter(|it| *it != Order::default()),
            lists: Section::ALL.map(list),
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
    }

    pub(crate) fn recall(&mut self, cx: &App) {
        let order: Order = look(PAGE, ARRANGED, cx).unwrap_or_default();
        self.section = Section::ALL.get(order.section).copied().unwrap_or(self.section);
        self.grouping = Grouping::ALL.get(order.grouping).copied().unwrap_or(self.grouping);
        self.shows_map = order.shows_map;
        if order.follows_tab {
            self.scope = Scope::Tab;
        }
        for section in Section::ALL {
            if let Some(by) = look(PAGE, name(section), cx) {
                self.parts[section as usize].listing.arrange(by);
            }
        }
        self.looks = self.looks();
    }
}
