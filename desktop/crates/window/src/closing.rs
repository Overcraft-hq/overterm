//! Closing: a tab, the window. It asks, always unless the person wants
//! that only where something runs ([`Wishes`](crate::Wishes)), and says what does; a
//! shell's own end is the one close that never asks. What runs in a tab goes on
//! for half a minute after it is closed, and comes back with it.

use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyWindowHandle, App, AsyncWindowContext, Context, PromptButton, PromptLevel, Window,
    WindowHandle,
};
use overterm_field::here;
use overterm_layout::{PaneId, Placement, Tab, TabId, close_words, ending_words, hidden_words};

use crate::commands::{PinTab, ReopenTab, command};
use crate::losses::{Closes, Going, beside, may_lose, stayed};
use crate::menu::{Entry, MenuItem};
use crate::pane::{Item, Runs};
use crate::quitting::{quit_when_done, quits_when_done, read_agents};
use crate::workspace::Workspace;

/// A tab as a question names it.
pub(crate) struct Asked {
    pub id: TabId,
    pub name: String,
    runs: Vec<Runs>,
    /// What may have something unsaved in it.
    pub items: Vec<Rc<dyn Item>>,
    /// Files alone need no question but their own.
    pub has_terminal: bool,
}

/// What still runs, by its name.
pub(crate) fn warning(all: usize, busy: &[String], grace: Option<Duration>, back: &str) -> String {
    if busy.is_empty() {
        return if all == 1 { "Its shell is idle." } else { "Their shells are idle." }.into();
    }
    let more = match busy.len().checked_sub(3) {
        Some(more @ 1..) => format!(" and {more} more"),
        _ => String::new(),
    };
    let named = busy.iter().take(3).cloned().collect::<Vec<_>>().join(", ");
    let then = match grace {
        Some(grace) => close_words(busy.len(), grace, back),
        None => format!("Closing kills {}.", if busy.len() == 1 { "it" } else { "them" }),
    };
    format!("Still running: {named}{more}. {then}")
}

/// Which of them run something, by their names.
pub(crate) async fn busy(tabs: &mut [Asked], cx: &AsyncWindowContext) -> Vec<TabId> {
    let runs = tabs.iter_mut().map(|it| (it.id, std::mem::take(&mut it.runs))).collect::<Vec<_>>();
    let look = async move {
        let runs = runs.into_iter().filter(|it| it.1.iter().any(|runs| runs()));
        runs.map(|it| it.0).collect::<Vec<_>>()
    };
    cx.background_executor().spawn(look).await
}

pub(crate) fn named(tabs: &[Asked], busy: &[TabId]) -> Vec<String> {
    tabs.iter().filter(|it| busy.contains(&it.id)).map(|it| it.name.clone()).collect()
}

/// Each asks for itself; the ones that may go.
pub(crate) async fn may_go(asked: &[Asked], cx: &mut AsyncWindowContext) -> Vec<TabId> {
    let mut going = Vec::new();
    'tabs: for tab in asked {
        for item in &tab.items {
            let Ok(may) = cx.update(|window, cx| item.may_close(window, cx)) else { return going };
            if !may.await {
                continue 'tabs;
            }
        }
        going.push(tab.id);
    }
    going
}

impl Workspace {
    pub(crate) fn asked(&self, ids: &[TabId], cx: &App) -> Vec<Asked> {
        let tabs = ids.iter().filter_map(|it| self.tabs.get(*it));
        tabs.map(|tab| self.asked_of(tab, cx)).collect()
    }

    fn asked_of(&self, tab: &Tab, cx: &App) -> Asked {
        let panes = tab.panes.leaves().into_iter().filter_map(|it| self.panes.get(&it));
        let (mut runs, mut items) = (Vec::new(), Vec::new());
        let mut has_terminal = false;
        for pane in panes {
            if let Some(terminal) = pane.terminal() {
                has_terminal = true;
                runs.push(self.host.runs(terminal, cx));
            }
            items.extend(pane.item().cloned());
        }
        Asked { id: tab.id, name: self.named_with_agent(tab), runs, items, has_terminal }
    }

