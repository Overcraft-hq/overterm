//! What the page shows, what the person made of it, and when it reads.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, App, Context, Entity, FocusHandle, PromptLevel, Render, Subscription, Task,
    WeakEntity, Window, div, prelude::*, px,
};
use overterm_activity::beside::Sources;
use overterm_activity::column::Sort;
use overterm_activity::context::TabId;
use overterm_activity::ended::Ended;
use overterm_activity::list::{Fold, Folds, Grouping, Item, Scope};
use overterm_activity::page::{Census, Page, Section, View};
use overterm_activity::ports::{PortRow, expected};
use overterm_activity::process::Id;
use overterm_activity::row::Row;
use overterm_activity::sampler::Want;
use overterm_activity::snapshot::{Demand, Level, Snapshot};
use overterm_chart_view::Pointer;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_resource_list::{self as resource_list, Bar, Listing};
use overterm_window::{ChromeTheme, Workspace};

use crate::closer::{Closer, Named, of_ended, offers_of};
use crate::detail::{Drawn, Files};
use crate::keys::NOTHING_CHOSEN;
use crate::links::Wanted;
use crate::making::{At, Fresh, Job, Made};
use crate::reads::Reads;
use crate::remembering::Looks;
use crate::rows::{Col, columns};
use crate::verbs::Offer;

/// What the person set for the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wishes {
    /// Off: the page reads nothing.
    pub is_on: bool,
    /// Other users' processes too, until the page is told otherwise.
    pub everyone: bool,
    /// What others listen on too, where the system has to be asked for it.
    pub others: bool,
    /// Who listens on a socket that is a file, too.
    pub unix: bool,
    /// Between two readings while the page shows.
    pub every: Duration,
}

impl Default for Wishes {
    fn default() -> Self {
        let every = Duration::from_secs(2);
        Self { is_on: true, everyone: true, others: true, unix: false, every }
    }
}

/// How often it is looked whether the person is still at work on the list whose
/// order is held.
const WATCHES: Duration = Duration::from_millis(500);

/// One of the three lists as the person has it.
pub(crate) struct Part {
    pub listing: Listing<At, Col>,
    pub scope: Scope,
    pub filter: String,
}

pub(crate) struct ActivityPage {
    pub reads: Reads,
    pub window: WeakEntity<Workspace>,
    pub wishes: Rc<dyn Fn(&App) -> Wishes>,
    /// Where something is told of that nobody would see on the page.
    pub own: AnyWindowHandle,
    pub every: Duration,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub filter: Entity<Field>,

    pub is_shown: bool,
    pub is_on: bool,
    pub is_paused: bool,
    /// While this is there the computer is read.
    want: Option<Want>,

    pub section: Section,
    pub parts: [Part; 3],
    pub grouping: Grouping,
    pub is_tree: bool,
    pub everyone: bool,
    /// The person's word on it, which the settings don't change.
    has_said_everyone: bool,
    pub connections: bool,
    asks_others: bool,
    lists_unix: bool,
    pub folds: Folds,
    /// The chosen row stays in sight wherever it moves.
    pub follows: bool,
    /// What a key couldn't do, until the next key or the next choice.
    pub said: Option<String>,
    /// What became of the last thing done, for a moment.
    pub done: Option<String>,
    /// Looks after it, or puts those words away.
    pub watching: Option<Task<()>>,
    /// One thing is asked about at a time.
    pub is_acting: bool,
    pub shows_keys: bool,
    /// `:`, while it is asked for.
    pub bar: Option<(Entity<Bar<Section>>, Subscription)>,

    pub shows_detail: bool,
    pub detail: resource_list::Detail,
    pub closer: Option<Closer>,
    pub charts: Vec<Drawn>,
    pub under: Vec<Drawn>,
    /// The computer's own, in the side.
    pub computer: Vec<Drawn>,
    pub pointer: Entity<Pointer>,
    /// The chosen process's, once the person asked for them.
    pub files: Option<Files>,
    reading_files: Option<Task<()>>,
    /// Asks what others listen on, again and again.
    asking: Option<Task<()>>,

