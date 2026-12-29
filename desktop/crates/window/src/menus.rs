//! The menus of the strip: a tab's, what the + offers, the tabs that want you,
//! the tabs closed a moment ago.

use ghostty_config::{Action, CopyFormat};
use gpui::{App, Context, Pixels, Point, Window, point, px};
use overterm_agents::card::Agent;
use overterm_agents::isolation;
use overterm_field::edit;
use overterm_layout::{Goes, Mark, Tab, TabId, grace_words};

use crate::commands::{
    Close, MarkUnread, MuteTab, NewClaudeTab, NewCodexTab, NewGeminiTab, NewOpencodeTab, NewPiTab,
    NewTab, NewTask, NewWindow, NextAttention, PinTab, ReopenTab, SuspendTab, TabInfo,
    ToggleSidebar, command, command_of,
};
use crate::keys;
use crate::keys::{AskPanel, ShowPanel};
use crate::menu::{Entry, MenuItem};
use crate::pane::{Pane, REVEAL};
use crate::theme::{color, status};
use crate::title_bar;
use crate::workspace::Workspace;

impl Workspace {
    /// A line that does something of the window's.
    pub fn line(
        label: impl Into<gpui::SharedString>,
        cx: &Context<Self>,
        does: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> MenuItem {
        let this = cx.weak_entity();
        MenuItem::new(label, move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| does(this, window, cx));
        })
    }

    /// Under a tab, for what is said of it.
    pub(crate) fn below(&self, id: TabId) -> Point<Pixels> {
        let place = self.places.get(id);
        place.map_or(point(px(20.0), title_bar::HEIGHT), |it| {
            point(it.left(), it.bottom() + px(4.0))
        })
    }

    pub(crate) fn tab_menu(
        &mut self,
        id: TabId,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let entries = self.tab_entries(id, cx);
        self.open_menu(entries, at, window, cx);
    }

    fn tab_entries(&self, id: TabId, cx: &Context<Self>) -> Vec<Entry> {
        let Some(tab) = self.tabs.get(id) else { return Vec::new() };
        let (pinned, muted) = (tab.is_pinned(), tab.muted);
        let mut entries: Vec<Entry> = Vec::new();
        let rename = Self::line("Rename Tab…", cx, move |it, window, cx| {
            it.begin_rename(id, window, cx);
        });
        let key = keys::words_of(&Action::PromptTabTitle, &self.settings.keybinds);
        entries.push(rename.key(key).into());
        if tab.custom_title.is_some() {
            let reset = Self::line("Reset Name", cx, move |it, window, cx| {
                it.change(id, |tab| tab.custom_title = None, window, cx);
            });
            entries.push(reset.into());
        }
        let info = self.line_for::<TabInfo>(false, cx, move |it, window, cx| {
            it.open_info(id, window, cx);
        });
        entries.push(info.into());
        entries.extend(
            self.host.tab_lines(id, &self.terminals_in(tab), cx).into_iter().map(Entry::from),
        );
        let is_suspended = self.is_suspended(tab);
        let suspend = self.line_for::<SuspendTab>(is_suspended, cx, move |it, window, cx| {
            if is_suspended { it.resume(id, window, cx) } else { it.suspend(id, window, cx) }
        });
        let others = Self::line("Suspend Other Tabs…", cx, move |it, window, cx| {
            it.suspend_others(id, window, cx);
        });
        entries.push(suspend.enabled(self.can_suspend(id)).into());
        entries.push(others.enabled(!self.others_to_suspend(id).is_empty()).into());
        entries.push(Entry::Line);
        entries.extend(self.place_entries(tab, cx));
        let pin = self.line_for::<PinTab>(pinned, cx, move |it, window, cx| {
            it.set_pinned(id, !pinned, window, cx);
        });
        let mute = self.line_for::<MuteTab>(muted, cx, move |it, window, cx| {
            it.change(id, |tab| tab.muted = !muted, window, cx);
        });
        let unread = self.line_for::<MarkUnread>(false, cx, move |it, _, cx| {
            it.mark_unread(id, cx);
        });
        let unread = unread.enabled(!tab.activity.needs_attention());
        entries.extend([pin.into(), mute.into(), unread.into()]);
        let now = tab.color;
        let mut colors = self.colors(now, cx, move |it, one, window, cx| {
            it.change(id, |tab| tab.color = (now != Some(one)).then_some(one), window, cx);
        });
        let none = Self::line("None", cx, move |it, window, cx| {
            it.change(id, |tab| tab.color = None, window, cx);
        });
        colors.extend([Entry::Line, none.enabled(tab.color.is_some()).into()]);
        entries.extend([MenuItem::open("Color", colors).into(), Entry::Line]);
        let beside = Self::line("New Tab to the Right", cx, move |it, window, cx| {
            it.new_tab_after(Some(id), window, cx);
        });
        entries.push(beside.into());
        entries.extend(self.move_entries(Goes::Tab(id), cx));
        entries.push(Entry::Line);
        entries.extend(self.grouping(tab, cx));
        entries.push(Entry::Line);
        let close = Self::line(command::<Close>().when(false), cx, move |it, window, cx| {
            it.close_tabs(vec![id], window, cx);
        });
        let selected = self.tabs.selected_id() == Some(id);
        let close = close.enabled(!pinned).key(self.key_of::<Close>(cx).filter(|_| selected));
        entries.push(close.into());
        for (name, right) in [("Close Other Tabs", false), ("Close Tabs to the Right", true)] {
            let others = self.closable(id, right);
            let any = !others.0.is_empty();
            let line = Self::line(name, cx, move |it, window, cx| {
                it.close_others(id, right, window, cx);
            });
            entries.push(line.enabled(any).into());
        }
        entries
    }

    /// All the app's menus as one, each line with its key, and grey where it
    /// can't be done now: as a Mac's bar has them.
    pub(crate) fn menus_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let menus = self.host.menus().into_iter();
        let entries = menus.map(|it| self.menu_of(it, window, cx).into()).collect();
        self.open_menu(entries, at, window, cx);
    }

    fn menu_of(&self, menu: gpui::Menu, window: &Window, cx: &App) -> MenuItem {
        let entry = |it: gpui::MenuItem| match it {
            gpui::MenuItem::Separator => Some(Entry::Line),
            gpui::MenuItem::Submenu(menu) => Some(self.menu_of(menu, window, cx).into()),
            gpui::MenuItem::SystemMenu(_) => None,
            gpui::MenuItem::Action { name, action, .. } => {
                let (can, key) =
                    (window.is_action_available(&*action, cx), self.key_on(&*action, cx));
                // The keyboard is back where it was by then.
                let run = move |window: &mut Window, cx: &mut App| {
                    window.dispatch_action(action.boxed_clone(), cx);
                };
                Some(MenuItem::new(name, run).key(key).enabled(can).into())
            }
        };
        MenuItem::open(menu.name, menu.items.into_iter().filter_map(entry).collect())
    }

    /// The key an action is on, for what has the keyboard: a terminal's Copy is
    /// Ghostty's to say.
    pub(crate) fn key_on(&self, action: &dyn gpui::Action, cx: &App) -> Option<String> {
        if let Some(command) = command_of(action) {
            return command.key(&self.settings.keybinds, cx);
        }
        if let Some(ShowPanel(id)) = action.as_any().downcast_ref() {
            let panel = self.panels.iter().map(|it| it.about()).find(|it| it.id == *id)?;
            return keys::words_of_panel(panel, cx);
        }
        if let Some(AskPanel(id)) = action.as_any().downcast_ref() {
            let mut all = self.panels.iter().flat_map(|it| it.about().commands);
            return keys::words_of_asked(all.find(|it| it.id == *id)?, cx);
        }
        let front = self.front().and_then(|it| self.panes.get(&it));
        if front.is_some_and(|it| it.terminal().is_some())
            && let Some(ghostty) = ghosttys(action)
        {
            return keys::words_of(&ghostty, &self.settings.keybinds);
        }
        keys::words_bound(action, cx)
    }

    /// Where a tab is: its folder, or the file it shows.
    fn place_entries(&self, tab: &Tab, cx: &Context<Self>) -> Vec<Entry> {
        let item = self.panes.get(&tab.focused).and_then(Pane::item);
        let file = item.map(|it| it.file(cx));
        let copies = if file.is_some() { "Copy Path" } else { "Copy Working Directory" };
        let Some(place) = file.or_else(|| tab.directory.clone()) else { return Vec::new() };
        let (path, shown) = (place.to_string_lossy().into_owned(), place.clone());
        let copy = Self::line(copies, cx, move |it, _, cx| it.copy(path.clone(), cx));
        let reveal =
            Self::line(REVEAL, cx, move |it, _, cx| it.host.clone().reveal(shown.as_path(), cx));
        vec![MenuItem::path(self.tilde(&place)).into(), copy.into(), reveal.into(), Entry::Line]
    }

    pub(crate) fn set_pinned(
        &mut self,
        id: TabId,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.tabs.set_pinned(id, pinned);
        self.settle(window, cx);
    }

    /// Something about one tab that has no rule of its own.
    pub(crate) fn change(
        &mut self,
        id: TabId,
        change: impl FnOnce(&mut overterm_layout::Tab),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(tab) = self.tabs.get_mut(id) {
            change(tab);
        }
        self.settle(window, cx);
    }

    /// Beside the +.
    pub(crate) fn new_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let new = self.line_for::<NewTab>(false, cx, |it, window, cx| {
            it.new_tab(window, cx);
        });
        let again = self.line_for::<ReopenTab>(false, cx, Self::reopen);
        let again = again.enabled(self.can_reopen());
        let other = self.line_for::<NewWindow>(false, cx, |it, window, cx| {
            it.perform(&Action::NewWindow, window, cx);
        });
        let mut entries = vec![new.into(), Entry::Line];
        entries.extend([
            self.agent_line::<NewClaudeTab>(Agent::Claude, cx),
            self.agent_line::<NewCodexTab>(Agent::Codex, cx),
            self.agent_line::<NewOpencodeTab>(Agent::Opencode, cx),
            self.agent_line::<NewPiTab>(Agent::Pi, cx),
            self.agent_line::<NewGeminiTab>(Agent::Gemini, cx),
        ]);
        // The others have no sandbox that one could be held by.
        let held = Agent::ALL.into_iter().filter(|it| isolation::offered(*it).is_ok());
        entries.push(Entry::Line);
        entries.extend(held.map(|agent| {
            let label = format!("New {} Tab, Isolated", agent.name());
            Self::line(label, cx, move |it, window, cx| it.agent_tab(agent, true, window, cx))
                .into()
        }));
        let task = self.line_for::<NewTask>(false, cx, |it, window, cx| {
            it.host.clone().new_task(it, window, cx);
        });
        entries.extend([Entry::Line, task.into()]);
        entries.extend([Entry::Line, again.into(), Entry::Line, other.into()]);
        let shelf = self.shelf(cx);
        if !shelf.is_empty() {
            entries.push(Entry::Line);
            entries.extend(shelf);
        }
        // The rail's own button for it goes with the rail.
        if let (true, is_open) = self.has_sidebar() {
            let line = self.line_for::<ToggleSidebar>(is_open, cx, Self::toggle_sidebar);
            entries.extend([Entry::Line, line.into()]);
        }
        self.open_menu(entries, at, window, cx);
    }

    fn agent_line<A: gpui::Action>(&self, agent: Agent, cx: &Context<Self>) -> Entry {
        let does = move |it: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            it.new_agent_tab(agent, window, cx);
        };
        self.line_for::<A>(false, cx, does).into()
    }

    /// The tabs that want you, the longest waiting first.
    pub(crate) fn attention_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut wanting = self.wanting();
        let key = self.key_of::<NextAttention>(cx);
        let mut entries = Vec::new();
        for (index, id) in wanting.drain(..).enumerate() {
            let Some(tab) = self.tabs.get(id) else { continue };
            let tone = match tab.activity.mark() {
                Mark::Waiting => status::WAITING,
                Mark::Failed => status::FAILED,
                _ => status::DONE,
            };
            let said = tab.activity.question();
            let said = said.or_else(|| tab.activity.note().map(str::to_owned));
            let label = match said {
                Some(said) => format!("{}: {said}", tab.title()),
                None => tab.title().to_owned(),
            };
            let line = Self::line(label, cx, move |it, window, cx| it.go_to(id, window, cx));
            let key = key.clone().filter(|_| index == 0);
            entries.push(line.dot(color(tone)).key(key).into());
        }
        self.open_menu(entries, at, window, cx);
    }

    /// The tabs closed a moment ago, the newest first.
    pub(crate) fn closing_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = cx.background_executor().now();
        let mut entries = Vec::new();
        let key = self.key_of::<ReopenTab>(cx);
        for (index, closing) in self.tabs.closing().iter().rev().enumerate() {
            let id = closing.tab.id;
            let left = grace_words(closing.until.saturating_duration_since(now));
            let name = format!("Reopen “{}”", closing.tab.title());
            let back = Self::line(name, cx, move |it, window, cx| it.bring_back(id, window, cx));
            let end = Self::line("End Now", cx, move |it, _, cx| it.end_closing(id, cx));
            if index > 0 {
                entries.push(Entry::Line);
            }
            let key = key.clone().filter(|_| index == 0);
            entries.extend([back.key(key.or(Some(left))).into(), end.into()]);
        }
        self.open_menu(entries, at, window, cx);
    }
}

/// What a terminal does of what a menu's Edit asks.
fn ghosttys(action: &dyn gpui::Action) -> Option<Action> {
    let is = action.as_any();
    let one = if is.is::<edit::Copy>() {
        Action::Copy(CopyFormat::Mixed)
    } else if is.is::<edit::Paste>() {
        Action::Paste
    } else if is.is::<edit::SelectAll>() {
        Action::SelectAll
    } else if is.is::<edit::Find>() {
        Action::StartSearch
    } else {
        return None;
    };
    Some(one)
}
