//! An agent's question on the notice of its tab, and the person's answer to it there.
//!
//! The question is read off the agent's screen before the person is told of the tab,
//! and read again for as long as the notice stands: one that was answered, or gave way
//! to another, takes its notice with it. An answer goes the one way that all of them go
//! ([`Workspace::answer_agent`]). Where it wasn't taken the pane is opened, and the
//! window says why: he is at another program, and would never know.

use std::time::Duration;

use gpui::{App, Context, Entity, EntityId, Task, WindowHandle};
use overterm_agents::attention::Source;
use overterm_agents::card::Agent;
use overterm_agents::question::Asks;
use overterm_agents::screen::Screen;
use overterm_layout::{Mark, PaneId, TabId};
use overterm_notify::{About, NoticeId, Press, Pressed};
use overterm_terminal::TerminalPane;
use overterm_window::{Answered, Corner, Workspace, go_to_tab, waits, window_of, windows};

use super::{Shown, Told, in_front};
use crate::APP;

/// An agent says that it asks a moment before it has drawn what.
const DRAWN: Duration = Duration::from_millis(300);
/// After so many looks that found no question there is none: it waits for words.
const DRAWN_BY: usize = 3;
/// How often the screen is looked at while the notice stands.
const EVERY: Duration = Duration::from_millis(1_500);
/// A screen may be read while it is drawn anew. What so many looks don't find has gone.
const GONE_BY: usize = 2;

const TOO_LATE: &str = "That question is gone by now. Nothing was answered.";
const SWITCHED_OFF: &str = "Answers from notifications are switched off. Nothing was answered.";

/// An agent that waits, and what the person was told of it.
pub(super) struct Asked {
    pane: PaneId,
    agent: Agent,
    /// So much its terminal had printed as it was read last, and what stood there.
    printed: Option<(EntityId, u64)>,
    asks: Asks,
    said: Said,
    /// So many looks after another found neither that nor anything certain.
    missed: usize,
    _looking: Task<()>,
}

/// What the notice says that the agent asks.
enum Said {
    /// Nobody was told yet.
    NotYet,
    /// This, on the notice of that name; in a window's corner without one.
    This(Asks, Option<NoticeId>),
    /// It was answered, or has gone. The next one is news.
    Over,
}

/// The agent that a tab waits with, in its pane. What waits for a word elsewhere (a
/// write of Overterm's own tools, the clipboard) isn't answered there.
fn asker(tab: TabId, cx: &App) -> Option<(PaneId, Agent, Entity<TerminalPane>)> {
    let it = waits(cx).into_iter().find(|it| it.tab == tab)?;
    let is_the_agents = matches!(it.attention.from(), None | Some(Source::Hook | Source::Screen));
    let waits = it.attention.mark() == Mark::Waiting && is_the_agents;
    let (agent, terminal) = (it.agent?, it.terminal?);
    waits.then_some((it.pane, agent, terminal))
}

fn is_same(one: &Asks, other: &Asks) -> bool {
    match (one, other) {
        (Asks::Question(one), Asks::Question(other)) => one.is(other),
        (one, other) => one == other,
    }
}

impl Told {
    /// There is news of a tab. What its agent asks is read before he is told.
    pub(super) fn begins(&mut self, tab: TabId, cx: &mut Context<Self>) {
        self.asked.remove(&tab);
        if !self.looks_at(tab, Said::NotYet, DRAWN, cx) {
            self.tell(tab, None, cx);
        }
    }

    /// Looks at the screen of the agent that a tab waits with, if there is one.
    fn looks_at(
        &mut self,
        tab: TabId,
        said: Said,
        first: Duration,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((pane, agent, _)) = asker(tab, cx) else { return false };
        let looking = cx.spawn(async move |this, cx| {
            let mut wait = first;
            loop {
                cx.background_executor().timer(wait).await;
                let look = this.update(cx, |this, cx| this.look_at(tab, cx));
                let Ok(Some(look)) = look else { return };
                // Not on the thread that draws.
                let asks = cx.background_executor().spawn(async move { look() }).await;
                let next = this.update(cx, |this, cx| this.finds(tab, asks, cx));
                let Ok(Some(next)) = next else { return };
                wait = next;
            }
        });
        let (printed, asks, missed) = (None, Asks::Nothing, 0);
        let asked = Asked { pane, agent, printed, asks, said, missed, _looking: looking };
        self.asked.insert(tab, asked);
        true
    }

    /// What reads the screen, where something was printed since.
    fn look_at(
        &mut self,
        tab: TabId,
        cx: &mut Context<Self>,
    ) -> Option<Box<dyn FnOnce() -> Asks + Send>> {
        let Some((pane, agent, terminal)) = asker(tab, cx) else {
            // Something else waits there, in front of the agent.
            self.asked.remove(&tab);
            self.tell(tab, None, cx);
            return None;
        };
        let asked = self.asked.get_mut(&tab)?;
        (asked.pane, asked.agent) = (pane, agent);
        let printed = Some((terminal.entity_id(), terminal.read(cx).prints()));
        if std::mem::replace(&mut asked.printed, printed) == printed {
            let asks = asked.asks.clone();
            return Some(Box::new(move || asks));
        }
        let shows = terminal.read(cx).shows();
        Some(Box::new(move || {
            let (text, columns) = shows();
            Screen::new(&text, columns).asks()
        }))
    }