    /// `Claude in “shop”`, or the tab alone.
    pub(crate) fn named_with_agent(&self, tab: &Tab) -> String {
        let mut panes = tab.panes.leaves().into_iter().filter_map(|it| self.panes.get(&it));
        match panes.find_map(|it| it.agent()) {
            Some(agent) => format!("{} in “{}”", agent.name(), tab.title()),
            None => format!("“{}”", tab.title()),
        }
    }

    /// The others in the strip, or those after a tab: what the two verbs that
    /// close several mean, and apart from them those that the strip hides.
    /// Never a pinned one.
    pub(crate) fn closable(&self, from: TabId, right: bool) -> (Vec<TabId>, Vec<TabId>) {
        let at = self.tabs.index(from).unwrap_or_default();
        let drawn = self.tabs.drawn();
        let tabs = self.tabs.iter().enumerate();
        let others = tabs.filter(|(index, tab)| tab.id != from && (!right || *index > at));
        let closable = others.filter(|(_, tab)| !tab.is_pinned()).map(|(_, tab)| tab.id);
        closable.partition(|it| drawn.contains(it))
    }

    pub(crate) fn close_others(
        &mut self,
        from: TabId,
        right: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (drawn, hidden) = self.closable(from, right);
        self.close_all(drawn, hidden, window, cx);
    }

    /// What the key for it closes: the selected tab. A pinned one says why
    /// not, and how.
    pub(crate) fn close_selected(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.selected() else { return };
        let id = tab.id;
        if !tab.is_pinned() {
            return self.close_tabs(vec![id], window, cx);
        }
        let this = cx.weak_entity();
        let unpin = move |window: &mut Window, cx: &mut App| {
            let _ = this.update(cx, |this, cx| this.set_pinned(id, false, window, cx));
        };
        let why = MenuItem::new("Pinned: unpin to close", |_, _| {}).enabled(false);
        let entries = vec![
            why.into(),
            Entry::Line,
            MenuItem::new(command::<PinTab>().when(true), unpin).into(),
        ];
        let at = self.below(id);
        self.open_menu(entries, at, window, cx);
    }

    /// Closes tabs, asking once for all of them.
    pub fn close_tabs(&mut self, ids: Vec<TabId>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_all(ids, Vec::new(), window, cx);
    }

    /// `hidden`: others that the strip doesn't draw. The question names them,
    /// and they go only by an answer of their own.
    fn close_all(
        &mut self,
        ids: Vec<TabId>,
        hidden: Vec<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if ids.is_empty() || self.asking {
            return;
        }
        if let [one] = ids[..] {
            self.tabs.reveal(one);
            self.settle(window, cx);
        }
        self.asking = true;
        let closing = cx.spawn_in(window, async move |this, cx| {
            let answer = Self::ask_for_tabs(&this, &ids, &hidden, cx).await;
            if answer.as_ref().is_none_or(|(going, _)| going.len() < ids.len()) {
                let _ = cx.update(|_, cx| stayed(cx));
            }
            if let Some((going, busy)) = answer {
                here::update(&this, cx, |this, window, cx| this.end(&going, &busy, window, cx));
            }
            let _ = this.update(cx, |this, _| this.asking = false);
        });
        closing.detach();
    }

