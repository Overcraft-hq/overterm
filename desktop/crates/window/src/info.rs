//! What is told of a tab in a panel under it. The view is the app's, which knows
//! more of what runs in a tab than its window does; it is there as long as the
//! panel is, and nothing is read for it before or after.

use std::path::Path;

use gpui::{
    AnyElement, AnyView, App, Context, Entity, FocusHandle, IntoElement as _, KeyDownEvent,
    MouseDownEvent, Subscription, Window, prelude::*, px,
};
use overterm_layout::{PaneId, Tab, TabId};
use overterm_terminal::TerminalPane;

use crate::popover::{below, panel};
use crate::strip::Strip;
use crate::workspace::Workspace;

pub(crate) struct Info {
    tab: TabId,
    view: AnyView,
    focus: FocusHandle,
    _leaving: Subscription,
}

impl Workspace {
    /// Of the tab in front, or away with it.
    pub(crate) fn toggle_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.tabs.selected_id() {
            Some(front) if self.info.is_none() => self.open_info(front, window, cx),
            _ => self.end_info(window, cx),
        }
    }

    pub(crate) fn open_info(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.host.clone().tab_info(tab, cx) else { return };
        let focus = cx.focus_handle();
        // Something else has the keyboard, or another window is in front.
        let leaving = cx.on_focus_out(&focus, window, |this, _, _, cx| {
            this.info = None;
            cx.notify();
        });
        window.focus(&focus, cx);
        self.info = Some(Info { tab, view, focus, _leaving: leaving });
        cx.notify();
    }

    pub(crate) fn end_info(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.info.take().is_some() {
            self.focus_front(window, cx);
            cx.notify();
        }
    }

    /// Every terminal with the tab it is in, those of closing tabs too: as the
    /// strip has them, and a tab's as they are read.
    pub fn terminals(&self) -> impl Iterator<Item = (TabId, &Entity<TerminalPane>)> {
        let tabs = self.tabs.iter().chain(self.tabs.closing().iter().map(|it| &it.tab));
        let panes = tabs.flat_map(|tab| tab.panes.leaves().into_iter().map(|pane| (tab.id, pane)));
        panes.filter_map(|(tab, pane)| Some((tab, self.panes.get(&pane)?.terminal()?)))
    }

    /// The panes of one tab as they are read, none for one that isn't a terminal or whose
    /// terminal couldn't be opened.
    pub fn panes_in(&self, tab: &Tab) -> Vec<Option<&Entity<TerminalPane>>> {
        let panes = tab.panes.leaves().into_iter();
        panes.map(|it| self.panes.get(&it)?.terminal()).collect()
    }

    /// Those of one tab, the focused one first.
    pub fn terminals_in(&self, tab: &Tab) -> Vec<&Entity<TerminalPane>> {
        let others = tab.panes.leaves().into_iter().filter(|it| *it != tab.focused);
        let panes = std::iter::once(tab.focused).chain(others);
        panes.filter_map(|it| self.panes.get(&it)?.terminal()).collect()
    }

    /// The folder that a terminal of this window is in, as its shell said last.
    pub fn folder_of(&self, terminal: &Entity<TerminalPane>) -> Option<&Path> {
        self.panes.get(&self.pane_of(terminal)?)?.directory.as_deref()
    }

    /// The pane that a terminal is in, where it is in this window.
    pub fn pane_of(&self, terminal: &Entity<TerminalPane>) -> Option<PaneId> {
        let mut panes = self.panes.iter();
        Some(*panes.find(|(_, pane)| pane.terminal() == Some(terminal))?.0)
    }

    /// The terminals of a tab, as they are read, and what each is called.
    pub fn called(&self, tab: TabId, cx: &App) -> Vec<(Entity<TerminalPane>, String)> {
        let panes = self.tabs.get(tab).map(|it| it.panes.leaves()).unwrap_or_default();
        let called = |id| {
            let pane = self.panes.get(&id)?;
            let name = pane.name.clone().unwrap_or_else(|| pane.runs_words(cx));
            Some((pane.terminal()?.clone(), name))
        };
        panes.into_iter().filter_map(called).collect()
    }
}

impl Strip {
    /// Under its tab.
    pub(crate) fn info(
        &self,
        tab: TabId,
        it: &Workspace,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let info = it.info.as_ref().filter(|it| it.tab == tab)?;
        let ends = |event: &KeyDownEvent| event.keystroke.key == "escape";
        let panel = panel("tab info", "Tab Info", &it.theme)
            .track_focus(&info.focus)
            .overflow_hidden()
            .w(px(480.0))
            .child(info.view.clone())
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "tab" if event.keystroke.modifiers.shift => window.focus_prev(cx),
                    "tab" => window.focus_next(cx),
                    _ if ends(event) => this.tell(cx, |it, cx| it.end_info(window, cx)),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, window, cx| {
                this.tell(cx, |it, cx| it.end_info(window, cx));
            }));
        Some(below(panel).into_any_element())
    }
}
