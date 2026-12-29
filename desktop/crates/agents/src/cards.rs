//! The cards, as long as they are on screen: the tabs as their windows have them, what the
//! agents' logs say, what their processes use, and the screens of those that keep no log.

use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, EntityId, FocusHandle, Hsla, ScrollHandle, SharedString, Subscription,
    Task, WeakEntity, Window, prelude::*,
};
use overterm_activity::process::Id;
use overterm_activity::sampler::Want;
use overterm_activity::snapshot::{Demand, Level, Snapshot};
use overterm_activity::tab::AgentUses;
use overterm_agents::attention::Mark;
use overterm_agents::card::{self, Agent, Card, Doing};
use overterm_agents::inbox::{Answer, Inbox, Tab as Asks};
use overterm_agents::screen::Screen;
use overterm_inbox::Asked;
use overterm_info::{Logs, Question, Readings};
use overterm_layout::{PaneId, TabId};
use overterm_tasks_view::Known;
use overterm_terminal::TerminalPane;
use overterm_window::{ChromeTheme, Waits, Workspace, every_tab, go_to_tab, windows};

use crate::grid;
use crate::page::{AGENTS, Page, Reads};

/// What an agent does changes all the time; nobody reads faster.
const EVERY: Duration = Duration::from_secs(2);
/// A reading that was made for somebody else, longer ago, says nothing of now.
const FRESH: Duration = Duration::from_secs(10);
/// So many lines of its screen, where nothing else says what an agent does.
const LINES: usize = 6;
/// So many lines of what a question is about are there at first.
const FIRST: usize = 4;

/// What a card leads to, elsewhere in the app.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Shows {
    /// What runs in the tab.
    Activity(TabId),
    /// What the tab's agents left running.
    LeftBehind(TabId),
    /// What came of its agent's session, saved as a note.
    Session(TabId),
}

