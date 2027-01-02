//! A tab whose programs are stopped where they are, until they are to go on:
//! they use nothing meanwhile and lose nothing. What stops them is the app's
//! (`Host::suspend`); here is what is seen of it. Over a pane like that lies
//! what it is and the way back, and what is typed doesn't wait in the terminal
//! to be done all at once later.

use gpui::{
    AnyElement, Context, Entity, FontWeight, KeyDownEvent, Pixels, Point, PromptLevel, Window, div,
    prelude::*, px,
};
use overterm_field::here;
use overterm_layout::{PaneId, Tab, TabId};
use overterm_terminal::TerminalPane;

use crate::icons::{Icon, icon};
use crate::menu::{Entry, MenuItem};
use crate::pane::Pane;
use crate::popover::push;
use crate::workspace::Workspace;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Suspension {
    #[default]
    None,
    /// It is being found out what there is to stop.
    Coming,
    There {
        /// Somebody typed: they are told that nobody hears it.
        typed: bool,
    },
}

impl Pane {
    pub fn is_suspended(&self) -> bool {
        matches!(self.suspension, Suspension::There { .. })
    }
}

/// The names of the tabs that are asked about, eight of them at most.
fn named(names: &[String]) -> String {
    const MOST: usize = 8;
    let more = names.len().saturating_sub(MOST);
    let more = if more > 0 { format!(", and {more} more") } else { String::new() };
    names.iter().take(MOST).cloned().collect::<Vec<_>>().join(", ") + &more
}

impl Workspace {
    pub(crate) fn is_suspended(&self, tab: &Tab) -> bool {
        tab.panes.leaves().iter().any(|id| self.panes.get(id).is_some_and(Pane::is_suspended))
    }

    pub fn is_front_suspended(&self) -> bool {
        self.tabs.selected().is_some_and(|it| self.is_suspended(it))
    }

    /// Those whose programs are stopped, as the strip has them.
    pub(crate) fn suspended(&self) -> Vec<TabId> {
        self.tabs.iter().filter(|it| self.is_suspended(it)).map(|it| it.id).collect()
    }

    /// Whether there is anything to stop, and a way to.
    pub(crate) fn can_suspend(&self, tab: TabId) -> bool {
        let Some(tab) = self.tabs.get(tab).filter(|_| self.host.can_suspend()) else {
            return false;
        };
        self.is_suspended(tab) || !self.to_stop(tab).is_empty()
    }

    fn to_stop(&self, tab: &Tab) -> Vec<(PaneId, Entity<TerminalPane>)> {
        let panes =
            tab.panes.leaves().into_iter().filter_map(|id| Some((id, self.panes.get(&id)?)));
        let panes = panes.filter(|(_, pane)| pane.suspension == Suspension::None);
        panes.filter_map(|(id, pane)| Some((id, pane.terminal()?.clone()))).collect()
    }

    /// Stops the tab in front, or lets it go on.
    pub(crate) fn toggle_suspended(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.selected() else { return };
        match self.is_suspended(tab) {
            true => self.resume(tab.id, window, cx),
            false => self.suspend(tab.id, window, cx),
        }
    }

    pub fn suspend(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(id) else { return };
        self.stop(self.to_stop(tab), tab.title().to_owned(), window, cx);
    }

    /// What runs in this pane alone, its shell first.
    pub fn suspend_pane(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.of_pane(pane) else { return };
        let panes = self.to_stop(tab).into_iter().filter(|(id, _)| *id == pane).collect();
        self.stop(panes, tab.title().to_owned(), window, cx);
    }

    fn stop(
        &mut self,
        panes: Vec<(PaneId, Entity<TerminalPane>)>,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if panes.is_empty() || !self.host.can_suspend() {
            return;
        }
        let (ids, terminals): (Vec<PaneId>, Vec<_>) = panes.into_iter().unzip();
        self.set_suspension(&ids, Suspension::Coming, cx);
        for terminal in &terminals {
            // What lies over it then would hide the mode and its way out.
            terminal.update(cx, |it, cx| it.leave_copy_mode(cx));
        }
        let stopping = self.host.clone().suspend(terminals, cx);
        let work = cx.spawn_in(window, async move |this, cx| {
            let stopped = stopping.await;
            let now = match stopped {
                Ok(()) => Suspension::There { typed: false },
                Err(_) => Suspension::None,
            };
            here::update(&this, cx, |this, window, cx| {
                this.set_suspension(&ids, now, cx);
                // The cover has the keyboard now, if the terminal had it.
                if this.front().is_some_and(|front| ids.contains(&front)) {
                    this.focus_front(window, cx);
                }
                if let Err(why) = stopped {
                    let says = format!("“{title}” isn’t suspended");
                    let told = window.prompt(PromptLevel::Info, &says, Some(&why), &["OK"], cx);
                    cx.background_executor().spawn(told).detach();
                }
            });
        });
        work.detach();
    }

    pub fn resume(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(id) else { return };
        let of =
            |id: &PaneId| self.panes.get(id).filter(|it| it.is_suspended())?.terminal().cloned();
        let ids = tab.panes.leaves();
        let terminals: Vec<_> = ids.iter().filter_map(of).collect();
        self.host.clone().resume(terminals, cx);
        self.set_suspension(&ids, Suspension::None, cx);
        if self.tabs.selected_id() == Some(id) {
            self.focus_front(window, cx);
        }
    }

