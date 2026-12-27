//! What the page shows, what the person made of it, and when it reads.

use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, FocusHandle, Render, Subscription, Task, WeakEntity, Window, div,
    prelude::*, px,
};
use overterm_activity::column::Sort;
use overterm_activity::context::TabId;
use overterm_activity::list::{Fold, Folds, Grouping, Item, Scope};
use overterm_activity::page::{Beside, Census, Page, Section, View};
use overterm_activity::ports::Others;
use overterm_activity::process::{Id, Os};
use overterm_activity::row::Row;
use overterm_activity::sampler::Want;
use overterm_activity::snapshot::{Demand, Snapshot};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_info::Readings;
use overterm_resource_list::{self as resource_list, Listing};
use overterm_window::{ChromeTheme, Workspace};

use crate::making::{At, Job, Made};
use crate::rows::{Col, columns};

/// What the person set for the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Wishes {
    /// Off: the page reads nothing.
    pub is_on: bool,
    /// Other users' processes too, until the page is told otherwise.
    pub everyone: bool,
    /// Between two readings while the page shows.
    pub every: Duration,
}

impl Default for Wishes {
    fn default() -> Self {
        Self { is_on: true, everyone: true, every: Duration::from_secs(2) }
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
    readings: Entity<Readings>,
    pub window: WeakEntity<Workspace>,
    wishes: Rc<dyn Fn(&App) -> Wishes>,
    pub every: Duration,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub filter: Entity<Field>,

    is_shown: bool,
    pub is_on: bool,
    pub is_paused: bool,
    /// While this is there the computer is read.
    want: Option<Want>,

    pub section: Section,
    parts: [Part; 3],
    pub grouping: Grouping,
    pub is_tree: bool,
    pub everyone: bool,
    /// The person's word on it, which the settings don't change.
    has_said_everyone: bool,
    pub connections: bool,
    folds: Folds,
    /// The chosen row stays in sight wherever it moves.
    pub follows: bool,
    /// What a key couldn't do, until the next key or the next choice.
    pub said: Option<String>,
    pub shows_keys: bool,

    /// What is known of ports by asking others.
    beside: Arc<Beside>,
    snapshot: Option<Arc<Snapshot>>,
    /// The last that was made: the next goes on from it.
    census: Option<Arc<Census>>,
    pub shown: Option<Made>,
    /// The order is held, and this comes when it isn't any more.
    waiting: Option<Made>,
    releasing: Option<Task<()>>,
    making: Option<Task<()>>,
    /// Something changed while the rows were made.
    is_due: bool,
    /// What the person changed is shown at once, whatever is held.
    is_asked: bool,
    reveal: Option<Reveal>,
    _hearing: [Subscription; 2],
}

/// A process that the person was led to.
#[derive(Clone, Copy)]
struct Reveal {
    id: Id,
    /// What its group doesn't list for its length is unfolded, once.
    is_second: bool,
}

impl ActivityPage {
    pub fn new(
        readings: Entity<Readings>,
        workspace: WeakEntity<Workspace>,
        wishes: Rc<dyn Fn(&App) -> Wishes>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter  /", cx));
        let hearing = [
            cx.observe(&readings, |this, _, cx| this.read(cx)),
            here::subscribe(&filter, window, cx, Self::filter_said),
        ];
        let part = |section| Part {
            listing: columns(section),
            scope: Scope::default(),
            filter: String::new(),
        };
        let Wishes { is_on, everyone, every } = Wishes::default();
        Self {
            readings,
            window: workspace,
            wishes,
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
            folds: Folds::new(),
            follows: false,
            said: None,
            shows_keys: false,
            beside: Arc::new(Beside { others: others(Os::HERE), ..Beside::default() }),
            snapshot: None,
            census: None,
            shown: None,
            waiting: None,
            releasing: None,
            making: None,
            is_due: false,
            is_asked: false,
            reveal: None,
            _hearing: hearing,
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Context<Self>) {
        self.theme = *theme;
        let selection = theme.accent.opacity(0.4);
        let colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        self.filter.update(cx, |field, _| field.colors = colors);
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
            if !self.has_said_everyone {
                self.everyone = wishes.everyone;
            }
        } else {
            self.said = None;
            self.shows_keys = false;
            (self.is_due, self.is_asked, self.reveal) = (false, false, None);
            (self.making, self.releasing) = (None, None);
            let all = (self.shown.take(), self.waiting.take(), self.census.take());
            let all = (all, self.snapshot.take());
            cx.background_executor().spawn(async move { drop(all) }).detach();
        }
        self.look(cx);
        cx.notify();
    }