    /// The agent asks this by now. How long until the next look; none is needed where
    /// nobody was to be told.
    fn finds(&mut self, tab: TabId, asks: Asks, cx: &mut Context<Self>) -> Option<Duration> {
        let asked = self.asked.get_mut(&tab)?;
        asked.asks = asks.clone();
        asked.missed += 1;
        match (&asked.said, &asks) {
            (Said::This(said, _), asks) if is_same(said, asks) => {
                asked.missed = 0;
                Some(EVERY)
            }
            (_, Asks::Question(_) | Asks::Permission(_)) => self.tells_what(tab, asks, cx),
            (Said::NotYet, _) if asked.missed < DRAWN_BY => Some(DRAWN),
            (Said::This(..), _) if asked.missed < GONE_BY => Some(EVERY),
            // A dialog is there now that takes no words.
            (Said::NotYet, _) | (Said::This(Asks::Nothing, _), _) => self.tells_what(tab, asks, cx),
            (Said::This(Asks::Question(_) | Asks::Permission(_), _), _) => {
                asked.said = Said::Over;
                let orders = self.notices.answered(tab);
                self.does(orders, cx);
                self.corner_goes(|it| it == tab, cx);
                Some(EVERY)
            }
            _ => Some(EVERY),
        }
    }

    fn tells_what(&mut self, tab: TabId, asks: Asks, cx: &mut Context<Self>) -> Option<Duration> {
        let agent = self.asked.get(&tab)?.agent;
        let shown = self.tell(tab, Some((agent, &asks)), cx);
        let asked = self.asked.get_mut(&tab)?;
        asked.missed = 0;
        let notice = match (shown, &asked.said) {
            (Shown::Notice(id), _) => Some(id),
            // In the same words, on the one that stands.
            (Shown::Nothing, Said::This(_, id)) => id.clone(),
            (Shown::InWindow, _) => None,
            (Shown::Nothing, _) => {
                self.asked.remove(&tab);
                return None;
            }
        };
        asked.said = Said::This(asks, notice);
        Some(EVERY)
    }

    /// The person pressed a notice.
    pub(super) fn pressed(&mut self, pressed: Pressed, cx: &mut Context<Self>) {
        let Pressed { about, notice, press, is_late } = pressed;
        if matches!(&about, Some(About::App(name)) if name.starts_with(crate::usage::NOTICES)) {
            return cx.defer(crate::usage::show);
        }
        let tab = about.as_ref().and_then(About::tab);
        match (tab, press) {
            (Some(tab), press @ (Press::Choice(_) | Press::Reply(_))) => {
                self.answer(tab, &notice, press, cx);
            }
            (tab, _) => cx.defer(move |cx| lead_to(tab, is_late.then_some(TOO_LATE), cx)),
        }
    }

    fn answer(&mut self, tab: TabId, notice: &NoticeId, press: Press, cx: &mut Context<Self>) {
        let is_it = |it: &Asked| matches!(&it.said, Said::This(_, Some(id)) if id == notice);
        // Since it was shown.
        let is_off = !self.settings.answers || !self.settings.says_what;
        let asked = self.asked.remove(&tab).filter(is_it);
        let Some(asked) = asked.filter(|_| !is_off) else {
            let why = if is_off { SWITCHED_OFF } else { TOO_LATE };
            return cx.defer(move |cx| lead_to(Some(tab), Some(why), cx));
        };
        let pane = asked.pane;
        let goes = |it: &mut Workspace, cx: &mut Context<Workspace>| match (press, asked.said) {
            (Press::Choice(number), Said::This(Asks::Question(question), _)) => {
                // Its yes was only offered where all that it is about was shown.
                let is_yes = question.allow_once().is_some_and(|it| it.number == number);
                let shown = if is_yes { question.about.len() } else { 0 };
                it.answer_agent(pane, &question, number, shown, cx)
            }
            (Press::Reply(words), _) => it.reply(pane, &words, cx),
            _ => Task::ready(Answered::Changed),
        };
        let window = window_of(pane, cx);
        let task = window.and_then(|it| it.update(cx, |it, _, cx| goes(it, cx)).ok());
        cx.spawn(async move |this, cx| {
            let answered = match task {
                Some(task) => task.await,
                None => Answered::Gone,
            };
            let _ = this.update(cx, |this, cx| match answered.says() {
                Some(why) => cx.defer(move |cx| lead_to(Some(tab), Some(why), cx)),
                // The next question may stand there, with no other word of it.
                None if !this.asked.contains_key(&tab) => {
                    this.looks_at(tab, Said::Over, EVERY, cx);
                }
                None => {}
            });
        })
        .detach();
    }
}

/// To what a notice was about, and what became of the answer that was given there.
fn lead_to(tab: Option<TabId>, says: Option<&'static str>, cx: &mut App) {
    match tab {
        Some(tab) => go_to_tab(tab, cx),
        None => cx.activate(true),
    }
    let Some(words) = says else { return };
    let title = |it: &WindowHandle<Workspace>| {
        let workspace = it.read(cx).ok()?;
        Some((*it, workspace.tabs().get(tab?)?.title().to_owned()))
    };
    let of_tab = windows(cx).iter().find_map(title);
    let front = || Some((in_front(cx).or_else(|| windows(cx).pop())?, APP.name.to_owned()));
    let Some((window, title)) = of_tab.or_else(front) else { return };
    let corner = Corner { title: title.into(), words: words.into(), open: None };
    let _ = window.update(cx, |it, window, cx| {
        it.show_corner(corner, |_, _, _| {}, window, cx);
    });
}
