//! A window as it is kept for the next time, and opened from that. Where it is
//! kept, and when, is the app's to know.

use std::path::Path;
use std::time::{Instant, SystemTime};

use gpui::{App, Context, Entity, Window};
use overterm_layout::{
    GroupId, PaneId, SavedAgent, SavedPane, SavedTab, Session, Tab, TabColor, TabId, trimmed,
};
use overterm_terminal::TerminalPane;
use serde_json::Value;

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

/// What the last time left besides the tabs.
pub trait Left {
    /// What a pane printed, by the name that the session has for it.
    fn recalled(&mut self, pane: PaneId, name: &str, cx: &mut App) -> Option<Recalled>;

    /// An agent ran in this pane: it goes on, if it does.
    fn goes_on(&mut self, _: &Entity<TerminalPane>, _: &SavedAgent, _: &mut App) {}

    /// Prompts waited for the agent in this pane. `is_its_agents`: that one goes on there.
    fn waits(&mut self, _: &Entity<TerminalPane>, _: Value, _is_its_agents: bool, _: &mut App) {}
}

impl<F: FnMut(PaneId, &str, &mut App) -> Option<Recalled>> Left for F {
    fn recalled(&mut self, pane: PaneId, name: &str, cx: &mut App) -> Option<Recalled> {
        self(pane, name, cx)
    }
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
    /// text is in, where it is in one, `agent` what is known of the agent in it, and
    /// `prompts` what waits for that one.
    pub fn session(
        &self,
        scrollback: impl Fn(PaneId) -> Option<String>,
        agent: impl Fn(&Entity<TerminalPane>) -> Option<SavedAgent>,
        prompts: impl Fn(&Entity<TerminalPane>) -> Option<Value>,
        cx: &App,
    ) -> Session {
        let agent = |id| agent(self.panes.get(&id)?.terminal()?);
        let prompts = |id| prompts(self.panes.get(&id)?.terminal()?);
        let saved = |id| SavedPane {
            agent: agent(id),
            prompts: prompts(id),
            ..self.saved(id, scrollback(id), cx)
        };
        let tabs = Session::of(&self.tabs, saved);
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
            // Of a tab that is closed and opened again it isn't started anew.
            agent: None,
            prompts: None,
            // Of that one too: a shell that went to a test cluster never comes back as one
            // that goes to the person's current context.
            pin: pane.terminal().and_then(|it| self.host.pin_of(it, cx)),
            is_started_by_agent: pane
                .terminal()
                .is_some_and(|it| self.host.is_started_by_agent(it, cx)),
        }
    }

    /// The terminals, each with when what runs in it was begun: another moment is
    /// another program.
    pub fn runs_since(&self) -> impl Iterator<Item = (&Entity<TerminalPane>, Option<Instant>)> {
        self.panes.values().filter_map(|it| Some((it.terminal()?, it.runs_since())))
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

    /// Opens a session's tabs, in a window that has none yet.
    pub fn restore(
        &mut self,
        session: &Session,
        mut left: impl Left,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // The system may be a moment in having it there.
        self.place = session.window.clone().or(self.place.take());
        let mut tabs = std::mem::take(&mut self.tabs);
        let made = |pane: SavedPane| self.open_pane(pane, &mut left, window, cx);
        session.open(&mut tabs, made, SystemTime::now());
        self.tabs = tabs;
        let focused: Vec<PaneId> = self.tabs.iter().map(|it| it.focused).collect();
        for pane in focused {
            self.retitle(pane, window, cx);
        }
        self.settle(window, cx);
    }

    /// A session's tabs behind the tab `beside`, all of them in an island of their own with
    /// that one, called `name`. What is in front stays there, and keeps the keyboard. Those
    /// that were opened; none where `beside` is gone.
    pub fn open_beside(
        &mut self,
        session: &Session,
        (beside, name): (TabId, &str),
        mut left: impl Left,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<TabId> {
        let front = self.tabs.selected_id();
        self.tabs.remove_from_group(&[beside]);
        let Some(group) = self.tabs.add_to_new_group(&[beside], Some(name.to_owned()), None) else {
            return Vec::new();
        };
        let color = session.groups.first().and_then(|it| TabColor::named(&it.color));
        if let (Some(group), Some(color)) = (self.tabs.group_mut(group), color) {
            group.color = color;
        }
        let mut opened = Vec::new();
        for saved in &session.tabs {
            let tab = saved.open(|pane| self.open_pane(pane, &mut left, window, cx));
            let after = opened.last().map_or(beside, |it: &(TabId, PaneId)| it.0);
            opened.push((tab.id, tab.focused));
            self.tabs.insert(tab, Some(after), Some(group));
        }
        // First: what is selected as it gets its title is brought to the front.
        if let Some(front) = front {
            self.tabs.select(front);
        }
        for (_, focused) in &opened {
            self.retitle(*focused, window, cx);
        }
        self.settle(window, cx);
        opened.into_iter().map(|it| it.0).collect()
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
        left: &mut impl Left,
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
            None => match saved.pin {
                Some(pin) => {
                    let host = self.host.clone();
                    let opened = host.pinned_terminal(saved.directory.clone(), pin, window, cx);
                    self.add_pane(Content::of(opened), saved.directory, window, cx)
                }
                None => self.new_pane(saved.directory, window, cx),
            },
        };
        let recalled = saved.scrollback.and_then(|it| left.recalled(id, &it, cx));
        let terminal = self.panes.get(&id).and_then(Pane::terminal).cloned();
        if let (Some(Recalled { text, note }), Some(terminal)) = (recalled, &terminal) {
            terminal.update(cx, |it, cx| it.recall(text, &note, window, cx));
        }
        if let Some(terminal) = terminal.as_ref().filter(|_| saved.is_started_by_agent) {
            self.host.set_started_by_agent(terminal, cx);
        }
        if let (Some(agent), Some(terminal)) = (&saved.agent, &terminal) {
            left.goes_on(terminal, agent, cx);
        }
        if let (Some(prompts), Some(terminal)) = (saved.prompts, &terminal) {
            left.waits(terminal, prompts, saved.agent.is_some(), cx);
        }
        if let Some(pane) = self.panes.get_mut(&id) {
            pane.name = saved.name;
        }
        id
    }
}
