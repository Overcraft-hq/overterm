//! A window as it is kept for the next time, and opened from that. Where it is
//! kept, and when, is the app's to know.

use std::path::Path;
use std::time::SystemTime;

use gpui::{App, Context, Entity, Window};
use overterm_layout::{GroupId, PaneId, SavedPane, SavedTab, Session, Tab, TabId, trimmed};
use overterm_terminal::TerminalPane;

use crate::pane::{Content, Pane};
use crate::workspace::Workspace;

/// How many of a pane's lines come back with it, where nobody says.
pub const LINES: usize = 2000;

const REOPENED: &str = "reopened: the text only, nothing that ran in it came back";

/// What a pane printed the last time, and the line that is said under it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recalled {
    pub text: String,
    pub note: String,
}

/// A tab that ended, as much of it as opens it again. Its panes' texts are
/// themselves where a session has the names of files.
#[derive(Debug)]
pub(crate) struct Closed {
    pub tab: SavedTab,
    /// The one before it in the strip.
    pub after: Option<TabId>,
    pub group: Option<GroupId>,
}

impl Workspace {
    /// The window as it is now. `scrollback` has the name of the file a pane's
    /// text is in, where it is in one.
    pub fn session(&self, scrollback: impl Fn(PaneId) -> Option<String>, cx: &App) -> Session {
        let tabs = Session::of(&self.tabs, |id| self.saved(id, scrollback(id), cx));
        Session { window: self.place().cloned(), ..tabs }
    }

    fn saved(&self, id: PaneId, scrollback: Option<String>, cx: &App) -> SavedPane {
        let Some(pane) = self.panes.get(&id) else { return SavedPane::default() };
        SavedPane {
            directory: pane.directory.clone(),
            file: pane.item().map(|it| it.file(cx)),
            place: pane.item().and_then(|it| it.place(cx)),
            scrollback,
            name: pane.name.clone(),
        }
    }

    /// The terminals whose text is kept.
    pub fn shells(&self) -> impl Iterator<Item = (PaneId, &Entity<TerminalPane>)> {
        let shells = self.panes.iter().filter(|(_, pane)| pane.keeps_text());
        let shells = shells.filter(|(id, _)| self.tabs.of_pane(**id).is_some());
        shells.filter_map(|(id, pane)| Some((*id, pane.terminal()?)))
    }

    /// A tab that goes, with what its shells printed.
    pub(crate) fn closed(&self, tab: &Tab, after: Option<TabId>, cx: &App) -> Closed {
        let lines = self.host.wishes(cx).lines;
        let text = |id: PaneId| {
            let pane = self.panes.get(&id).filter(|it| it.keeps_text())?;
            let text = pane.terminal()?.read(cx).printed(lines)()?;
            Some(trimmed(&text, lines)).filter(|it| !it.is_empty())
        };
        let saved = SavedTab::of(tab, &|id| self.saved(id, text(id), cx));
        Closed { tab: saved, after, group: tab.group() }
    }

    /// Opens a session's tabs, in a window that has none yet. `recalled` has
    /// what a pane printed, by the name the session has for it.
    pub fn restore(
        &mut self,
        session: &Session,
        mut recalled: impl FnMut(PaneId, &str, &mut App) -> Option<Recalled>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The system may be a moment in having it there.
        self.place = session.window.clone().or(self.place.take());
        let mut tabs = std::mem::take(&mut self.tabs);
        let made = |pane: SavedPane| self.open_pane(pane, &mut recalled, window, cx);
        session.open(&mut tabs, made, SystemTime::now());
        self.tabs = tabs;
        let focused: Vec<PaneId> = self.tabs.iter().map(|it| it.focused).collect();
        for pane in focused {
            self.retitle(pane, window, cx);
        }
        self.settle(window, cx);
    }

    /// The last closed tab, with other panes. Not yet in the strip.
    pub(crate) fn opened(
        &mut self,
        closed: &SavedTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Tab {
        let mut recalled = |_, text: &str, _: &mut App| {
            Some(Recalled { text: text.to_owned(), note: REOPENED.to_owned() })
        };
        closed.open(|pane| self.open_pane(pane, &mut recalled, window, cx))
    }

    /// A pane again: its file, or a terminal in its folder, under what was
    /// printed in it.
    fn open_pane(
        &mut self,
        saved: SavedPane,
        recalled: &mut impl FnMut(PaneId, &str, &mut App) -> Option<Recalled>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PaneId {
        // A file is open once: two texts of it would write over each other.
        let file = saved.file.filter(|it| self.pane_with(it, cx).is_none());
        let id = match file {
            Some(file) => {
                let item = self.host.clone().file(&file, window, cx);
                if let Some(place) = saved.place {
                    item.go_back_to(place, window, cx);
                }
                let folder = file.parent().map(Path::to_owned);
                self.add_pane(Content::Item(item), folder, window, cx)
            }
            None => self.new_pane(saved.directory, window, cx),
        };
        let recalled = saved.scrollback.and_then(|it| recalled(id, &it, cx));
        let terminal = self.panes.get(&id).and_then(Pane::terminal).cloned();
        if let (Some(Recalled { text, note }), Some(terminal)) = (recalled, terminal) {
            terminal.update(cx, |it, cx| it.recall(text, &note, window, cx));
        }
        if let Some(pane) = self.panes.get_mut(&id) {
            pane.name = saved.name;
        }
        id
    }
}