    /// The tabs that go, and those of them that run on for a while.
    async fn ask_for_tabs(
        this: &gpui::WeakEntity<Self>,
        ids: &[TabId],
        hidden: &[TabId],
        cx: &mut AsyncWindowContext,
    ) -> Option<(Vec<TabId>, Vec<TabId>)> {
        let mut asked = this.update(cx, |this, cx| this.asked(ids, cx)).ok()?;
        let mut hidden = this.update(cx, |this, cx| this.asked(hidden, cx)).ok()?;
        let mut runs = busy(&mut asked, cx).await;
        let runs_hidden = busy(&mut hidden, cx).await;
        // The window goes with its last tab, and what still runs with it.
        let (is_last, mut ending) = this
            .read_with(cx, |this, cx| {
                let is_last = this.tabs.iter().all(|it| ids.contains(&it.id));
                (is_last, if is_last { this.ending(cx) } else { Vec::new() })
            })
            .ok()?;
        let ends = ends(&mut ending, cx).await;
        let closes = |cx: &App| if is_last { last_or_not(cx) } else { Closes::Tab };
        let mut also = cx.update(|_, cx| beside(closes(cx), cx)).ok()?;
        let shells = asked.iter().filter(|it| it.has_terminal).count();
        // Files ask for themselves, but not for what the strip hides, nor for a
        // tab that ends with them.
        let is_for_others = !hidden.is_empty() || ends.is_some();
        let count = if shells == 0 && is_for_others { asked.len() } else { shells };
        // Those would end unsaid: they are asked about whatever the person wishes.
        let wishes = this.read_with(cx, |this, cx| this.host.wishes(cx)).ok()?;
        let asks = count > 0 && (wishes.asks_always || !runs.is_empty() || is_for_others);
        if let Some(first) = asked.iter().find(|it| it.has_terminal || shells == 0).filter(|_| asks)
        {
            let (question, title) = match count {
                1 => {
                    let title = this.read_with(cx, |this, _| {
                        this.tabs.get(first.id).map(|it| it.title().to_owned())
                    });
                    (format!("Close “{}”?", title.ok()??), "Close Tab".into())
                }
                _ => (format!("Close {count} tabs?"), format!("Close {count} Tabs")),
            };
            let (back, why) = this
                .read_with(cx, |this, cx| {
                    let hidden: Vec<TabId> = hidden.iter().map(|it| it.id).collect();
                    let why = this.tabs.why_hidden(&hidden);
                    (this.key_of::<ReopenTab>(cx), why)
                })
                .ok()?;
            let graced = !runs.is_empty() && !is_last && !wishes.grace.is_zero();
            let back = back.unwrap_or_else(|| command::<ReopenTab>().title.into());
            let warning = match shells {
                0 => String::new(),
                _ => {
                    let grace = graced.then_some(wishes.grace);
                    warning(count, &named(&asked, &runs), grace, &back)
                }
            };
            let more = match hidden.len() {
                0 => String::new(),
                more => hidden_words(more, runs_hidden.len(), &why),
            };
            let detail = [warning, more].into_iter().filter(|it| !it.is_empty());
            let detail = detail.chain(ends).chain(also.take());
            let detail = detail.collect::<Vec<_>>().join("\n\n");
            let all = (!hidden.is_empty())
                .then(|| format!("Close All {} Tabs", asked.len() + hidden.len()));
            let end = graced.then(|| "End Now".to_owned());
            let answers = [Some(title), all.clone(), end.clone(), Some("Cancel".into())];
            let answers: Vec<String> = answers.into_iter().flatten().collect();
            let answer = answers.get(ask(&question, &detail, &answers, cx).await?).cloned();
            if answer == all && all.is_some() {
                asked.extend(hidden);
                runs.extend(runs_hidden);
            } else if !graced || answer == end {
                runs.clear();
            }
        }
        let ids: Vec<TabId> = asked.iter().map(|it| it.id).collect();
        let own = Some(cx.window_handle().window_id());
        let going = this.read_with(cx, |this, cx| {
            let terminals = if is_last { this.all_terminals() } else { this.terminals_of(&ids) };
            Going { closes: closes(cx), window: own, terminals }
        });
        let (tabs, window) = (this.clone(), cx.window_handle());
        let again = move |cx: &mut App| {
            let _ = window.update(cx, |_, window, cx| {
                tabs.update(cx, |this, cx| this.close_tabs(ids.clone(), window, cx))
            });
        };
        may_lose(going.ok()?, None, also, again, cx).await?;
        let going = may_go(&asked, cx).await;
        Some((going, runs))
    }