    snapshot: Option<Arc<Snapshot>>,
    /// The last that was made: the next goes on from it.
    census: Option<Arc<Census>>,
    /// Of the time that the page was looked at before.
    ended_before: Arc<[Ended]>,
    pub chosen_ended: Option<Id>,
    pub folds_ended: bool,
    pub shown: Option<Made>,
    /// The order is held, and this comes when it isn't any more.
    waiting: Option<Made>,
    releasing: Option<Task<()>>,
    making: Option<Task<()>>,
    /// Something changed while the rows were made.
    is_due: bool,
    /// What the person changed is shown at once, whatever is held.
    is_asked: bool,
    /// A process that the person is led to.
    reveal: Option<Id>,
    /// The reading at hand when that was asked for: only one after it says that
    /// the process has ended.
    after: u64,
    /// A port that the person is led to.
    pub wanted: Option<Wanted>,
    /// How it is remembered now.
    pub looks: Looks,
    _hearing: [Subscription; 4],
}

impl ActivityPage {
    pub fn new(
        reads: Reads,
        workspace: WeakEntity<Workspace>,
        wishes: Rc<dyn Fn(&App) -> Wishes>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter  /", cx));
        let hearing = [
            cx.observe(&reads.readings, |this, _, cx| this.read(cx)),
            here::subscribe(&filter, window, cx, Self::filter_said),
            cx.observe_self(Self::remember),
            cx.observe(&reads.watching, |_, _, cx| cx.notify()),
        ];
        // A window that is closed asks for nothing more.
        let own = cx.entity_id();
        cx.on_release(move |this, cx| {
            this.reads.hands.clone().follow_containers(own, false, false, cx);
        })
        .detach();
        let part = |section| Part {
            listing: columns(section),
            scope: Scope::default(),
            filter: String::new(),
        };
        let Wishes { is_on, everyone, others, unix, every } = Wishes::default();
        let mut page = Self {
            reads,
            window: workspace,
            wishes,
            own: window.window_handle(),
            every,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            filter,
            is_shown: false,
            is_on,
            is_paused: false,
            want: None,
            section: Section::Processes,
            parts: Section::ALL.map(part),
            grouping: Grouping::default(),
            is_tree: true,
            everyone,
            has_said_everyone: false,
            connections: false,
            asks_others: others,
            lists_unix: unix,
            folds: Folds::new(),
            follows: false,
            said: None,
            done: None,
            watching: None,
            is_acting: false,
            shows_keys: false,
            bar: None,
            shows_detail: true,
            detail: resource_list::Detail::default(),
            closer: None,
            charts: Vec::new(),
            under: Vec::new(),
            computer: Vec::new(),
            pointer: cx.new(|_| Pointer::default()),
            files: None,
            reading_files: None,
            asking: None,
            snapshot: None,
            census: None,
            ended_before: Arc::default(),
            chosen_ended: None,
            folds_ended: false,
            shown: None,
            waiting: None,
            releasing: None,
            making: None,
            is_due: false,
            is_asked: false,
            reveal: None,
            after: 0,
            wanted: None,
            looks: Looks::default(),
            _hearing: hearing,
        };
        page.recall(cx);
        page
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        self.filter.update(cx, |field, _| field.colors = colors);
        if let Some((bar, _)) = &self.bar {
            bar.update(cx, |it, cx| it.apply(theme, cx));
        }
        for drawn in self.charts.iter().chain(&self.under).chain(&self.computer) {
            drawn.view.update(cx, |it, cx| it.apply(theme, cx));
        }
        cx.notify();
    }

    // Reading.