    /// Wants readings, or no more.
    fn look(&mut self, cx: &mut Context<Self>) {
        if !self.is_shown || self.is_paused || !self.is_on {
            self.want = None;
            return;
        }
        let sampler = self.readings.read(cx).sampler().clone();
        self.want = Some(sampler.want(Demand::everything(), self.every));
        // Somebody else may have asked for the same a moment ago.
        if sampler.latest().is_some_and(|it| sampler.age(&it) < self.every) {
            self.read(cx);
        }
    }

    fn read(&mut self, cx: &mut Context<Self>) {
        if self.want.is_none() {
            return;
        }
        let Some(snapshot) = self.readings.read(cx).sampler().latest() else { return };
        // One made for somebody else says too little.
        let is_known = self.snapshot.as_ref().is_some_and(|it| it.number == snapshot.number);
        if !is_known && snapshot.demand.covers(&Demand::everything()) {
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
            reveal: self.reveal.map(|it| it.id),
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
        let leads = self.reveal.is_some();
        let job = Job {
            snapshot,
            context: self.readings.read(cx).sampler().context(),
            before: self.census.clone(),
            view: self.view(),
            section: self.section,
            beside: self.beside.clone(),
        };
        let made = cx.background_executor().spawn(async move { job.make() });
        self.making = Some(cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.making = None;
                this.land(made, is_asked, cx);
                if leads {
                    this.lead(cx);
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
                        cx.notify();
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

    // Being led to a row.

    /// To a process, wherever it is: nothing hides it.
    pub fn reveal(&mut self, id: Id, cx: &mut Context<Self>) {
        self.go(Section::Processes, cx);
        self.set_filter("", cx);
        if let Some((row, census)) = self.row(id).zip(self.census.as_ref()) {
            let (is_own, is_in) = (row.is_own, self.part().scope.has(row, &census.context));
            self.everyone |= !is_own;
            if !is_in {
                self.part_mut().scope = Scope::Computer;
            }
        }
        if let Some(snapshot) = &self.snapshot {
            let above = snapshot.table.ancestors(id).map(|it| (Fold::Process(it.id), false));
            self.folds.extend(above);
        }
        // Last: rows that were asked for before this don't lead to it.
        self.reveal = Some(Reveal { id, is_second: false });
        self.ask(cx);
    }

    /// The row that was asked for is chosen, and what is around it stays open.
    fn lead(&mut self, cx: &mut Context<Self>) {
        let Some(Reveal { id, is_second }) = self.reveal.take() else { return };
        let Some(made) = self.shown.clone().filter(|it| it.section == Section::Processes) else {
            return;
        };
        let name = At::fold(Fold::Process(id));
        let items = &made.page.items;
        let Some(at) = made.places.get(&name).copied() else {
            let more = items.iter().filter(|it| matches!(it, Item::More { .. }));
            let more: Vec<_> = more.filter_map(|it| Some((it.key()?, false))).collect();
            if !is_second && !more.is_empty() && self.row(id).is_some() {
                self.folds.extend(more);
                self.reveal = Some(Reveal { id, is_second: true });
                (self.is_asked, self.is_due) = (true, true);
            } else {
                self.said = Some("It has ended.".into());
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
        cx.notify();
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
        if self.section != section {
            self.section = section;
            self.said = None;
            let filter = self.part().filter.clone();
            self.filter.update(cx, |field, cx| field.set_text(&filter, cx));
            self.ask(cx);
        }
    }

    pub fn set_filter(&mut self, filter: &str, cx: &mut Context<Self>) {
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

    pub fn others(&self) -> &Others {
        &self.beside.others
    }

    /// What a key or a line of the menu can't do now, and why.
    pub fn refuse(&mut self, why: impl Into<String>, cx: &mut Context<Self>) {
        self.said = Some(why.into());
        cx.notify();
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

/// Of whom Linux and Windows tell with everything else, and macOS doesn't.
fn others(os: Os) -> Others {
    match os {
        Os::Mac => Others::Off,
        Os::Linux => Others::Known { with_process: false },
        Os::Windows => Others::Known { with_process: true },
    }
}

impl Render for ActivityPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let line = || div().flex_none().bg(theme.border);
        let empty = self.empty();
        let list = resource_list::list(self, "activity", Some(empty), window, cx);
        let status = self.status(cx);
        let body = div()
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .h_full()
            .child(self.head(cx))
            .child(line().h(px(1.0)).w_full())
            .child(div().flex_1().min_h_0().child(list))
            .children(status.map(|it| {
                div().flex_none().w_full().border_t_1().border_color(theme.border).child(it)
            }));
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
    }
}