    /// The tabs that were closed a moment ago and run out their time: they end
    /// with the window. Each by its title, and what runs in it where that says
    /// something else: it is in no strip any more to be looked at.
    pub(crate) fn ending(&self, cx: &App) -> Vec<Asked> {
        let named = |tab: &Tab| {
            let runs = tab.panes.leaves().into_iter().filter_map(|id| self.panes.get(&id));
            // The person's own words, and a question may be seen by others.
            let runs = runs.filter_map(|it| {
                let words = it.command()?.split_whitespace().map(ToOwned::to_owned);
                let words = overterm_masking::arguments::mask_arguments(&words.collect::<Vec<_>>());
                Some(overterm_masking::excerpt(&words.join(" "), 60))
            });
            let title = tab.title().to_owned();
            let is_new = |it: &String| !title.to_lowercase().contains(&it.to_lowercase());
            let runs: Vec<String> = runs.filter(is_new).collect();
            if runs.is_empty() { title } else { format!("{title}: {}", runs.join(", ")) }
        };
        let tabs = self.tabs.closing().iter().map(|it| &it.tab);
        tabs.map(|tab| Asked { name: named(tab), ..self.asked_of(tab, cx) }).collect()
    }

    /// What was agreed to: `busy` run out their grace, the others end.
    pub(crate) fn end(
        &mut self,
        ids: &[TabId],
        busy: &[TabId],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let until = cx.background_executor().now() + self.host.wishes(cx).grace;
        for id in ids {
            if busy.contains(id) {
                let before = self.before(*id);
                if let Some(oldest) = self.tabs.withdraw(*id, until) {
                    self.ended(oldest, before, cx);
                }
            } else {
                self.end_tab(*id, cx);
            }
        }
        self.count_down(window, cx);
        self.settle_or_close(window, cx);
    }

    fn before(&self, id: TabId) -> Option<TabId> {
        let at = self.tabs.index(id)?.checked_sub(1)?;
        self.tabs.iter().nth(at).map(|it| it.id)
    }

    fn end_tab(&mut self, id: TabId, cx: &App) {
        let before = self.before(id);
        if let Some(tab) = self.tabs.remove(id).or_else(|| self.tabs.end_closing(id)) {
            self.ended(tab, before, cx);
        }
    }

    /// Its programs end with its panes.
    pub(crate) fn ended(&mut self, tab: Tab, after: Option<TabId>, cx: &App) {
        let closed = self.closed(&tab, after, cx);
        self.recent.push(closed);
        self.attention.remove(&tab.id);
        for pane in tab.panes.leaves() {
            self.panes.remove(&pane);
        }
    }