    /// Off screen nothing is read, and nothing of what was is kept: only how
    /// the person has the lists.
    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.is_shown = is_shown;
        if is_shown {
            let wishes = (self.wishes)(cx);
            (self.is_on, self.every) = (wishes.is_on, wishes.every);
            (self.asks_others, self.lists_unix) = (wishes.others, wishes.unix);
            if !self.has_said_everyone {
                self.everyone = wishes.everyone;
            }
        } else {
            self.said = None;
            (self.done, self.watching) = (None, None);
            (self.shows_keys, self.bar) = (false, None);
            (self.is_due, self.is_asked, self.reveal) = (false, false, None);
            (self.wanted, self.chosen_ended) = (None, None);
            if let Some(census) = &self.census {
                self.ended_before = census.ended.as_slice().into();
            }
            (self.making, self.releasing) = (None, None);
            (self.files, self.reading_files) = (None, None);
            let charts = [&mut self.charts, &mut self.under, &mut self.computer];
            charts.into_iter().for_each(Vec::clear);
            let all = (self.shown.take(), self.waiting.take(), self.census.take());
            let all = (all, self.snapshot.take(), self.closer.take());
            cx.background_executor().spawn(async move { drop(all) }).detach();
        }
        self.look(cx);
        cx.notify();
    }

    /// Every process, and of the one looked at closely its folder and all its
    /// sockets.
    fn demand(&self) -> Demand {
        let mut demand = Demand::everything();
        let id = self.closer.as_ref().filter(|_| self.shows_detail).and_then(Closer::id);
        demand.add(&Level::Focus(id.into_iter().collect()));
        demand
    }

    /// While the ports are in sight, what others listen on is asked again and
    /// again: each time costs a program of the system's.
    fn ask_others(&mut self, cx: &mut Context<Self>) {
        let is_wanted = self.section == Section::Listening && self.asks_others;
        if !is_wanted || !self.reads.sources.can_ask_others() {
            self.asking = None;
            return;
        }
        if self.asking.is_some() {
            return;
        }
        let sources = self.reads.sources.clone();
        self.asking = Some(cx.spawn(async move |this, cx| {
            loop {
                let snapshot = this.read_with(cx, |this, _| this.snapshot.clone());
                let Ok(snapshot) = snapshot else { return };
                let Some(snapshot) = snapshot else {
                    // The first reading isn't there yet.
                    cx.background_executor().timer(WATCHES).await;
                    continue;
                };
                let sources = sources.clone();
                let ask = move || sources.ask_others(&expected(&snapshot, None));
                cx.background_executor().spawn(async move { drop(ask()) }).await;
                if this.update(cx, |this, cx| this.make(cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(Sources::EVERY).await;
            }
        }));
    }

    /// Wants readings, or no more.
    fn look(&mut self, cx: &mut Context<Self>) {
        let is_followed = self.is_shown && !self.is_paused && self.is_on;
        let reads_use = is_followed && self.section == Section::Processes;
        self.reads.hands.clone().follow_containers(cx.entity_id(), is_followed, reads_use, cx);
        if !is_followed {
            (self.want, self.asking) = (None, None);
            return;
        }
        self.ask_others(cx);
        let sampler = self.reads.readings.read(cx).sampler().clone();
        let demand = self.demand();
        match &self.want {
            Some(want) => want.change(demand, self.every),
            None => self.want = Some(sampler.want(demand, self.every)),
        }
        // Somebody else may have asked for the same a moment ago.
        if sampler.latest().is_some_and(|it| sampler.age(&it) < self.every) {
            self.read(cx);
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.want.is_none() {
            return;
        }
        let Some(snapshot) = self.reads.readings.read(cx).sampler().latest() else { return };
        // One made for somebody else says too little.
        let is_known = self.snapshot.as_ref().is_some_and(|it| it.number == snapshot.number);
        if !is_known && snapshot.demand.covers(&Demand::everything()) {
            self.reads.observe(&snapshot, cx);
            self.snapshot = Some(snapshot);
            self.make(cx);
        }
    }

    /// The person wants to see it otherwise.
    pub fn ask(&mut self, cx: &mut Context<Self>) {
        self.is_asked = true;
        self.make(cx);
        cx.notify();
    }

    fn view(&self) -> View {
        let part = self.part();
        let mut view = View {
            scope: part.scope.clone(),
            grouping: self.grouping,
            is_tree: self.is_tree,
            folds: self.folds.clone(),
            everyone: self.everyone,
            connections: self.connections,
            unix: self.lists_unix,
            reveal: self.reveal,
            ..View::default()
        };
        if let Some(sort) = &part.listing.sort {
            let is_ascending = !sort.is_descending;
            match sort.column {
                Col::Process(by) => view.sort = Sort { by, is_ascending },
                Col::Port(by) => view.port_sort = Sort { by, is_ascending },
            }
        }
        let filter = part.filter.clone();
        match self.section {
            Section::Listening => view.port_filter = filter,
            Section::Processes | Section::LeftBehind => view.filter = filter,
        }
        view
    }

    /// Makes the rows, one time after the other.
    fn make(&mut self, cx: &mut Context<Self>) {
        let Some(snapshot) = self.snapshot.clone() else { return };
        if self.making.is_some() {
            self.is_due = true;
            return;
        }
        let is_asked = std::mem::take(&mut self.is_asked);
        let (leads, wants_port) = (self.reveal.is_some(), self.wanted.is_some());
        let job = Job {
            snapshot,
            context: self.reads.readings.read(cx).sampler().context(),
            known: self.reads.known(cx),
            before: self.census.clone(),
            ended: self.ended_before.clone(),
            endings: self.reads.holding.read(cx).endings(),
            view: self.view(),
            section: self.section,
            sources: self.reads.sources.clone(),
            others: self.asks_others,
            containers: self.reads.hands.containers(cx),
            chosen: self.part().listing.chosen.single().cloned(),
        };
        let made = cx.background_executor().spawn(async move { job.make() });
        self.making = Some(cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.making = None;
                let Fresh { made, closer, computer } = made;
                this.land(made, is_asked, cx);
                let before = std::mem::take(&mut this.computer);
                this.computer = this.drawn(before, &computer, true, cx);
                this.look_closely(closer, cx);
                if leads {
                    this.lead(cx);
                }
                if wants_port {
                    this.lead_to_port(cx);
                    this.look_closely(None, cx);
                }
                if std::mem::take(&mut this.is_due) {
                    this.make(cx);
                }
            });
        }));
    }

    fn land(&mut self, next: Made, is_asked: bool, cx: &mut Context<Self>) {
        let before = self.census.replace(next.census.clone());
        let is_held = !is_asked && self.part().listing.hold.holds(Instant::now());
        let shown = self.shown.take().filter(|it| is_held && it.section == next.section);
        let before = match shown {
            Some(shown) => {
                let page = Arc::new(shown.page.held(&next.page));
                let census = next.census.clone();
                self.shown = Some(Made { page, census, ..shown.clone() });
                let waited = self.waiting.replace(next);
                self.release(cx);
                (before, Some(shown), waited)
            }
            None => {
                let waited = self.waiting.take();
                self.show(next);
                (before, None, waited)
            }
        };
        cx.background_executor().spawn(async move { drop(before) }).detach();
        cx.notify();
    }

    /// Shows what waits as soon as the person leaves the list alone.
    fn release(&mut self, cx: &mut Context<Self>) {
        if self.releasing.is_some() {
            return;
        }
        self.releasing = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(WATCHES).await;
                let is_over = this.update(cx, |this, cx| {
                    if this.waiting.is_some() && this.part().listing.hold.holds(Instant::now()) {
                        return false;
                    }
                    this.releasing = None;
                    if let Some(next) = this.waiting.take() {
                        this.show(next);
                        this.look_closely(None, cx);
                    }
                    true
                });
                if is_over.unwrap_or(true) {
                    return;
                }
            }
        }));
    }

    fn show(&mut self, next: Made) {
        let places = next.places.clone();
        self.shown = Some(next);
        // Of a list that isn't in sight nothing is known.
        if self.part_mut().listing.chosen.keep(|it| places.contains_key(it)) {
            self.said = None;
        }
        if self.follows
            && let Some(at) = self.part().listing.chosen.single().and_then(|it| places.get(it))
        {
            self.part().listing.show(*at);
        }
    }

    pub fn is_held(&self) -> bool {
        self.waiting.is_some()
    }

    // The chosen row.

    /// What was made of the chosen row is shown, if it is still the chosen one;
    /// else it is made now, of what is shown.
    fn look_closely(&mut self, fresh: Option<Closer>, cx: &mut Context<Self>) {
        let chosen = self.part().listing.chosen.single().cloned();
        let before = self.closer.take();
        let is_it = |it: &Closer| Some(&it.at) == chosen.as_ref();
        let id = |it: &Option<Closer>| it.as_ref().and_then(Closer::id);
        let old = id(&before);
        self.closer = fresh.filter(is_it).or_else(|| {
            let (at, made) = chosen.as_ref().zip(self.made())?;
            Closer::of(at, &made.census, &made.page)
        });
        // One that ended a moment ago is there until its row goes.
        self.closer = self.closer.take().or(before.filter(is_it));
        let new = id(&self.closer);
        let of = |of: fn(&Closer) -> &Vec<Named>| self.closer.as_ref().map(of).cloned();
        let ended = || Some(of_ended(self.chosen_ended()?.process.id, &self.census()?.snapshot));
        let (own, under) = (of(|it| &it.charts).or_else(ended), of(|it| &it.under));
        let (charts, below) = (std::mem::take(&mut self.charts), std::mem::take(&mut self.under));
        self.charts = self.drawn(charts, &own.unwrap_or_default(), false, cx);
        self.under = self.drawn(below, &under.unwrap_or_default(), false, cx);
        if old != new {
            if self.files.take().is_some() && new.is_some() {
                self.read_files(cx);
            }
            self.look(cx);
        }
        cx.notify();
    }

    pub fn chose_another(&mut self, cx: &mut Context<Self>) {
        (self.said, self.wanted, self.chosen_ended) = (None, None, None);
        self.look_closely(None, cx);
    }

    pub fn chose_ended(&mut self, cx: &mut Context<Self>) {
        (self.said, self.wanted) = (None, None);
        self.look_closely(None, cx);
    }

    pub fn show_detail(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        self.shows_detail = is_shown;
        self.look(cx);
        cx.notify();
    }

    /// Read when somebody asks, and of the next one that is chosen too.
    pub fn show_files(&mut self, cx: &mut Context<Self>) {
        self.shows_detail = true;
        self.read_files(cx);
        self.look(cx);
        cx.notify();
    }

    fn read_files(&mut self, cx: &mut Context<Self>) {
        let process = self.closer.as_ref().and_then(|it| it.process.as_ref());
        let Some(id) = process.filter(|it| it.row.is_own).map(|it| it.row.id()) else {
            self.files = Some(Files::Gone);
            return;
        };
        self.files = Some(Files::Reading);
        let files = self.reads.files.clone();
        let read = cx.background_executor().spawn(async move { files.read(id) });
        self.reading_files = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.files = Some(read.map_or(Files::Gone, Files::Read));
                cx.notify();
            });
        }));
    }

    /// `is_elsewhere`: in the default browser, whatever the settings say.
    pub fn open_url(&mut self, is_elsewhere: bool, cx: &mut Context<Self>) {
        match self.closer.as_ref().and_then(|it| {
            let port = it.site()?;
            Some((port.url.clone()?, port.tab))
        }) {
            Some((url, _)) if is_elsewhere => cx.open_url(&url),
            Some((url, tab)) => self.reads.hands.clone().open(&url, tab, cx),
            None if self.part().listing.chosen.is_empty() => self.refuse(NOTHING_CHOSEN, cx),
            None => self.refuse("It has no one address to open in a browser", cx),
        }
    }

    // Being led to a row.

    /// To a process, wherever it is: nothing hides it.
    pub fn reveal(&mut self, id: Id, cx: &mut Context<Self>) {
        self.reveal_after(id, 0, cx);
    }

    /// `after`: the reading that is too old to say that it has ended.
    pub(crate) fn reveal_after(&mut self, id: Id, after: u64, cx: &mut Context<Self>) {
        self.go(Section::Processes, cx);
        self.set_filter("", cx);
        self.widen_to(id);
        // Last: rows that were asked for before this don't lead to it.
        (self.reveal, self.after) = (Some(id), after);
        self.ask(cx);
    }

    /// Nothing hides it that hides others too. Whether anything did.
    fn widen_to(&mut self, id: Id) -> bool {
        let Some((row, census)) = self.row(id).zip(self.census.as_ref()) else { return false };
        let is_others = !row.is_own && !self.everyone;
        let is_out = !self.part().scope.has(row, &census.context);
        let above = census.snapshot.table.ancestors(id).map(|it| Fold::Process(it.id));
        let above = above.filter(|it| self.folds.get(it) != Some(&false));
        let above: Vec<_> = above.map(|it| (it, false)).collect();
        let is_folded = !above.is_empty();
        self.folds.extend(above);
        self.everyone |= is_others;
        if is_out {
            self.part_mut().scope = Scope::Computer;
        }
        is_others || is_out || is_folded
    }

    /// The rows that are being made are made once more, whatever is held.
    pub(crate) fn again(&mut self) {
        (self.is_asked, self.is_due) = (true, true);
    }

    /// The row that was asked for is chosen, and what is around it stays open.
    fn lead(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.reveal.take() else { return };
        let Some(made) = self.shown.clone().filter(|it| it.section == Section::Processes) else {
            return;
        };
        let name = At::fold(Fold::Process(id));
        let items = &made.page.items;
        let Some(at) = made.places.get(&name).copied() else {
            let more = items.iter().filter(|it| matches!(it, Item::More { .. }));
            let more = more.filter_map(|it| it.key());
            // What a long group leaves out may have such a group in it again.
            let more: Vec<_> = more
                .filter(|it| self.folds.get(it) != Some(&false))
                .map(|it| (it, false))
                .collect();
            let number = made.census.snapshot.number;
            if self.row(id).is_none() && number <= self.after {
                self.reveal = Some(id);
            } else if self.widen_to(id) {
                self.reveal = Some(id);
                self.again();
            } else if self.row(id).is_none() {
                self.said = Some("It has ended.".into());
            } else if more.is_empty() {
                self.said = Some("The list doesn’t show it now.".into());
            } else {
                self.folds.extend(more);
                self.reveal = Some(id);
                self.again();
            }
            return;
        };
        let mut depth = items[at].depth();
        for item in items[..at].iter().rev() {
            if item.depth() < depth {
                depth = item.depth();
                self.folds.extend(item.key().map(|it| (it, false)));
            }
        }
        let listing = &mut self.part_mut().listing;
        listing.chosen.one(name);
        listing.show(at);
        self.chosen_ended = None;
        self.look_closely(None, cx);
    }

    // What there is.

    pub fn part(&self) -> &Part {
        &self.parts[self.section as usize]
    }

    pub fn part_mut(&mut self) -> &mut Part {
        &mut self.parts[self.section as usize]
    }

    /// The rows in sight. One of another section is none of them, for the
    /// moment until its own are made.
    pub fn made(&self) -> Option<&Made> {
        self.shown.as_ref().filter(|it| it.section == self.section)
    }

    #[cfg(test)]
    pub fn items(&self) -> &[Item] {
        self.made().map_or(&[], |it| crate::making::items(&it.page, it.section))
    }

    pub fn page(&self) -> Option<&Page> {
        self.shown.as_ref().map(|it| &*it.page)
    }

    pub fn row(&self, id: Id) -> Option<&Arc<Row>> {
        self.census.as_ref()?.row(id)
    }

    pub fn census(&self) -> Option<&Arc<Census>> {
        self.census.as_ref()
    }

    /// What can be done to it, by the last reading.
    pub fn offers(&self, id: Id) -> Vec<Offer> {
        self.census.as_ref().map(|it| offers_of(id, it)).unwrap_or_default()
    }

    /// The port of a row in Listening.
    pub fn port(&self, at: &At) -> Option<&PortRow> {
        let At::Port(id) = at else { return None };
        self.made()?.page.ports.iter().find(|it| *it.id == **id)
    }

    #[cfg(test)]
    pub fn census_id(&self, pid: u32) -> Id {
        let rows = &self.census.as_ref().unwrap().rows;
        rows.iter().map(|it| it.id()).find(|it| it.pid == pid).unwrap()
    }

    /// The processes that the chosen rows are about, in their order.
    pub fn chosen(&self) -> Vec<Id> {
        let page = self.made().map(|it| &it.page);
        let holder = |id: &Arc<str>| page?.ports.iter().find(|it| *it.id == **id)?.holder;
        let names = resource_list::chosen_names(self);
        let process = |it: &At| match it {
            At::Item(name) => name.process(),
            At::Port(id) => holder(id),
        };
        names.iter().filter_map(process).collect()
    }

    // What the person does.

    pub fn go(&mut self, section: Section, cx: &mut Context<Self>) {
        self.wanted = None;
        if self.section != section {
            self.section = section;
            self.said = None;
            let filter = self.part().filter.clone();
            self.filter.update(cx, |field, cx| field.set_text(&filter, cx));
            self.look(cx);
            self.ask(cx);
        }
    }

    pub fn set_filter(&mut self, filter: &str, cx: &mut Context<Self>) {
        self.wanted = None;
        if self.part().filter != filter {
            filter.clone_into(&mut self.part_mut().filter);
            self.ask(cx);
        }
        if self.filter.read(cx).text() != filter {
            self.filter.update(cx, |field, cx| field.set_text(filter, cx));
        }
    }

    fn filter_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                self.set_filter(&text, cx);
            }
            FieldEvent::Entered(_) => window.focus(&self.focus, cx),
            FieldEvent::Escaped => {
                self.set_filter("", cx);
                window.focus(&self.focus, cx);
            }
            FieldEvent::Copied(_) | FieldEvent::Pasted => {
                let _ = self.window.update(cx, |it, cx| it.field_said(field, event, cx));
            }
        }
    }

    pub fn fold(&mut self, fold: Fold, is_folded: bool, cx: &mut Context<Self>) {
        self.folds.insert(fold, is_folded);
        self.ask(cx);
    }

    pub fn set_grouping(&mut self, grouping: Grouping, cx: &mut Context<Self>) {
        self.grouping = grouping;
        self.ask(cx);
    }

    pub fn set_everyone(&mut self, everyone: bool, cx: &mut Context<Self>) {
        (self.everyone, self.has_said_everyone) = (everyone, true);
        self.ask(cx);
    }

    pub fn pause(&mut self, cx: &mut Context<Self>) {
        self.is_paused = !self.is_paused;
        self.look(cx);
        cx.notify();
    }

    pub fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        self.wanted = None;
        if self.part().scope != scope {
            self.part_mut().scope = scope;
            self.ask(cx);
        }
    }

    /// The tab that a step inwards goes to: the chosen row's, else the one in
    /// front.
    fn tab(&self, cx: &App) -> Option<TabId> {
        let chosen = self.chosen();
        let row = chosen.first().and_then(|it| self.row(*it));
        row.and_then(|it| it.shown_tab()).or_else(|| {
            let tab = self.window.read_with(cx, |it, _| it.tabs().selected_id()).ok()??;
            Some(TabId(tab.number()))
        })
    }

    fn checkout_of(&self, tab: Option<TabId>) -> Option<String> {
        self.census.as_ref()?.context.tab(tab?)?.checkout.clone()
    }

    pub fn step_scope(&mut self, is_wider: bool, cx: &mut Context<Self>) {
        let scope = &self.part().scope;
        let next = if is_wider {
            let tab = if let Scope::Tab(tab) = scope { Some(*tab) } else { None };
            scope.wider(self.checkout_of(tab).as_deref())
        } else {
            let tab = self.tab(cx);
            scope.narrower(self.checkout_of(tab).as_deref(), tab)
        };
        match next {
            Some(next) => self.set_scope(next, cx),
            None if is_wider => self.refuse("It is the whole computer already", cx),
            None => self.refuse("There is nothing narrower", cx),
        }
    }

    pub fn scope_title(&self) -> Option<String> {
        let context = self.census.as_ref().map(|it| &it.context);
        Some(match &self.part().scope {
            Scope::Computer => return None,
            Scope::AllTabs => "All tabs".to_owned(),
            Scope::Checkout(path) => overterm_activity::text::folder_name(path).to_owned(),
            Scope::Tab(id) => {
                let title = context.and_then(|it| it.tab(*id)).map(|it| it.title.as_str());
                title.map_or_else(|| "A closed tab".to_owned(), |it| format!("“{it}”"))
            }
        })
    }

    /// What a key or a line of the menu can't do now, and why.
    pub fn refuse(&mut self, why: impl Into<String>, cx: &mut Context<Self>) {
        self.said = Some(why.into());
        cx.notify();
    }

    /// In a box over the window: the page isn't there to say it on.
    pub fn tell(&self, title: String, why: String, cx: &mut App) {
        let own = self.own;
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| {
                let read = window.prompt(PromptLevel::Info, &title, Some(&why), &["OK"], cx);
                cx.background_executor().spawn(read).detach();
            });
        });
    }

    /// With the window, once the page is done with what it is at.
    pub fn with_window(
        &self,
        window: &mut Window,
        cx: &mut App,
        does: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) {
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| does(it, window, cx));
        });
    }
}

