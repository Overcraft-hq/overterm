//! What a tab has to tell the person, and for how long. Its terminal says some
//! of it, others the rest: an agent's hooks, a question on its screen, a write
//! that waits for a yes. All of it goes through one [`Attention`] for each tab,
//! which knows whose word is the most urgent and when it is over. What is drawn
//! everywhere is the tab's `Activity`; it is written here and nowhere else.
//!
//! Some agents give no sign that they ask. Their screens are read, which costs
//! no program and no file: the text is in memory. It is done while such an agent
//! runs in a pane that nobody looks at, and only when that has printed something.

use std::time::Instant;

use gpui::{Context, Window};
use overterm_agents::attention::{Attention, Event, Listening, Mark, Source};
use overterm_agents::card::Agent;
use overterm_agents::question::Asks;
use overterm_agents::watch::{EVERY, is_read};
use overterm_layout::{Activity, PaneId, Tab, TabId};

use crate::pane::{Moment, Pane, Wishes};
use crate::wanted::known;
use crate::workspace::Workspace;

/// What a pane's screen asked when it was read last.
pub(crate) struct Looked {
    /// So much was printed by then.
    prints: u64,
    pub asks: Asks,
}

/// The agent of a tab, the first of its panes'. What nobody can tell isn't given as none.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Standing {
    pub agent: Option<Agent>,
    /// Else one may run there all the same.
    pub knows_agent: bool,
    /// Since when it waits for the person.
    pub waiting: Option<Instant>,
    pub knows_waiting: bool,
}

impl Workspace {
    fn attend<R>(
        &mut self,
        id: TabId,
        change: impl FnOnce(&mut Attention) -> R,
        cx: &mut Context<Self>,
    ) -> Option<R> {
        let tab = self.tabs.live_mut(id)?;
        let attention = self.attention.entry(id).or_default();
        let answer = change(attention);
        let activity = Activity::shown(
            attention.mark(),
            attention.words(),
            attention.waiting_since(),
            attention.working_since().map(|since| (since, attention.percent())),
        );
        if tab.activity != activity {
            tab.activity = activity;
            cx.notify();
        }
        Some(answer)
    }

    /// Whether the person has it before him.
    fn is_seen(&self, id: TabId, window: &Window) -> bool {
        let is_front = self.page.is_none() && self.tabs.selected_id() == Some(id);
        is_front && window.is_window_active()
    }

    /// A pane's terminal said something that may put a mark on its tab.
    pub(crate) fn hears(
        &mut self,
        pane: PaneId,
        event: Event,
        window: &Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(it) = self.panes.get_mut(&pane) {
            // An agent that says so much says too when it asks.
            it.gives_signs |= !matches!(event, Event::Bell | Event::CommandEnded { .. });
        }
        // It goes on: what its screen asked was answered.
        if matches!(event, Event::Working(_)) {
            self.unlook(pane, window, cx);
        }
        let Some(id) = self.tabs.of_pane(pane).map(|it| it.id) else { return };
        let (visible, now) = (self.is_seen(id, window), now(cx));
        let Wishes { bell, long_command, .. } = self.host.wishes(cx);
        let how = Listening { visible, long_command, bell_marks: bell.marks };
        let is_muted = self.tabs.get(id).is_some_and(|it| it.muted);
        if event == Event::Bell && bell.sounds && visible && !is_muted {
            self.host.rings(window);
        }
        let was_working = self.attention.get(&id).is_some_and(Attention::is_working);
        let is_over = event.ends_a_turn(was_working);
        self.by(pane, id, |it| it.hear(event, how, now), cx);
        if is_over {
            self.agent_is_at(Moment::TurnEnded, pane, cx);
        }
    }

    /// Says so of the agent in a pane, if one runs there and its folder is known.
    pub(crate) fn agent_is_at(&self, moment: Moment, pane: PaneId, cx: &mut Context<Self>) {
        let Some(it) = self.panes.get(&pane) else { return };
        if let (Some(agent), Some(folder)) = (it.agent(), it.directory.clone()) {
            self.host.clone().agent_is_at(moment, known(agent), &folder, cx);
        }
    }