    /// The window goes with its last tab.
    pub(crate) fn settle_or_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.tabs.is_empty() {
            self.go(window, cx);
        } else {
            self.settle(window, cx);
        }
    }

    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.look_at_place(window, cx);
        self.host.clone().window_goes(self, cx);
        crate::files::note_unsaved(self.id, false, cx);
        window.remove_window();
    }

    /// A shell ended by itself, or was made to, or the person said yes to its end
    /// already: nothing is asked. Its pane goes, and with a tab's last one the
    /// tab.
    pub fn pane_ended(&mut self, id: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.of_pane(id).map(|it| it.id) else { return };
        let split = self.tabs.live_mut(tab).filter(|it| it.is_split());
        if let Some(split) = split {
            split.without(id);
            let rest = split.focused;
            self.panes.remove(&id);
            self.retitle(rest, window, cx);
        } else {
            self.end_tab(tab, cx);
        }
        // It asks nothing for itself, but the window would take with it what runs
        // out its time.
        let is_last = self.tabs.is_empty() && !self.asking;
        match is_last && !self.tabs.closing().is_empty() {
            true => self.ask_for_the_closed(window, cx),
            false => self.settle_or_close(window, cx),
        }
    }

    /// No tab is left but those that were closed a moment ago: the window goes,
    /// or they are back in it.
    fn ask_for_the_closed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.asking = true;
        let mut ending = self.ending(cx);
        let asking = cx.spawn_in(window, async move |this, cx| {
            let goes = match ends(&mut ending, cx).await {
                Some(says) => {
                    let back = if ending.len() == 1 { "Bring It Back" } else { "Bring Them Back" };
                    let answers = ["Close Window".into(), back.into()];
                    ask("Close the window?", &says, &answers, cx).await.is_some()
                }
                None => true,
            };
            here::update(&this, cx, |this, window, cx| {
                this.asking = false;
                let closed: Vec<TabId> =
                    this.tabs.closing().iter().filter(|_| !goes).map(|it| it.tab.id).collect();
                closed.into_iter().for_each(|it| this.bring_back(it, window, cx));
                // Their time may be out by now, and then there is nothing left.
                this.settle_or_close(window, cx);
            });
        });
        asking.detach();
        cx.notify();
    }

    /// Closes a pane, having asked where something still runs in it; a tab's
    /// only one is the tab.
    pub(crate) fn close_pane(&mut self, id: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        if !self.tabs.of_pane(id).is_some_and(Tab::is_split) {
            return self.close_selected(window, cx);
        }
        let Some(pane) = self.panes.get(&id).filter(|_| !self.asking) else { return };
        let runs = pane.terminal().map(|it| self.host.runs(it, cx));
        let item = pane.item().cloned();
        let title = self.tabs.of_pane(id).map(|it| it.title().to_owned()).unwrap_or_default();
        let terminal = pane.terminal().map(|it| (it.clone(), title));
        let (this, handle) = (cx.weak_entity(), window.window_handle());
        let again = move |cx: &mut App| {
            let _ = handle.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| this.close_pane(id, window, cx))
            });
        };
        self.asking = true;
        let closing = cx.spawn_in(window, async move |this, cx| {
            let window = Some(cx.window_handle().window_id());
            let terminals = terminal.into_iter().collect();
            let going = Going { closes: Closes::Pane, window, terminals };
            if ask_for_pane(runs, item, going, again, cx).await.is_some() {
                here::update(&this, cx, |this, window, cx| this.pane_ended(id, window, cx));
            }
            let _ = this.update(cx, |this, _| this.asking = false);
        });
        closing.detach();
    }

    /// Ends the closed tabs as their time runs out, and has the strip count
    /// for them.
    pub(crate) fn count_down(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.grace.is_some() || self.tabs.closing().is_empty() {
            return;
        }
        self.grace = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let left = this.update(cx, |this, cx| {
                    let now = cx.background_executor().now();
                    let over = this.tabs.closing().iter().filter(|it| it.until <= now);
                    for id in over.map(|it| it.tab.id).collect::<Vec<_>>() {
                        this.end_tab(id, cx);
                    }
                    cx.notify();
                    !this.tabs.closing().is_empty()
                });
                if !left.unwrap_or(false) {
                    break;
                }
            }
            let _ = this.update(cx, |this, _| this.grace = None);
        }));
    }

    /// Before its time is out.
    pub(crate) fn end_closing(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.end_tab(id, cx);
        cx.notify();
    }

    pub(crate) fn bring_back(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        self.tabs.bring_back(id);
        self.settle(window, cx);
    }

    pub(crate) fn can_reopen(&self) -> bool {
        !self.tabs.closing().is_empty() || !self.recent.is_empty()
    }

    /// The tab closed last: the same one while it still runs, else a new one
    /// in its folders and its place, with what was printed in it.
    pub fn reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.closing().last().map(|it| it.tab.id) {
            return self.bring_back(id, window, cx);
        }
        let Some(closed) = self.recent.pop() else { return };
        let is_there = |it: &TabId| self.tabs.index(*it).is_some();
        let last = || self.tabs.iter().last().map(|it| it.id);
        let after = closed.after.filter(is_there).or_else(last);
        if let Some((pane, _)) = closed.tab.file.as_ref().and_then(|it| self.pane_with(it, cx)) {
            // Opened again by other means.
            return self.go_to_pane(pane, window, cx);
        }
        let tab = self.opened(&closed.tab, window, cx);
        // Where it was, not where a new one would be.
        let focused = self.tabs.focused_group().map(|it| it.id);
        let placement = focused.map_or(Placement::Loose, Placement::Join);
        let id = self.add_tab(tab, placement, after, window, cx);
        let open = closed.group.and_then(|it| self.tabs.group(it));
        if let Some(group) =
            open.filter(|it| !it.is_collapsed() && !it.is_stashed()).map(|it| it.id)
        {
            self.tabs.add_to_group(&[id], group);
        }
        self.settle(window, cx);
    }

    /// Closes the window, having asked. The app ends with its last one, which can wait for
    /// the agents too.
    pub fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.asking {
            return;
        }
        self.asking = true;
        let closing = cx.spawn_in(window, async move |this, cx| {
            let answer = Self::ask_for_window(&this, cx).await;
            if answer == Some(Answer::Closes) {
                here::update(&this, cx, |this, window, cx| this.go(window, cx));
            }
            let _ = this.update(cx, |this, _| this.asking = false);
            if answer.is_none() {
                let _ = cx.update(|_, cx| stayed(cx));
            }
            if answer == Some(Answer::Waits) {
                let _ = cx.update(|_, cx| cx.defer(quit_when_done));
            }
        });
        closing.detach();
    }

    async fn ask_for_window(
        this: &gpui::WeakEntity<Self>,
        cx: &mut AsyncWindowContext,
    ) -> Option<Answer> {
        let (mut asked, mut ending, wishes) = this
            .update(cx, |this, cx| {
                let ids: Vec<TabId> = this.tabs.iter().map(|it| it.id).collect();
                (this.asked(&ids, cx), this.ending(cx), this.host.wishes(cx))
            })
            .ok()?;
        let runs = busy(&mut asked, cx).await;
        let ends = ends(&mut ending, cx).await;
        // One that waits already isn't offered to.
        let closes = cx.update(|_, cx| (last_or_not(cx), quits_when_done(cx))).ok()?;
        let mut also = cx.update(|_, cx| beside(closes.0, cx)).ok()?;
        let turns = match closes {
            (Closes::App, false) => read_agents(cx).await.question(0),
            _ => None,
        };
        let count = asked.len();
        let shells = asked.iter().filter(|it| it.has_terminal).count();
        let asks = shells > 0 && (wishes.asks_always || !runs.is_empty());
        if asks || ends.is_some() || turns.is_some() {
            let question = match count {
                1 => "Close the window?".to_owned(),
                _ => format!("Close the window and its {count} tabs?"),
            };
            // Files alone have no shell that could be idle.
            let still = (shells > 0).then(|| warning(shells, &named(&asked, &runs), None, ""));
            let waits = turns.is_some().then(|| "Quit When Agents Finish".to_owned());
            let is_offered = waits.is_some();
            let detail = turns.into_iter().chain(still).chain(ends).chain(also.take());
            let detail = detail.collect::<Vec<_>>();
            let answers = waits.into_iter().chain(["Close Window".into(), "Cancel".into()]);
            let answers: Vec<String> = answers.collect();
            let answer = ask(&question, &detail.join("\n\n"), &answers, cx).await?;
            if is_offered && answer == 0 {
                return Some(Answer::Waits);
            }
        }
        let own = Some(cx.window_handle().window_id());
        let going = this.read_with(cx, |this, cx| Going {
            closes: last_or_not(cx),
            window: own,
            terminals: this.all_terminals(),
        });
        let (closed, window) = (this.clone(), cx.window_handle());
        let again = move |cx: &mut App| {
            let _ = window.update(cx, |_, window, cx| {
                closed.update(cx, |this, cx| this.close_window(window, cx))
            });
        };
        may_lose(going.ok()?, None, also, again, cx).await?;
        (may_go(&asked, cx).await.len() == count).then_some(Answer::Closes)
    }
}