    fn set_suspension(&mut self, panes: &[PaneId], to: Suspension, cx: &mut Context<Self>) {
        for id in panes {
            if let Some(pane) = self.panes.get_mut(id) {
                pane.suspension = to;
            }
        }
        cx.notify();
    }

    /// The others in the strip, having asked and named them. Those that it hides
    /// are meant to go on.
    pub(crate) fn suspend_others(
        &mut self,
        from: TabId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let others = self.others_to_suspend(from);
        let names: Vec<String> = others
            .iter()
            .filter_map(|id| Some(self.named_with_agent(self.tabs.get(*id)?)))
            .collect();
        let question = match &others[..] {
            [] => return,
            [one] => {
                let title = self.tabs.get(*one).map_or("", Tab::title);
                format!("Suspend “{title}”?")
            }
            many => format!("Suspend {} tabs?", many.len()),
        };
        let says = format!(
            "What runs in them is stopped where it is until you resume it: {}.",
            named(&names)
        );
        let yes = match others.len() {
            1 => "Suspend Tab".to_owned(),
            count => format!("Suspend {count} Tabs"),
        };
        let answer =
            window.prompt(PromptLevel::Info, &question, Some(&says), &[&yes, "Cancel"], cx);
        let asking = cx.spawn_in(window, async move |this, cx| {
            if answer.await.ok() != Some(0) {
                return;
            }
            here::update(&this, cx, |this, window, cx| {
                others.iter().for_each(|id| this.suspend(*id, window, cx));
            });
        });
        asking.detach();
    }

    pub(crate) fn others_to_suspend(&self, from: TabId) -> Vec<TabId> {
        let others = self.tabs.drawn().into_iter().filter(|id| *id != from);
        let is_there = |id: &TabId| {
            let tab = self.tabs.get(*id);
            self.can_suspend(*id) && tab.is_some_and(|it| !self.is_suspended(it))
        };
        others.filter(is_there).collect()
    }

    /// Under the chip that counts them.
    pub(crate) fn suspended_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let all = self.suspended();
        let line = |id: &TabId| -> Option<Entry> {
            let (id, title) = (*id, self.tabs.get(*id)?.title());
            let line = Self::line(format!("Resume “{title}”"), cx, move |it, window, cx| {
                it.go_to(id, window, cx);
                it.resume(id, window, cx);
            });
            Some(line.into())
        };
        let mut entries: Vec<Entry> = all.iter().filter_map(line).collect();
        if all.len() > 1 {
            let every: MenuItem = Self::line("Resume All", cx, move |it, window, cx| {
                all.iter().for_each(|id| it.resume(*id, window, cx));
            });
            entries.extend([Entry::Line, every.into()]);
        }
        self.open_menu(entries, at, window, cx);
    }

    /// A key over a pane that is suspended: nothing hears it, and that is said.
    pub(crate) fn key_unheard(
        &mut self,
        pane: PaneId,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(it) = self.panes.get_mut(&pane).filter(|it| it.is_suspended()) else { return };
        let (key, held) = (&event.keystroke, event.keystroke.modifiers);
        if held.platform {
            return;
        }
        match key.key.as_str() {
            "tab" => {
                let to = if it.focus.is_focused(window) { &it.resumes } else { &it.focus };
                window.focus(&to.clone(), cx);
            }
            // The button's, when that has the keyboard.
            "enter" | "space" if !it.focus.is_focused(window) => return,
            _ => it.suspension = Suspension::There { typed: true },
        }
        cx.stop_propagation();
        cx.notify();
    }

    /// Over what the pane shows.
    pub(crate) fn cover(&self, tab: TabId, id: PaneId, cx: &Context<Self>) -> Option<AnyElement> {
        let pane = self.panes.get(&id)?;
        let Suspension::There { typed } = pane.suspension else { return None };
        let theme = self.theme;
        let title = div().text_size(px(15.0)).font_weight(FontWeight::SEMIBOLD).child("Suspended");
        let says = div().text_color(theme.text2).child("What runs in it is stopped where it was.");
        // Its room is there before, so that the button stays where it is.
        let unheard = div().h(px(18.0)).text_color(theme.orange_text);
        let unheard =
            unheard.when(typed, |it| it.child("Nothing hears what you type until it goes on."));
        let resume = push("Resume", true, &theme).track_focus(&pane.resumes).on_click(cx.listener(
            move |this, _, window, cx| {
                this.resume(tab, window, cx);
            },
        ));
        let cover = div()
            .id("suspended")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .occlude()
            // A press on it is one on the pane, and no more.
            .on_any_mouse_down(cx.listener(move |this, _, window, cx| {
                window.prevent_default();
                cx.stop_propagation();
                this.go_to_pane(id, window, cx);
            }))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.0))
            .bg(theme.term.opacity(0.82))
            .text_color(theme.text)
            .child(icon(Icon::PAUSED, px(22.0), theme.text2))
            .child(title)
            .child(says)
            .child(unheard)
            .child(resume);
        Some(cover.into_any_element())
    }
}