    /// Somebody else than its terminal has something to say of a pane: that it
    /// waits, has failed, is done. `words` are drawn as they are, so they have
    /// been through `overterm_agents::shown`. Whether it is news to the person.
    pub fn tell(
        &mut self,
        pane: PaneId,
        from: Source,
        mark: Mark,
        words: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(id) = self.tabs.of_pane(pane).map(|it| it.id) else { return false };
        let (is_seen, now) = (self.is_seen(id, window), now(cx));
        self.by(pane, id, |it| it.tell(from, mark, words, is_seen, now), cx) == Some(true)
    }

    /// What `from` said of it doesn't hold any more.
    pub fn tell_no_more(&mut self, pane: PaneId, from: Source, cx: &mut Context<Self>) {
        if let Some(id) = self.tabs.of_pane(pane).map(|it| it.id) {
            self.attend(id, |it| it.over(from), cx);
        }
    }

    /// The same as [`attend`](Self::attend), and what is new of the tab is this
    /// pane's.
    fn by<R>(
        &mut self,
        pane: PaneId,
        id: TabId,
        change: impl FnOnce(&mut Attention) -> R,
        cx: &mut Context<Self>,
    ) -> Option<R> {
        let before = self.tabs.live_mut(id)?.activity.clone();
        let answer = self.attend(id, change, cx);
        let tab = self.tabs.live_mut(id)?;
        if tab.activity != before {
            tab.said_by = Some(pane);
        }
        answer
    }

    /// You look at the tab in front: it has nothing to tell you any more.
    pub(crate) fn see(&mut self, cx: &mut Context<Self>) {
        if self.page.is_none()
            && let Some(id) = self.tabs.selected_id()
        {
            self.look_at(id, cx);
        }
    }

    pub(crate) fn look_at(&mut self, id: TabId, cx: &mut Context<Self>) {
        self.attend(id, Attention::look, cx);
    }

    pub(crate) fn mark_unread(&mut self, id: TabId, cx: &mut Context<Self>) {
        let now = now(cx);
        self.attend(id, |it| it.mark_unread(now), cx);
    }

    /// What each tab has to say, for lists of what waits.
    pub fn attention(&self, tab: TabId) -> Option<&Attention> {
        self.attention.get(&tab)
    }

    /// What is known of the agent in a tab, for who tells of it elsewhere.
    pub fn standing(&self, tab: TabId) -> Standing {
        let panes = self.tabs.get(tab).map(|it| it.panes.leaves()).unwrap_or_default();
        let panes = panes.into_iter().filter_map(|it| self.panes.get(&it));
        let terminals: Vec<&Pane> = panes.filter(|it| it.terminal().is_some()).collect();
        let agent = terminals.iter().find_map(|it| it.agent()).map(known);
        // A shell that doesn't say where it is doesn't say what it runs either.
        let knows_agent = agent.is_some() || terminals.iter().all(|it| it.says_where);
        let waiting = self.attention(tab).and_then(Attention::waiting_since);
        let would_say = |it: &&Pane| it.agent().is_none() || it.gives_signs || it.looked.is_some();
        let knows_waiting = waiting.is_some() || knows_agent && terminals.iter().all(would_say);
        Standing { agent, knows_agent, waiting, knows_waiting }
    }

    /// How many of its tabs have an agent in the middle of a turn. One that waits for the
    /// person works for nobody, and one that is stopped does nothing.
    pub fn turns(&self) -> usize {
        let is_turn = |tab: &&Tab| {
            let works = |it: &Attention| it.is_working() && it.mark() != Mark::Waiting;
            self.attention(tab.id).is_some_and(works)
                && self.standing(tab.id).agent.is_some()
                && !self.is_suspended(tab)
        };
        self.tabs.iter().filter(is_turn).count()
    }

    // Agents that give no sign.