/// What the person wants of a window that he closes.
#[derive(PartialEq)]
enum Answer {
    Closes,
    /// The app is to end once the agents have finished, and the window stays until then.
    Waits,
}

/// What a window's close is: the app ends with its last.
fn last_or_not(cx: &App) -> Closes {
    if cx.windows().len() > 1 { Closes::Window } else { Closes::App }
}

/// What there is to say of the tabs that were closed a moment ago, where
/// something still runs in one.
pub(crate) async fn ends(ending: &mut [Asked], cx: &AsyncWindowContext) -> Option<String> {
    let runs = busy(ending, cx).await;
    let names = named(ending, &runs);
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    Some(ending_words(&names)).filter(|it| !it.is_empty())
}

/// None when it stays.
async fn ask_for_pane(
    runs: Option<Runs>,
    item: Option<Rc<dyn Item>>,
    going: Going,
    again: impl Fn(&mut App) + 'static,
    cx: &mut AsyncWindowContext,
) -> Option<()> {
    let busy = match runs {
        Some(runs) => cx.background_executor().spawn(async move { runs() }).await,
        None => false,
    };
    if busy {
        let detail = "Something is still running in it. Closing kills it.";
        ask("Close this pane?", detail, &["Close Pane".into(), "Cancel".into()], cx).await?;
    }
    may_lose(going, None, None, again, cx).await?;
    let Some(item) = item else { return Some(()) };
    let may = cx.update(|window, cx| item.may_close(window, cx)).ok()?;
    may.await.then_some(())
}

