//! The cards, as long as they are on screen.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use gpui::{
    AnyView, AnyWindowHandle, App, Context, Entity, EntityId, FocusHandle, Focusable as _,
    ScrollHandle, Subscription, Task, WeakEntity, Window, prelude::*,
};
use overterm_agents::attention::{Mark, Source};
use overterm_agents::inbox::{Answer, Inbox as Cards, Key, Offer, Tab};
use overterm_agents::screen::Screen;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_layout::{PaneId, TabId};
use overterm_window::{
    About, Answered, ChromeTheme, Front, Icon, Panel, Stands, Waits, Workspace, go_to_tab, waits,
    windows,
};

use crate::asked::{Asked, WasAnswered, give};

/// How often the screens of those that wait are looked at: a question may be
/// answered in its tab, and the next one opens with no word of it.
const EVERY: Duration = Duration::from_millis(1_500);
/// So many lines of what a question is about are there at first.
pub(crate) const FIRST: usize = 12;

pub static INBOX: About = About {
    id: "inbox",
    name: "Inbox",
    icon: Icon::INBOX,
    key: Some(("cmd-i", "ctrl-shift-x i")),
    stands: Stands::Right,
    commands: &[],
};

/// The list as a window has it.
pub struct Inbox(pub(crate) Entity<List>);

impl Inbox {
    pub fn new(cx: &mut Context<Workspace>) -> Self {
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| List::new(workspace, cx)))
    }

    /// The same, where the cards of what an agent left running have a button that
    /// does this, in the window that the list is in.
    pub fn showing(
        left_behind: impl Fn(TabId, &mut Window, &mut App) + 'static,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let this = Self::new(cx);
        this.0.update(cx, |it, _| it.left_behind = Some(Rc::new(left_behind)));
        this
    }

    /// The cards of what fails in a cluster have a button that does this, in the window that
    /// the list is in.
    pub fn asking(
        self,
        why: impl Fn(TabId, &mut Window, &mut App) + 'static,
        cx: &mut Context<Workspace>,
    ) -> Self {
        self.0.update(cx, |it, _| it.asks_why = Some(Rc::new(why)));
        self
    }

    /// The cards of a branch whose CI went red have Show Log, which does `log`, and Ask
    /// Agent to Fix It, which does `fix`, in the window that the list is in.
    pub fn mending(
        self,
        log: impl Fn(TabId, &mut Window, &mut App) + 'static,
        fix: impl Fn(TabId, &mut Window, &mut App) + 'static,
        cx: &mut Context<Workspace>,
    ) -> Self {
        self.0.update(cx, |it, _| it.mends = Some((Rc::new(log), Rc::new(fix))));
        self
    }
}

impl Panel for Inbox {
    fn about(&self) -> &'static About {
        &INBOX
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, window: &mut Window, cx: &mut App) {
        let own = window.window_handle();
        self.0.update(cx, |it, cx| {
            it.window = Some(own);
            it.set_shown(shown, cx);
        });
    }

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            it.beside.values().for_each(|it| it.color(theme, cx));
            cx.notify();
        });
    }
}

/// What there is to a card besides what it says.
pub(crate) struct Beside {
    pub pane: PaneId,
    pub group: Option<(String, gpui::Hsla)>,
    pub window: Option<usize>,
    /// The screen it was read off, and how much had been printed by then.
    looked: Option<(EntityId, u64, Screen)>,
    /// The question that is there.
    pub asked: Option<(Entity<Asked>, Subscription)>,
    /// Words are on their way.
    answering: Option<Task<()>>,
    /// Why the last ones weren't taken, or the last answer to a question that is gone.
    pub says: Option<&'static str>,
    /// Where words are written, for an agent that takes some.
    pub field: Option<(Entity<Field>, Subscription)>,
}

impl Beside {
    fn new(it: &Waits) -> Self {
        Self {
            pane: it.pane,
            group: it.group.clone(),
            window: it.window,
            looked: None,
            asked: None,
            answering: None,
            says: None,
            field: None,
        }
    }

    fn is_answering(&self, cx: &App) -> bool {
        self.answering.is_some()
            || self.asked.as_ref().is_some_and(|it| it.0.read(cx).is_answering())
    }

    fn color(&self, theme: &ChromeTheme, cx: &mut App) {
        if let Some((field, _)) = &self.field {
            let selection = theme.accent.opacity(0.4);
            let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
            field.update(cx, |it, _| it.colors = colors);
        }
        if let Some((asked, _)) = &self.asked {
            asked.update(cx, |it, cx| it.apply(theme, cx));
        }
    }
}