fn detail(page: &mut ActivityPage) -> &mut resource_list::Detail {
    &mut page.detail
}

impl Render for ActivityPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let line = || div().flex_none().bg(theme.border);
        let empty = self.empty();
        let list = resource_list::list(self, "activity", Some(empty), window, cx);
        let beside = self.beside(cx);
        let list = resource_list::with_detail(self, detail, list, beside, &theme, cx);
        let (ended, status) = (self.ended_list(cx), self.status(cx));
        let reserved = self.reserved(cx);
        let body = resource_list::beside_side(div())
            .flex()
            .flex_col()
            .h_full()
            .child(self.head(cx))
            .child(line().h(px(1.0)).w_full())
            .child(div().flex_1().min_h_0().child(list))
            .children(
                ended.map(|it| div().flex_none().border_t_1().border_color(theme.border).child(it)),
            )
            .children(status.map(|it| {
                div().flex_none().w_full().border_t_1().border_color(theme.border).child(it)
            }))
            .children(reserved);
        div()
            .id("activity page")
            .track_focus(&self.focus)
            .key_context("Activity")
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(Self::copy))
            .relative()
            .size_full()
            .flex()
            .bg(theme.term)
            .text_color(theme.text)
            .text_size(px(12.0))
            .child(self.side(cx))
            .child(line().w(px(1.0)).h_full())
            .child(body)
            .children(self.shows_keys.then(|| self.sheet(cx)))
            .children(self.bar.as_ref().map(|(bar, _)| bar.clone()))
    }
}