/// Which of the answers it is, None for the last, which is Cancel.
pub async fn ask(
    question: &str,
    detail: &str,
    answers: &[String],
    cx: &mut AsyncWindowContext,
) -> Option<usize> {
    let mut buttons: Vec<PromptButton> = answers.iter().map(|it| it.as_str().into()).collect();
    // Escape's, whatever it is called.
    if let [_, .., last] = &mut buttons[..] {
        *last = PromptButton::cancel(last.label().clone());
    }
    let answer = cx.update(|window, cx| {
        window.prompt(PromptLevel::Warning, question, Some(detail), &buttons, cx)
    });
    answer.ok()?.await.ok().filter(|it| it + 1 < answers.len())
}

/// Every window of the app that has tabs.
pub fn windows(cx: &App) -> Vec<WindowHandle<Workspace>> {
    cx.windows().iter().filter_map(AnyWindowHandle::downcast::<Workspace>).collect()
}

/// The one that a pane is in by now: it can go to another.
pub fn window_of(pane: PaneId, cx: &App) -> Option<WindowHandle<Workspace>> {
    let has = |it: &Workspace| it.panes.contains_key(&pane);
    windows(cx).into_iter().find(|it| it.read(cx).is_ok_and(has))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_still_runs_is_named() {
        let names = |count: usize| (1..=count).map(|it| format!("“{it}”")).collect::<Vec<_>>();
        let half = Some(Duration::from_secs(30));
        assert_eq!(warning(1, &[], half, ""), "Its shell is idle.");
        assert_eq!(warning(2, &[], None, ""), "Their shells are idle.");
        let said = warning(2, &names(1), None, "");
        assert_eq!(said, "Still running: “1”. Closing kills it.");
        let said = warning(9, &names(5), None, "");
        assert_eq!(said, "Still running: “1”, “2”, “3” and 2 more. Closing kills them.");
        let said = warning(1, &names(1), half, "⇧⌘T");
        assert!(said.starts_with("Still running: “1”. It keeps running for 30 seconds: ⇧⌘T"));
    }
}