/// The app's part: what it alone knows of its terminals.
pub trait Source: 'static {
    /// The name that its programs carry, by which a reading knows them.
    fn tag(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<Arc<str>>;
    /// What its agent says of itself, with whose words they are.
    fn status(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<SharedString>;
    fn left_behind(&self, tab: TabId, cx: &App) -> usize;
    /// Whether there is a page that shows what runs.
    fn has_activity(&self, cx: &App) -> bool;
    /// Whether there are notes to save a session to.
    fn has_notes(&self, cx: &App) -> bool;
    fn shows(&self, what: Shows, window: &mut Window, cx: &mut App);
}

/// A card, and what there is to it besides what it says.
pub(crate) struct Drawn {
    pub id: TabId,
    pub card: Card,
    pub answer: Answer,
    pub group: Option<(String, Hsla)>,
    /// Which window it is in, where there are several.
    pub window: Option<usize>,
    pub uses: Option<Uses>,
}

pub(crate) struct Uses {
    pub now: AgentUses,
    pub cpu: Arc<[Option<f64>]>,
    pub memory: Arc<[Option<f64>]>,
}

impl Uses {
    fn of(agent: Id, snapshot: &Snapshot) -> Self {
        let mut now = AgentUses::of(agent, snapshot);
        let cpu = std::mem::take(&mut now.cpu_cells).into();
        let memory = std::mem::take(&mut now.memory_cells).into();
        Self { now, cpu, memory }
    }

    /// `CPU 12%, memory 340 MB`, as far as it is known.
    pub fn words(&self) -> Option<String> {
        let cpu = self.now.cpu.map(|it| format!("CPU {}", percent(it)));
        let memory =
            self.now.memory.map(|it| format!("memory {}", overterm_activity::text::size(it)));
        let words: Vec<String> = [cpu, memory].into_iter().flatten().collect();
        (!words.is_empty()).then(|| words.join(", "))
    }
}

pub(crate) fn percent(cpu: f64) -> String {
    format!("{cpu:.0}%")
}

/// A tab as it is now, with the pane that its card is about.
struct Tab {
    waits: Waits,
    /// As a person writes it.
    folder: Option<String>,
    branch: Option<String>,
    panes: usize,
    terminal: Option<Entity<TerminalPane>>,
    tag: Option<Arc<str>>,
    /// The agent that runs in that pane, by the last reading.
    runs: Option<(Id, Agent)>,
}

/// A screen that was read, and how much had been printed by then.
type Looked = (EntityId, u64, Screen);

/// What is read off the main thread.
struct Read {
    screens: Vec<(TabId, Looked)>,
    /// None where there was no reading to say which agents run.
    doing: Option<HashMap<Arc<str>, Doing>>,
}

/// Tells a reading that nobody waits for it any more.
#[derive(Default)]
pub(crate) struct Stops(pub Arc<AtomicBool>);

impl Drop for Stops {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

pub(crate) struct Cards {
    workspace: WeakEntity<Workspace>,
    page: WeakEntity<Page>,
    source: std::rc::Rc<dyn Source>,
    readings: Entity<Readings>,
    logs: Logs,
    known: Entity<Known>,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub scroll: ScrollHandle,
    /// None until they were read once.
    pub cards: Option<Vec<Drawn>>,
    pub highlighted: Option<TabId>,
    /// How many stand beside each other, as they were laid last.
    pub columns: usize,
    /// The questions among them.
    pub asked: HashMap<TabId, (Entity<Asked>, Subscription)>,
    /// Why the last answer wasn't taken, where its question is gone since.
    pub says: HashMap<TabId, &'static str>,
    looks: HashMap<TabId, Looked>,
    doing: HashMap<Arc<str>, Doing>,
    /// Which cards are to be answered, and how: the Inbox's own rules.
    answers: Inbox<TabId>,
    /// While it is on screen.
    looking: Option<Task<()>>,
    want: Option<(Demand, Want)>,
    following: HashMap<EntityId, Subscription>,
    reading: Option<(Task<()>, Stops)>,
    read_at: Option<Instant>,
    /// Something changed while the tabs were read.
    is_due: bool,
    _hearing: [Subscription; 2],
}

impl Cards {
    pub fn new(
        workspace: WeakEntity<Workspace>,
        page: WeakEntity<Page>,
        reads: Reads,
        known: Entity<Known>,
        cx: &mut Context<Self>,
    ) -> Self {
        let Reads { readings, logs, source } = reads;
        Self {
            workspace,
            page,
            source,
            logs,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            cards: None,
            highlighted: None,
            columns: 1,
            asked: HashMap::new(),
            says: HashMap::new(),
            looks: HashMap::new(),
            doing: HashMap::new(),
            answers: Inbox::default(),
            looking: None,
            want: None,
            following: HashMap::new(),
            reading: None,
            read_at: None,
            is_due: false,
            _hearing: [
                cx.observe(&readings, |this: &mut Self, _, cx| this.changed(cx)),
                cx.observe(&known, |_, _, cx| cx.notify()),
            ],
            readings,
            known,
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        for (asked, _) in self.asked.values() {
            asked.update(cx, |it, cx| it.apply(theme, cx));
        }
        cx.notify();
    }

    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.looking.is_some() == shown {
            return;
        }
        self.known.update(cx, |it, cx| it.show_cards(shown, cx));
        (self.reading, self.read_at, self.is_due) = (None, None, false);
        self.following.clear();
        if !shown {
            (self.looking, self.want) = (None, None);
            // What it said is over by the next time, and the most urgent is first then.
            (self.cards, self.highlighted) = (None, None);
            self.asked.clear();
            self.says.clear();
            self.looks.clear();
            self.doing.clear();
            return;
        }
        self.wants(HashSet::new(), cx);
        self.looking = Some(cx.spawn(async move |this, cx| {
            loop {
                let looks = this.update(cx, |this, cx| {
                    // Where the computer is read there is word of each reading.
                    let now = cx.background_executor().now();
                    let is_old = |at: Instant| now.saturating_duration_since(at) >= EVERY;
                    if this.read_at.is_none_or(is_old) {
                        this.changed(cx);
                    }
                });
                if looks.is_err() {
                    return;
                }
                cx.background_executor().timer(EVERY).await;
            }
        }));
    }

    /// Every pane's processes, and the agents' closely: where they work.
    fn wants(&mut self, agents: HashSet<Id>, cx: &App) {
        let demand = Demand::of(&[Level::Panes(None), Level::Focus(agents)]);
        match &mut self.want {
            Some((known, _)) if *known == demand => {}
            Some((known, want)) => {
                want.change(demand.clone(), EVERY);
                *known = demand;
            }
            None => {
                let want = self.readings.read(cx).sampler().want(demand.clone(), EVERY);
                self.want = Some((demand, want));
            }
        }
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

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.reading.is_some() || self.looking.is_none() {
            return;
        }
        self.is_due = false;
        self.read_at = Some(cx.background_executor().now());
        self.follow(cx);
        let sampler = self.readings.read(cx).sampler();
        let snapshot = sampler.latest().filter(|it| sampler.age(it) < FRESH);
        let tabs = self.tabs(snapshot.as_deref(), cx);
        if snapshot.is_some() {
            self.wants(tabs.iter().filter_map(|it| it.runs).map(|it| it.0).collect(), cx);
        }
        let mut reads = Vec::new();
        for it in &tabs {
            let is_asked = it.waits.attention.mark() == Mark::Waiting;
            let has_agent = it.runs.is_some() || it.waits.agent.is_some();
            let Some(terminal) = it.terminal.as_ref().filter(|_| is_asked || has_agent) else {
                continue;
            };
            let (id, terminal) = (terminal.entity_id(), terminal.read(cx));
            let (tab, prints) = (it.waits.tab, terminal.prints());
            if self.looks.get(&tab).is_none_or(|it| (it.0, it.1) != (id, prints)) {
                reads.push((tab, id, prints, terminal.shows()));
            }
        }
        let (stops, logs, of) = (Stops::default(), self.logs.clone(), snapshot.clone());
        let stop = stops.0.clone();
        // Not on the thread that draws.
        let read = cx.background_executor().spawn(async move {
            let screens = reads.into_iter().map(|(tab, id, prints, shows)| {
                let (text, columns) = shows();
                (tab, (id, prints, Screen::new(&text, columns)))
            });
            let screens = screens.collect();
            Read { screens, doing: of.map(|it| logs.doing(&Question::of_all(&it), &stop)) }
        });
        let task = cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading = None;
                this.take(tabs, read, snapshot.as_deref(), cx);
                if std::mem::take(&mut this.is_due) {
                    this.changed(cx);
                }
            });
        });
        self.reading = Some((task, stops));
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

    fn tabs(&self, snapshot: Option<&Snapshot>, cx: &App) -> Vec<Tab> {
        let windows = windows(cx);
        let windows: Vec<_> = windows.iter().filter_map(|it| it.read(cx).ok()).collect();
        let runs = |tag: &Option<Arc<str>>| snapshot?.pane(tag.as_ref()?)?.agent;
        let made = |waits: Waits| {
            let window = windows.iter().find(|it| it.tabs().get(waits.tab).is_some())?;
            let tab = window.tabs().get(waits.tab)?;
            let of_tab = window.terminals().filter(|it| it.0 == waits.tab).map(|it| it.1);
            let named: Vec<_> = of_tab.map(|it| (it, self.source.tag(it, cx))).collect();
            let own = waits.terminal.as_ref();
            let own = own.map(|it| (it.clone(), self.source.tag(it, cx)));
            // One may run where its command line doesn't say so. But what a tab has to say
            // is of the pane that says it.
            let is_own =
                waits.attention.needs_you() || own.as_ref().is_some_and(|it| runs(&it.1).is_some());
            let other = named.into_iter().find(|it| !is_own && runs(&it.1).is_some());
            let of = other.map(|(terminal, tag)| (terminal.clone(), tag)).or(own);
            let (terminal, tag) = of.unzip();
            let tag = tag.flatten();
            let runs = runs(&tag);
            let works_in = runs.and_then(|it| snapshot?.facts.get(&it.0)?.folder.as_ref()?.path());
            let folder = works_in.map(Path::new).or(tab.directory.as_deref());
            Some(Tab {
                folder: folder.map(|it| window.tilde(it)),
                branch: window.branch(tab).map(str::to_owned),
                panes: tab.panes.leaves().len(),
                terminal,
                tag,
                runs,
                waits,
            })
        };
        every_tab(cx).into_iter().filter_map(made).collect()
    }

    fn take(
        &mut self,
        tabs: Vec<Tab>,
        read: Read,
        snapshot: Option<&Snapshot>,
        cx: &mut Context<Self>,
    ) {
        self.looks.retain(|tab, _| tabs.iter().any(|it| it.waits.tab == *tab));
        self.looks.extend(read.screens);
        if let Some(doing) = read.doing {
            self.doing = doing;
        }
        self.settle(&tabs, cx);
        let now = cx.background_executor().now();
        let known = self.known.read(cx);
        let answers: HashMap<TabId, Answer> =
            self.answers.cards().iter().map(|it| (it.id, it.answer.clone())).collect();
        let made = tabs.into_iter().map(|it| {
            let Tab { waits, folder, branch, panes, terminal, tag, runs } = it;
            let id = waits.tab;
            let doing = tag.as_ref().filter(|_| runs.is_some()).and_then(|it| self.doing.get(it));
            let answer = answers.get(&id).cloned().unwrap_or(Answer::None);
            let uses = runs.zip(snapshot).map(|(it, snapshot)| Uses::of(it.0, snapshot));
            let mut card = Card {
                title: waits.title,
                agent: runs.map(|it| it.1).or(waits.agent),
                is_running: runs.is_some() || waits.agent.is_some(),
                attention: waits.attention,
                folder,
                branch: branch.or_else(|| doing?.branch.clone()),
                pull_request: None,
                panes,
                doing: doing.cloned(),
                screen: Vec::new(),
                question: match &answer {
                    Answer::Question(it) => Some((**it).clone()),
                    _ => None,
                },
                task: known.task_of(id).map(str::to_owned),
                status: terminal.and_then(|it| self.source.status(&it, cx)).map(Into::into),
                uses: uses.as_ref().and_then(Uses::words),
                left_behind: self.source.left_behind(id, cx),
            };
            // A question is on it already, with its answers.
            if card.shows_screen() && card.question.is_none() {
                card.screen =
                    self.looks.get(&id).map(|it| it.2.last_lines(LINES)).unwrap_or_default();
            }
            Drawn { id, card, answer, group: waits.group, window: waits.window, uses }
        });
        let mut cards: Vec<Drawn> = made.collect();
        cards.sort_by_key(|it| it.card.place(now));
        let is_there = |id: &TabId| cards.iter().any(|it| it.id == *id);
        self.highlighted =
            self.highlighted.filter(is_there).or_else(|| cards.first().map(|it| it.id));
        self.cards = Some(cards);
        cx.notify();
    }

    /// The questions as the Inbox would have them, each with what the person saw of it.
    fn settle(&mut self, tabs: &[Tab], cx: &mut Context<Self>) {
        let looks = &self.looks;
        let screen = |it: &Tab| looks.get(&it.waits.tab).map(|it| it.2.clone());
        let screens: Vec<_> = tabs.iter().map(|it| move || screen(it)).collect();
        let asks: Vec<Asks<TabId>> = tabs
            .iter()
            .zip(&screens)
            .map(|(Tab { waits: it, .. }, screen)| Asks {
                id: it.tab,
                title: &it.title,
                attention: &it.attention,
                agent: it.agent,
                screen,
                tool: None,
            })
            .collect();
        self.answers.update(&asks);
        drop(asks);
        let panes: HashMap<TabId, PaneId> =
            tabs.iter().map(|it| (it.waits.tab, it.waits.pane)).collect();
        let mut gone: HashSet<TabId> = self.asked.keys().copied().collect();
        let waits = |id: &TabId| {
            self.answers.cards().iter().any(|it| it.id == *id && it.mark == Mark::Waiting)
        };
        self.says.retain(|id, _| waits(id));
        for it in self.answers.cards() {
            let (Answer::Question(question), Some(pane)) = (&it.answer, panes.get(&it.id)) else {
                continue;
            };
            gone.remove(&it.id);
            if let Some((asked, _)) = self.asked.get(&it.id) {
                asked.update(cx, |it, cx| it.ask(*pane, question, cx));
                continue;
            }
            self.says.remove(&it.id);
            let (whose, theme) = ((it.id, *pane), &self.theme);
            let asked = cx.new(|_| Asked::new(whose, (**question).clone(), FIRST, theme));
            let hears = cx.subscribe(&asked, |this: &mut Self, _, _, cx| this.changed(cx));
            self.asked.insert(it.id, (asked, hears));
        }
        // An agent can be quicker than the look at what came of an answer.
        gone.retain(|id| self.asked.get(id).is_some_and(|it| !it.0.read(cx).is_answering()));
        for id in gone {
            let says = self.asked.remove(&id).and_then(|it| it.0.read(cx).says());
            self.says.extend(says.map(|it| (id, it)));
        }
    }

    pub fn summary(&self) -> Option<String> {
        let cards: Vec<Card> = self.cards.as_ref()?.iter().map(|it| it.card.clone()).collect();
        Some(card::summary(&cards))
    }

    /// Of this repository's: they are on the page's other view.
    pub fn tasks_without_tab(&self, cx: &App) -> usize {
        self.known.read(cx).without_tab()
    }

    pub fn has_notes(&self, cx: &App) -> bool {
        self.source.has_notes(cx)
    }

    pub fn has_activity(&self, cx: &App) -> bool {
        self.source.has_activity(cx)
    }

    // What is done with a card.

    pub fn go(&self, tab: TabId, cx: &mut Context<Self>) {
        cx.defer(move |cx| go_to_tab(tab, cx));
    }

    pub fn shows(&self, what: Shows, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.source.clone();
        window.defer(cx, move |window, cx| source.shows(what, window, cx));
    }

    pub fn show_tasks(&self, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.page.clone();
        window.defer(cx, move |window, cx| {
            let _ = page.update(cx, |it, cx| it.show(true, window, cx));
        });
    }

    pub fn workspace(&self) -> WeakEntity<Workspace> {
        self.workspace.clone()
    }

    pub fn choose(&self, tab: TabId, number: u8, cx: &mut Context<Self>) {
        if let Some((asked, _)) = self.asked.get(&tab) {
            asked.update(cx, |it, cx| it.choose(number, cx));
        }
    }

    fn walk(&mut self, by: isize, cx: &mut Context<Self>) {
        let cards = self.cards.as_deref().unwrap_or_default();
        let at = cards.iter().position(|it| Some(it.id) == self.highlighted);
        if let Some(to) = grid::moved(at, by, cards.len()) {
            self.highlighted = Some(cards[to].id);
            self.scroll.scroll_to_item(to);
        }
        cx.notify();
    }

    /// Whether it was a key of the cards'.
    pub fn key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let row = isize::try_from(self.columns).unwrap_or(1);
        match key {
            "h" | "left" => self.walk(-1, cx),
            "l" | "right" => self.walk(1, cx),
            "j" | "down" => self.walk(row, cx),
            "k" | "up" => self.walk(-row, cx),
            "enter" => {
                if let Some(tab) = self.highlighted {
                    self.go(tab, cx);
                }
            }
            "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" => {
                let at = key.parse::<usize>().unwrap_or(1) - 1;
                if let Some(it) = self.cards.as_ref().and_then(|it| it.get(at)) {
                    self.go(it.id, cx);
                }
            }
            "escape" => {
                let workspace = self.workspace.clone();
                window.defer(cx, move |window, cx| {
                    let _ = workspace.update(cx, |it, cx| it.show_panel(AGENTS.id, window, cx));
                });
            }
            _ => return false,
        }
        true
    }
}
