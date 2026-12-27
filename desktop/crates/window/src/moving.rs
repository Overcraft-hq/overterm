//! A tab, or an island with its tabs, from this window to another. Nothing is
//! closed and nobody is asked: what runs in them runs on, and a file keeps what
//! isn't saved of it. Which tab goes where is `overterm-layout`'s; here their
//! panes change hands.

use std::collections::HashMap;
use std::path::PathBuf;

use gpui::{App, Context, SharedString, Window, WindowHandle};
use overterm_agents::attention::Attention;
use overterm_layout::{Goes, Moving, PaneId, Recent, Tab, TabId};

use crate::checkout::Checkout;
use crate::commands::{MoveGroupOut, MoveTabOut, command};
use crate::menu::{Entry, MenuItem};
use crate::pane::{Content, Pane};
use crate::session::Closed;
use crate::suspending::Suspension;
use crate::workspace::Workspace;

/// What a window is to take from another, once it is there.
#[derive(Clone, Copy, Debug)]
pub struct Takes {
    from: WindowHandle<Workspace>,
    goes: Goes,
}

/// It, between the two.
struct Carried {
    moving: Moving,
    panes: Vec<(PaneId, Pane)>,
    checkouts: HashMap<TabId, Option<Checkout>>,
    attention: HashMap<TabId, Attention>,
    /// Of a window that goes with its last tab: what was closed in it can still
    /// be opened again.
    recent: Recent<Closed>,
}

impl Takes {
    /// Puts it into a window; false when it isn't there any more, or can't come.
    pub fn put_into(
        self,
        to: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> bool {
        let files = self.from.read(cx).map(|it| it.files_of(self.goes, cx)).unwrap_or_default();
        if to.refuses(&files, cx).is_some() {
            return false;
        }
        let carried = self.from.update(cx, |it, window, cx| it.release(self.goes, window, cx));
        let Some(carried) = carried.ok().flatten() else { return false };
        to.adopt(carried, window, cx);
        true
    }
}

impl Pane {
    /// Why it can't go to another window just now, of what in it.
    fn stays(&self, tab: &Tab, cx: &App) -> Option<String> {
        match &self.content {
            // What is stopped is told to this window.
            _ if self.suspension == Suspension::Coming => {
                Some(format!("“{}” is being suspended", tab.title()))
            }
            Content::Terminal(pane) if pane.read(cx).is_asking() => {
                Some(format!("“{}” asks something", tab.title()))
            }
            Content::Item(item) => Some(format!("“{}” {}", item.name(cx), item.stays(cx)?)),
            Content::Terminal(_) | Content::Failure(_) => None,
        }
    }

    fn leave_window(&mut self, window: &mut Window, cx: &mut App) {
        self._listening.clear();
        match &self.content {
            Content::Terminal(pane) => pane.update(cx, |it, cx| it.leave_window(window, cx)),
            Content::Item(item) => item.leave_window(window, cx),
            Content::Failure(_) => {}
        }
    }

    fn enter_window(&self, window: &mut Window, cx: &mut Context<Workspace>) {
        match &self.content {
            Content::Terminal(pane) => pane.update(cx, |it, cx| it.enter_window(window, cx)),
            Content::Item(item) => item.enter_window(window, cx),
            Content::Failure(_) => {}
        }
    }
}

impl Workspace {
    /// All that would go: with the last tab those closed a moment ago too.
    fn would_go(&self, goes: Goes) -> Vec<&Tab> {
        let ids = self.tabs.going(goes);
        let is_all = !ids.is_empty() && ids.len() == self.tabs.len();
        let closing = self.tabs.closing().iter().filter(|_| is_all).map(|it| &it.tab);
        ids.iter().filter_map(|it| self.tabs.get(*it)).chain(closing).collect()
    }

    /// Why it can't go to another window just now.
    pub(crate) fn stays(&self, goes: Goes, cx: &App) -> Option<String> {
        if self.asking {
            return Some("A question about closing is open".into());
        }
        self.would_go(goes).into_iter().find_map(|tab| {
            let panes = tab.panes.leaves().into_iter().filter_map(|it| self.panes.get(&it));
            panes.into_iter().find_map(|it| it.stays(tab, cx))
        })
    }

    /// Why what has these files can't come here.
    fn refuses(&self, files: &[PathBuf], cx: &App) -> Option<String> {
        if self.asking {
            // The answer is about the tabs it named, and would end this one too.
            return Some("asks about closing".into());
        }
        let has = files.iter().find(|file| self.pane_with(file, cx).is_some())?;
        Some(format!("has “{}” already", has.file_name()?.to_string_lossy()))
    }

    fn files_of(&self, goes: Goes, cx: &App) -> Vec<PathBuf> {
        let panes = self.would_go(goes).into_iter().flat_map(|it| it.panes.leaves());
        let items = panes.filter_map(|it| self.panes.get(&it)?.item());
        items.map(|it| it.file(cx)).collect()
    }

    /// The tab in front, or its island.
    pub(crate) fn front_goes(&self, whole: bool) -> Option<Goes> {
        match whole {
            true => self.here().map(Goes::Group),
            false => self.tabs.selected_id().map(Goes::Tab),
        }
    }

