//! The menus of the strip: a tab's, what the + offers, the tabs that want you,
//! the tabs closed a moment ago.

use ghostty_config::Action;
use gpui::{App, Context, Pixels, Point, Window, point, px};
use overterm_layout::{Mark, Tab, TabId, grace_words};

use crate::keys::{self, NextAttention, ReopenTab, ToggleSidebar};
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
        let key = |action: &Action| keys::words_of(action, &self.settings.keybinds);
        let (pinned, muted) = (tab.is_pinned(), tab.muted);
        let mut entries: Vec<Entry> = Vec::new();
        let rename = Self::line("Rename Tab…", cx, move |it, window, cx| {
            it.begin_rename(id, window, cx);
        });
        entries.push(rename.key(key(&Action::PromptTabTitle)).into());
        if tab.custom_title.is_some() {
            let reset = Self::line("Reset Name", cx, move |it, window, cx| {
                it.change(id, |tab| tab.custom_title = None, window, cx);
            });
            entries.push(reset.into());
        }
        entries.push(Entry::Line);
        entries.extend(self.place_entries(tab, cx));
        let pin = if pinned { "Unpin Tab" } else { "Pin Tab" };
        let pin = Self::line(pin, cx, move |it, window, cx| {
            it.tabs.set_pinned(id, !pinned);
            it.settle(window, cx);
        });
        let mute = if muted { "Unmute Tab" } else { "Mute Tab" };
        let mute = Self::line(mute, cx, move |it, window, cx| {
            it.change(id, |tab| tab.muted = !muted, window, cx);
        });
        let unread = Self::line("Mark as Unread", cx, move |it, window, cx| {
            it.change(id, |tab| tab.activity.mark_unread(), window, cx);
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
        entries.extend([beside.into(), Entry::Line]);
        entries.extend(self.grouping(tab, cx));
        entries.push(Entry::Line);
        let close = Self::line("Close Tab", cx, move |it, window, cx| {
            it.close_tabs(vec![id], window, cx);
        });
        let selected = self.tabs.selected_id() == Some(id);
        let close = close.enabled(!pinned).key(key(&Action::CloseSurface).filter(|_| selected));
        entries.push(close.into());
        for (name, right) in [("Close Other Tabs", false), ("Close Tabs to the Right", true)] {
            let others = self.closable(id, right);
            let any = !others.is_empty();
            let line = Self::line(name, cx, move |it, window, cx| {
                let others = it.closable(id, right);
                it.close_tabs(others, window, cx);
            });
            entries.push(line.enabled(any).into());
        }
        entries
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

    /// Something about one tab that has no rule of its own.
    fn change(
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
        let key = |action: &Action| keys::words_of(action, &self.settings.keybinds);
        let new = Self::line("New Tab", cx, |it, window, cx| {
            it.new_tab(window, cx);
        });
        let again = Self::line("Reopen Closed Tab", cx, Self::reopen);
        let again = again.key(keys::words_of_own::<ReopenTab>(cx)).enabled(self.can_reopen());
        let other = Self::line("New Window", cx, |it, window, cx| {
            it.perform(&Action::NewWindow, window, cx);
        });
        let mut entries = vec![
            new.key(key(&Action::NewTab)).into(),
            again.into(),
            Entry::Line,
            other.key(key(&Action::NewWindow)).into(),
        ];
        let shelf = self.shelf(cx);
        if !shelf.is_empty() {
            entries.push(Entry::Line);
            entries.extend(shelf);
        }
        // The rail's own button for it goes with the rail.
        if let (true, is_open) = self.has_sidebar() {
            let name = if is_open { "Hide Sidebar" } else { "Show Sidebar" };
            let line = Self::line(name, cx, Self::toggle_sidebar);
            let line = line.key(keys::words_of_own::<ToggleSidebar>(cx));
            entries.extend([Entry::Line, line.into()]);
        }
        self.open_menu(entries, at, window, cx);
    }

    /// The tabs that want you, the longest waiting first.
    pub(crate) fn attention_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut wanting = self.wanting();
        let key = keys::words_of_own::<NextAttention>(cx);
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
        let key = keys::words_of_own::<ReopenTab>(cx);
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