type Shows = Rc<dyn Fn(TabId, &mut Window, &mut App)>;

pub(crate) struct List {
    pub workspace: WeakEntity<Workspace>,
    /// Its own, since it was last on screen.
    window: Option<AnyWindowHandle>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: ScrollHandle,
    pub cards: Cards<TabId>,
    pub beside: HashMap<TabId, Beside>,
    /// While it is on screen.
    looking: Option<Task<()>>,
    /// The windows, which tell of every change.
    following: HashMap<EntityId, Subscription>,
    reading: Option<Task<()>>,
    /// Something changed while the tabs were read.
    is_due: bool,
    /// Shows what the agents of a tab left running.
    pub left_behind: Option<Shows>,
    /// Has an agent asked why what a tab's checkout deploys fails.
    pub asks_why: Option<Shows>,
    /// A tab whose branch's CI went red: its failed checks' logs in the pull request pane,
    /// and an agent asked to fix it.
    pub mends: Option<(Shows, Shows)>,
}

impl List {
    fn new(workspace: WeakEntity<Workspace>, cx: &mut Context<Self>) -> Self {
        Self {
            workspace,
            window: None,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            cards: Cards::default(),
            beside: HashMap::new(),
            looking: None,
            following: HashMap::new(),
            reading: None,
            is_due: false,
            left_behind: None,
            asks_why: None,
            mends: None,
        }
    }

    fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        self.following.clear();
        self.reading = None;
        self.looking = shown.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    if this.update(cx, |this, cx| this.changed(cx)).is_err() {
                        return;
                    }
                    cx.background_executor().timer(EVERY).await;
                }
            })
        });
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if self.looking.is_none() || std::mem::replace(&mut self.is_due, true) {
            return;
        }
        // A window can't be read before it is done with what it does.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.read(cx));
        });
    }

    /// The tabs as they are, and the screens of those that wait for an answer.
    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() {
            return;
        }
        self.is_due = false;
        self.follow(cx);
        let waits = waits(cx);
        let mut reads = Vec::new();
        for it in &waits {
            let is_answered = [Source::Tool, Source::Terraform]
                .iter()
                .any(|from| it.attention.standing(*from).is_some());
            if it.attention.mark() != Mark::Waiting || is_answered {
                continue;
            }
            let Some(terminal) = &it.terminal else { continue };
            let (id, terminal) = (terminal.entity_id(), terminal.read(cx));
            let prints = terminal.prints();
            let known = self.beside.get(&it.tab).and_then(|it| it.looked.as_ref());
            if known.is_none_or(|known| (known.0, known.1) != (id, prints)) {
                let shows = terminal.shows();
                reads.push((it.tab, id, prints, shows));
            }
        }
        // Not on the thread that draws.
        let read = async move {
            let mut read = Vec::new();
            for (tab, id, prints, shows) in reads {
                let (text, columns) = shows();
                read.push((tab, (id, prints, Screen::new(&text, columns))));
            }
            read
        };
        let read = cx.background_executor().spawn(read);
        self.reading = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                this.take(waits, read, cx);
                if std::mem::take(&mut this.is_due) {
                    this.changed(cx);
                }
            });
        }));
    }

    fn follow(&mut self, cx: &mut Context<Self>) {
        let all: Vec<Entity<Workspace>> =
            windows(cx).into_iter().filter_map(|it| it.entity(cx).ok()).collect();
        self.following.retain(|id, _| all.iter().any(|it| it.entity_id() == *id));
        for it in all {
            let follow = || cx.observe(&it, |this, _, cx| this.changed(cx));
            self.following.entry(it.entity_id()).or_insert_with(follow);
        }
    }

    fn take(
        &mut self,
        waits: Vec<Waits>,
        read: Vec<(TabId, (EntityId, u64, Screen))>,
        cx: &mut Context<Self>,
    ) {
        // An agent can be quicker than the look at what came of an answer.
        self.beside.retain(|tab, it| waits.iter().any(|it| it.tab == *tab) || it.is_answering(cx));
        for it in &waits {
            let beside = self.beside.entry(it.tab).or_insert_with(|| Beside::new(it));
            (beside.pane, beside.window) = (it.pane, it.window);
            beside.group.clone_from(&it.group);
        }
        for (tab, looked) in read {
            if let Some(it) = self.beside.get_mut(&tab) {
                it.looked = Some(looked);
            }
        }
        let beside = &self.beside;
        let screens: Vec<_> = waits
            .iter()
            .map(|it| {
                let looked = beside.get(&it.tab).and_then(|it| it.looked.as_ref());
                move || looked.map(|it| it.2.clone())
            })
            .collect();
        let tabs: Vec<Tab<TabId>> = waits
            .iter()
            .zip(&screens)
            .map(|(it, screen)| Tab {
                id: it.tab,
                title: &it.title,
                attention: &it.attention,
                agent: it.agent,
                screen,
                tool: it.attention.standing(Source::Hook).map(|it| it.0),
            })
            .collect();
        self.cards.update(&tabs);
        drop(tabs);
        self.settle(cx);
        cx.notify();
    }

    /// Each card's other half is of the question that is on it now.
    fn settle(&mut self, cx: &mut Context<Self>) {
        for card in self.cards.cards() {
            let Some(beside) = self.beside.get_mut(&card.id) else { continue };
            let question = match &card.answer {
                Answer::Question(question) => Some(&**question),
                _ => None,
            };
            match (question, &beside.asked) {
                (Some(question), known) => {
                    let asked = match known {
                        Some((asked, _)) => asked.clone(),
                        None => {
                            let (whose, theme) = ((card.id, beside.pane), &self.theme);
                            let asked =
                                cx.new(|_| Asked::new(whose, question.clone(), FIRST, theme));
                            let tab = card.id;
                            let hears = cx.subscribe(&asked, move |this: &mut Self, _, it, cx| {
                                this.question_said(tab, it, cx);
                            });
                            beside.asked = Some((asked.clone(), hears));
                            beside.says = None;
                            asked
                        }
                    };
                    let keys = [(Key::Answer, "↩"), (Key::Always, "A"), (Key::Deny, "⌫")];
                    let keys =
                        keys.into_iter().filter_map(|(key, it)| Some((card.choice(key)?, it)));
                    let (keys, pane) = (keys.collect(), beside.pane);
                    asked.update(cx, |it, cx| {
                        it.ask(pane, question, cx);
                        it.set_keys(keys, cx);
                    });
                }
                (None, Some((asked, _))) if asked.read(cx).is_answering() => {}
                (None, Some((asked, _))) => {
                    beside.says = asked.read(cx).says();
                    beside.asked = None;
                }
                (None, None) => {}
            }
            match &card.answer {
                Answer::Words(agent) if beside.field.is_none() => {
                    let hint = format!("Reply to {}…", agent.name());
                    let field = cx.new(|cx| Field::new(hint, cx));
                    let tab = card.id;
                    let hears = cx.subscribe(&field, move |this: &mut Self, _, event, cx| {
                        this.field_said(tab, event, cx);
                    });
                    beside.field = Some((field, hears));
                    beside.color(&self.theme, cx);
                }
                Answer::Words(_) => {}
                // Not from under what somebody writes: the reply would be lost
                // with a question that is there for a moment.
                _ if beside.field.as_ref().is_some_and(|it| it.0.read(cx).text().is_empty()) => {
                    beside.field = None;
                }
                _ => {}
            }
        }
    }

    // What is done with a card.

    pub fn choose(&mut self, tab: TabId, number: u8, cx: &mut Context<Self>) {
        if let Some((asked, _)) = self.beside.get(&tab).and_then(|it| it.asked.as_ref()) {
            asked.update(cx, |it, cx| it.choose(number, cx));
        }
    }

    pub fn reply(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(beside) = self.beside.get(&tab) else { return };
        let Some((field, _)) = &beside.field else { return };
        let (pane, words) = (beside.pane, field.read(cx).text().to_owned());
        if words.trim().is_empty() {
            return;
        }
        let Some(beside) = self.beside.get_mut(&tab).filter(|it| it.answering.is_none()) else {
            return;
        };
        beside.says = None;
        let given = give(pane, move |it, cx| it.reply(pane, &words, cx), cx);
        beside.answering = Some(cx.spawn_in(window, async move |this, cx| {
            let answered = given.await;
            here::update(&this, cx, |this, window, cx| {
                if let Some(it) = this.beside.get_mut(&tab) {
                    (it.answering, it.says) = (None, answered.says());
                }
                this.answered(tab, answered, window, cx);
            });
        }));
        cx.notify();
    }

    /// An answer that was given on the card, which says itself what came of it.
    fn question_said(&mut self, tab: TabId, said: &WasAnswered, cx: &mut Context<Self>) {
        let (this, window, answered) = (cx.weak_entity(), self.window, said.0);
        cx.defer(move |cx| {
            let _ = window.map(|it| {
                it.update(cx, |_, window, cx| {
                    let _ = this.update(cx, |it, cx| it.answered(tab, answered, window, cx));
                })
            });
        });
    }

    fn answered(
        &mut self,
        tab: TabId,
        answered: Answered,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if answered == Answered::Done
            && let Some((field, _)) = self.beside.get(&tab).and_then(|it| it.field.as_ref())
        {
            field.update(cx, |it, cx| it.set_text("", cx));
        }
        // Until something else is to be answered here the keys are the tab's.
        let had = self.focus.contains_focused(window, cx);
        if answered == Answered::Done && had && !self.cards.others_wait(tab) {
            let _ = self.workspace.update(cx, |it, cx| it.focus_front(window, cx));
        }
        self.changed(cx);
        cx.notify();
    }

    fn field_said(&mut self, tab: TabId, event: &FieldEvent, cx: &mut Context<Self>) {
        match event {
            FieldEvent::Entered(_) => {
                let (this, window) = (cx.weak_entity(), self.window);
                cx.defer(move |cx| {
                    let _ = window.map(|it| {
                        it.update(cx, |_, window, cx| {
                            let _ = this.update(cx, |this, cx| this.reply(tab, window, cx));
                        })
                    });
                });
            }
            // Back to the list, whose keys these are.
            FieldEvent::Escaped => {
                let (focus, window) = (self.focus.clone(), self.window);
                cx.defer(move |cx| {
                    let _ =
                        window.map(|it| it.update(cx, |_, window, cx| window.focus(&focus, cx)));
                });
            }
            FieldEvent::Changed => {
                if let Some(it) = self.beside.get_mut(&tab) {
                    it.says = None;
                }
                cx.notify();
            }
            _ => {}
        }
    }

    pub fn go(&self, tab: TabId, cx: &mut Context<Self>) {
        cx.defer(move |cx| go_to_tab(tab, cx));
    }

    /// What is only over is let go of: this one, or all of them.
    pub fn let_go(&mut self, tabs: Vec<TabId>, cx: &mut Context<Self>) {
        cx.defer(move |cx| {
            for window in windows(cx) {
                let _ = window.update(cx, |it, _, cx| {
                    let here = tabs.iter().filter(|tab| it.tabs().get(**tab).is_some());
                    here.copied()
                        .collect::<Vec<_>>()
                        .into_iter()
                        .for_each(|tab| it.let_go(tab, cx));
                });
            }
        });
    }

    /// The keys, on the card that is highlighted. Whether it was one.
    pub fn key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let answer = match key {
            "j" | "down" => return self.walk(1, cx),
            "k" | "up" => return self.walk(-1, cx),
            "escape" => {
                let workspace = self.workspace.clone();
                window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |it, cx| it.close_aside(INBOX.id, window, cx));
                });
                return true;
            }
            "enter" => Key::Answer,
            "a" => Key::Always,
            "backspace" | "delete" => Key::Deny,
            "x" => {
                let card = self.cards.highlighted();
                let card = card.filter(|it| it.offers.contains(&Offer::Dismiss)).map(|it| it.id);
                if let Some(tab) = card {
                    self.let_go(vec![tab], cx);
                }
                return true;
            }
            _ => return false,
        };
        let Some(card) = self.cards.highlighted() else { return true };
        let (tab, number) = (card.id, card.choice(answer));
        if let Some(number) = number {
            self.choose(tab, number, cx);
        } else if answer == Key::Answer {
            self.enter(tab, window, cx);
        }
        true
    }

    /// Return where no choice is marked: into the field, or to the tab.
    fn enter(&mut self, tab: TabId, window: &mut Window, cx: &mut Context<Self>) {
        match self.beside.get(&tab).and_then(|it| it.field.as_ref()) {
            Some((field, _)) => window.focus(&field.focus_handle(cx), cx),
            None => self.go(tab, cx),
        }
    }

    /// The card was pressed: the keys are on it.
    pub fn highlight(&mut self, tab: TabId, cx: &mut Context<Self>) {
        let at = |it: Option<TabId>| self.cards.cards().iter().position(|card| Some(card.id) == it);
        let now = self.cards.highlighted().map(|it| it.id);
        if let (Some(to), Some(from)) = (at(Some(tab)), at(now)) {
            self.cards.go(to as isize - from as isize);
            cx.notify();
        }
    }

    fn walk(&mut self, by: isize, cx: &mut Context<Self>) -> bool {
        self.cards.go(by);
        let now = self.cards.highlighted().map(|it| it.id);
        if let Some(at) = self.cards.cards().iter().position(|it| Some(it.id) == now) {
            self.scroll.scroll_to_item(at);
        }
        cx.notify();
        true
    }
}