    pub(crate) fn can_move_out(&self, goes: Goes, cx: &App) -> bool {
        self.tabs.can_have_its_own(goes) && self.stays(goes, cx).is_none()
    }

    /// Into a window of its own, a step beside this one.
    pub fn move_out(&mut self, goes: Goes, window: &Window, cx: &mut Context<Self>) {
        let Some(from) = window.window_handle().downcast() else { return };
        if self.can_move_out(goes, cx) {
            self.look_at_place(window, cx);
            self.host.clone().open_with(Takes { from, goes }, self, cx);
        }
    }

    /// Into a window that is there.
    pub fn move_to(
        &mut self,
        goes: Goes,
        to: WindowHandle<Self>,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        let Some(from) = window.window_handle().downcast() else { return };
        // This one can't be reached through the app until it is done here.
        cx.defer(move |cx| {
            let _ = to.update(cx, |it, window, cx| {
                if (Takes { from, goes }).put_into(it, window, cx) {
                    window.activate_window();
                }
            });
        });
    }

    /// Takes it out of here. The window goes with its last tab.
    fn release(
        &mut self,
        goes: Goes,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Carried> {
        if self.tabs.going(goes).is_empty() || self.stays(goes, cx).is_some() {
            return None;
        }
        // What was being typed about them stays with them.
        self.end_rename(true, window, cx);
        self.close_menu(cx);
        (self.switcher, self.over) = (None, None);
        let moving = self.tabs.leave_with(goes);
        let (mut panes, mut checkouts) = (Vec::new(), HashMap::new());
        let mut attention = HashMap::new();
        for tab in moving.tabs() {
            checkouts.extend(self.checkouts.remove(&tab.id).map(|it| (tab.id, it)));
            attention.extend(self.attention.remove(&tab.id).map(|it| (tab.id, it)));
            for id in tab.panes.leaves() {
                if let Some(mut pane) = self.panes.remove(&id) {
                    pane.leave_window(window, cx);
                    panes.push((id, pane));
                }
            }
        }
        let recent = match self.tabs.is_empty() {
            true => std::mem::take(&mut self.recent),
            false => Recent::default(),
        };
        self.tell_unsaved(window, cx);
        self.settle_or_close(window, cx);
        Some(Carried { moving, panes, checkouts, attention, recent })
    }

    /// Puts it into the strip, in front and with the keyboard.
    fn adopt(&mut self, carried: Carried, window: &mut Window, cx: &mut Context<Self>) {
        let Carried { moving, panes, checkouts, attention, recent } = carried;
        for (id, mut pane) in panes {
            pane.enter_window(window, cx);
            // Who would have said so is in the other window.
            if let Some(running) = &mut pane.running {
                running.settled = true;
            }
            pane._listening = self.listen(id, &pane, window, cx);
            self.panes.insert(id, pane);
        }
        self.checkouts.extend(checkouts);
        self.attention.extend(attention);
        self.watch(window, cx);
        let over = self.tabs.arrive(moving);
        for tab in over {
            self.ended(tab, None, cx);
        }
        self.recent.extend(recent);
        self.count_down(window, cx);
        self.tell_unsaved(window, cx);
        if let Some(id) = self.tabs.selected_id() {
            self.go_to(id, window, cx);
        }
    }

    /// The lines that send a tab, or an island, elsewhere; and why not, when
    /// something in it can't go now.
    pub(crate) fn move_entries(&self, goes: Goes, cx: &Context<Self>) -> Vec<Entry> {
        let (what, out) = match goes {
            Goes::Tab(_) => ("Tab", command::<MoveTabOut>()),
            Goes::Group(_) => ("Group", command::<MoveGroupOut>()),
        };
        let why = self.stays(goes, cx);
        let mut entries: Vec<Entry> = Vec::new();
        if let Some(why) = &why {
            let why = format!("Can’t move: {why}");
            entries.push(MenuItem::new(why, |_, _| {}).enabled(false).into());
        }
        let own = Self::line(out.title, cx, move |it, window, cx| it.move_out(goes, window, cx));
        let is_front = self.front_goes(matches!(goes, Goes::Group(_))) == Some(goes);
        let key = out.key(&self.settings.keybinds, cx).filter(|_| is_front);
        entries.push(own.key(key).enabled(self.can_move_out(goes, cx)).into());
        let files = self.files_of(goes, cx);
        let others = crate::windows(cx).into_iter().enumerate().filter_map(|(at, other)| {
            // This one can't be read while it is asked.
            let it = other.read(cx).ok()?;
            let name = it.tabs.selected().map(|it| it.title().to_owned());
            let name = name.unwrap_or_else(|| format!("Window {}", at + 1));
            let refused = it.refuses(&files, cx);
            let label: SharedString = match &refused {
                Some(why) => format!("{name}: {why}").into(),
                None => name.into(),
            };
            let line = Self::line(label, cx, move |it, window, cx| {
                it.move_to(goes, other, window, cx);
            });
            Some(line.enabled(refused.is_none()).into())
        });
        let others: Vec<Entry> = others.collect();
        if !others.is_empty() {
            let line = MenuItem::open(format!("Move {what} to Window"), others);
            entries.push(line.enabled(why.is_none()).into());
        }
        entries
    }
}