    /// Looks at their screens, while there are such agents.
    pub(crate) fn watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.watching.is_some() || !self.panes.values().any(Pane::is_watched) {
            return;
        }
        self.watching = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(EVERY).await;
                let looks = overterm_field::here::update(&this, cx, |this, window, cx| {
                    let looks = this.looks(window, cx);
                    if looks.is_none() {
                        this.watching = None;
                    }
                    looks
                });
                let Some(Some(looks)) = looks else { return };
                // Not on the thread that draws.
                let read = async move {
                    let read = |(pane, prints, read): (PaneId, u64, Read)| (pane, prints, read());
                    looks.into_iter().map(read).collect::<Vec<_>>()
                };
                let read = cx.background_executor().spawn(read).await;
                let done = overterm_field::here::update(&this, cx, |this, window, cx| {
                    this.looked(read, window, cx);
                });
                if done.is_none() {
                    return;
                }
            }
        }));
    }

    /// The panes whose screens are to be read now, each that has printed since.
    /// None when there is no agent any more that has to be watched.
    fn looks(&self, window: &Window, cx: &Context<Self>) -> Option<Vec<(PaneId, u64, Read)>> {
        let mut looks = Vec::new();
        let mut is_watched = false;
        for (id, pane) in &self.panes {
            let Some(tab) = self.tabs.of_pane(*id).map(|it| it.id) else { continue };
            is_watched |= pane.is_watched();
            let has_asked = pane.looked.as_ref().is_some_and(|it| it.asks.says().is_some());
            if !is_read(
                pane.agent().is_some(),
                pane.gives_signs,
                self.is_seen(tab, window),
                has_asked,
            ) {
                continue;
            }
            let Some(terminal) = pane.terminal() else { continue };
            let terminal = terminal.read(cx);
            let prints = terminal.prints();
            if pane.looked.as_ref().is_none_or(|it| it.prints != prints) {
                looks.push((*id, prints, Box::new(asks(terminal.shows())) as Read));
            }
        }
        is_watched.then_some(looks)
    }

    fn looked(&mut self, read: Vec<(PaneId, u64, Asks)>, window: &Window, cx: &mut Context<Self>) {
        let mut tabs = Vec::new();
        for (id, prints, asks) in read {
            let Some(pane) = self.panes.get_mut(&id) else { continue };
            pane.looked = Some(Looked { prints, asks });
            tabs.extend(self.tabs.of_pane(id).map(|it| it.id));
        }
        tabs.dedup();
        for id in tabs {
            self.say_what_is_asked(id, window, cx);
        }
    }

    /// The first of its panes that asks speaks for the tab.
    fn say_what_is_asked(&mut self, id: TabId, window: &Window, cx: &mut Context<Self>) {
        let panes = self.tabs.get(id).map(|it| it.panes.leaves()).unwrap_or_default();
        let asks = panes.into_iter().find_map(|id| {
            let looked = self.panes.get(&id)?.looked.as_ref()?;
            looked.asks.says().map(|_| (id, looked.asks.clone()))
        });
        let (is_seen, now) = (self.is_seen(id, window), now(cx));
        match asks {
            Some((pane, asks)) => drop(self.by(pane, id, |it| it.read(&asks, is_seen, now), cx)),
            None => drop(self.attend(id, |it| it.over(Source::Screen), cx)),
        }
    }

    /// Another program begins in a pane, or what ran there has ended: what its
    /// screen asked is over.
    pub(crate) fn forget_looked(&mut self, id: PaneId, window: &Window, cx: &mut Context<Self>) {
        if let Some(pane) = self.panes.get_mut(&id) {
            pane.gives_signs = false;
        }
        self.unlook(id, window, cx);
    }

    fn unlook(&mut self, id: PaneId, window: &Window, cx: &mut Context<Self>) {
        let looked = self.panes.get_mut(&id).and_then(|it| it.looked.take());
        let had = looked.is_some_and(|it| it.asks.says().is_some());
        if let Some(tab) = self.tabs.of_pane(id).map(|it| it.id).filter(|_| had) {
            self.say_what_is_asked(tab, window, cx);
        }
    }
}

pub(crate) type Read = Box<dyn FnOnce() -> Asks + Send>;

/// What a screen asks, once somebody reads it.
pub(crate) fn asks(
    shows: impl FnOnce() -> (String, usize) + Send + 'static,
) -> impl FnOnce() -> Asks + Send + 'static {
    move || {
        let (text, columns) = shows();
        overterm_agents::screen::Screen::new(&text, columns).asks()
    }
}

impl Pane {
    /// Whether an agent runs in it that may ask without a sign.
    fn is_watched(&self) -> bool {
        let has_asked = self.looked.as_ref().is_some_and(|it| it.asks.says().is_some());
        has_asked || self.agent().is_some() && !self.gives_signs
    }
}

fn now(cx: &Context<Workspace>) -> Instant {
    cx.background_executor().now()
}
