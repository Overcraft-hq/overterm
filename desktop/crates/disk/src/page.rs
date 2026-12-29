//! What the page shows, what the person made of it, and when it reads.

use std::cell::Cell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use gpui::{
    App, Bounds, Context, Entity, FocusHandle, Pixels, Render, Subscription, Task, WeakEntity,
    Window, div, prelude::*, px,
};
use jiff::Timestamp;
use overterm_disk::census::Want;
use overterm_disk::checkout::Checkout;
use overterm_disk::checkouts::{Group, Grouping, Id};
use overterm_disk::grew::Checkpoints;
use overterm_disk::meter::{self, Meter};
use overterm_disk::snapshots::Snapshots;
use overterm_disk::system::Os;
use overterm_disk::{guard, kept};
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_layout::TabId;
use overterm_resource_list::{self as resource_list, Bar, Listing};
use overterm_window::{ChromeTheme, Workspace};

use crate::around::Docker;
use crate::compared;
use crate::folders::{Open, Ticked};
use crate::hands::Hands;
use crate::known::{self, Listed, OfTab, Tabs};
use crate::making::{At, Counts, Job, Made, Row};
use crate::reads::Reads;
use crate::remembering::Looks;
use crate::rows::{Col, Section, columns};

/// What the person set for the page.
#[derive(Clone, Debug, PartialEq)]
pub struct Wishes {
    /// Off: the page reads nothing.
    pub is_on: bool,
    /// So many gigabytes free are little.
    pub low: f64,
    /// What an earlier run read is shown until it is read again.
    pub keeps: bool,
    /// So are the sizes that a later reading is compared with.
    pub history: bool,
    pub docker: Docker,
}

impl Default for Wishes {
    fn default() -> Self {
        let docker = Docker { is_on: true, ..Docker::default() };
        Self { is_on: true, low: 10.0, keeps: true, history: true, docker }
    }
}

/// How much of the computer Checkouts is about.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) enum Scope {
    #[default]
    Computer,
    /// One checkout, whichever tab is in front.
    Checkout(PathBuf),
    /// That of the tab in front.
    Tab,
}

pub(crate) struct Part {
    pub listing: Listing<At, Col>,
    pub filter: String,
}

pub(crate) struct DiskPage {
    pub reads: Reads,
    pub hands: Rc<dyn Hands>,
    pub window: WeakEntity<Workspace>,
    wishes: Rc<dyn Fn(&App) -> Wishes>,
    pub wished: Wishes,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub filter: Entity<Field>,

    pub is_shown: bool,
    pub section: Section,
    pub parts: [Part; Section::ALL.len()],
    pub grouping: Grouping,
    pub scope: Scope,
    pub folded: HashSet<Group>,
    /// What Folders shows.
    pub open: Option<Open>,
    /// What grew or shrank in it, in place of what is in it.
    pub shows_changes: bool,
    pub shows_map: bool,
    /// Where the treemap was drawn last.
    pub map_at: Rc<Cell<Bounds<Pixels>>>,
    /// The checkpoint that the person picked in What Grew.
    pub since: Option<Timestamp>,
    /// `None`: not asked yet since Volume is on screen.
    pub snapshots: Option<Snapshots>,
    pub reading_snapshots: Option<Task<()>>,
    pub ticked: Ticked,
    /// Chosen as soon as it is among the rows.
    pub choose_next: Option<At>,
    /// What was done last. It stands though the rows it is about went.
    pub done: Option<String>,
    /// Something is being asked about, or done.
    pub is_acting: bool,
    /// The person asked for what is in Downloads.
    downloads: Option<PathBuf>,
    /// What a key couldn't do, until the next key or the next choice.
    pub said: Option<String>,
    pub shows_keys: bool,
    /// `:`, while it is asked for.
    pub bar: Option<(Entity<Bar<Section>>, Subscription)>,

    // What is known of the tabs.
    pub tabs: Tabs,
    /// The checkout of the tab in front, as the window calls it.
    front: Option<PathBuf>,
    listed: Option<Listed>,
    pub known: Arc<[Checkout]>,
    is_gathering: bool,
    listing: Option<Task<()>>,
    /// Tabs came or went while the checkouts were listed.
    is_listed_anew: bool,

    // What is read while the page is there.
    wants: HashMap<PathBuf, Want>,
    looks_at_tools: Option<meter::Look>,
    /// Docker's engine is asked what its own takes.
    asks_docker: Option<Task<()>>,
    looks_at_agents: Option<meter::Look>,
    looks_at_volumes: Option<guard::Look>,
    kept: Arc<Vec<kept::Reading>>,
    reading_kept: Option<Task<()>>,

    pub shown: Option<Made>,
    making: Option<Task<()>>,
    /// Something changed while the rows were made.
    is_due: bool,
    /// How it is remembered now.
    pub looks: Looks,
    _hearing: Vec<Subscription>,
    /// In place of the windows' tabs, and the checkout in front.
    #[cfg(test)]
    pub made_up: Option<(Tabs, Option<PathBuf>)>,
}

impl DiskPage {
    pub fn new(
        reads: Reads,
        hands: Rc<dyn Hands>,
        workspace: WeakEntity<Workspace>,
        wishes: Rc<dyn Fn(&App) -> Wishes>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let filter = cx.new(|cx| Field::new("Filter  /", cx));
        let mut hearing = vec![
            cx.observe(&reads.news, |this, _, cx| this.heard(cx)),
            here::subscribe(&filter, window, cx, Self::filter_said),
            cx.observe_self(Self::remember),
        ];
        // A tab is in another checkout, has another title, runs something.
        if let Some(it) = workspace.upgrade() {
            hearing.push(cx.observe(&it, |this, _, cx| this.gather(cx)));
        }
        let part = |section| Part { listing: columns(section), filter: String::new() };
        let mut page = Self {
            reads,
            hands,
            window: workspace,
            wishes,
            wished: Wishes::default(),
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            filter,
            is_shown: false,
            section: Section::Checkouts,
            parts: Section::ALL.map(part),
            grouping: Grouping::Repository,
            scope: Scope::Computer,
            folded: HashSet::new(),
            open: None,
            shows_changes: false,
            shows_map: false,
            map_at: Rc::default(),
            since: None,
            snapshots: None,
            reading_snapshots: None,
            ticked: Ticked::default(),
            choose_next: None,
            done: None,
            is_acting: false,
            downloads: None,
            said: None,
            shows_keys: false,
            bar: None,
            tabs: Tabs::default(),
            front: None,
            listed: None,
            known: Arc::default(),
            is_gathering: false,
            listing: None,
            is_listed_anew: false,
            wants: HashMap::new(),
            looks_at_tools: None,
            asks_docker: None,
            looks_at_agents: None,
            looks_at_volumes: None,
            kept: Arc::default(),
            reading_kept: None,
            shown: None,
            making: None,
            is_due: false,
            looks: Looks::default(),
            _hearing: hearing,
            #[cfg(test)]
            made_up: None,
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
        cx.notify();
    }

    // Reading.

    /// Off screen nothing is read, and nothing of what was is kept here: only
    /// how the person has the lists.
    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Context<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        if is_shown {
            self.wished = (self.wishes)(cx);
            self.tell_meter();
            self.read_kept(cx);
            self.gather(cx);
        } else {
            self.keep(cx);
            self.take(cx);
            // Such a folder may take minutes: it isn’t read anew for being seen again.
            if let Some(open) = self.open.as_mut().filter(|it| it.is_chosen) {
                open.is_asked = false;
            }
            (self.snapshots, self.reading_snapshots) = (None, None);
            (self.said, self.shows_keys, self.bar) = (None, false, None);
            (self.is_due, self.is_listed_anew) = (false, false);
            (self.making, self.listing, self.listed) = (None, None, None);
            self.kept = Arc::default();
            let shown = self.shown.take();
            cx.background_executor().spawn(async move { drop(shown) }).detach();
        }
        self.look(cx);
        cx.notify();
    }

    fn is_reading(&self) -> bool {
        self.is_shown && self.wished.is_on
    }

    /// Wants readings of what is in sight, and of nothing else.
    pub fn look(&mut self, cx: &mut Context<Self>) {
        let is_reading = self.is_reading();
        if !is_reading {
            self.looks_at_volumes = None;
        } else if self.looks_at_volumes.is_none() {
            let checkouts = self.known.iter().map(|it| it.path.clone());
            self.reads.minds(self.wished.low, checkouts, cx);
            self.looks_at_volumes = Some(self.reads.guard.look());
        }
        let looks = |own: Section| {
            let is_shown = self.section == own || self.section == Section::Grew;
            is_reading && is_shown && self.listed.is_some()
        };
        let (tools, agents) = (looks(Section::Tools), looks(Section::Agents));
        if !tools {
            (self.looks_at_tools, self.asks_docker) = (None, None);
        } else if self.looks_at_tools.is_none() {
            self.looks_at_tools = Some(self.reads.meter.look());
            self.ask_docker(cx);
        }
        if !agents {
            self.looks_at_agents = None;
        } else if self.looks_at_agents.is_none() {
            self.looks_at_agents = Some(self.reads.agents.look());
        }
        if is_reading && self.section == Section::Volume && self.reading_snapshots.is_none() {
            self.read_snapshots(cx);
        }
        let mut wanted: HashSet<PathBuf> = match self.section {
            _ if !is_reading => HashSet::new(),
            Section::Checkouts => self.in_scope().into_iter().map(|it| it.path).collect(),
            Section::Grew => self.known.iter().map(|it| it.path.clone()).collect(),
            Section::Folders => {
                self.open.iter().filter(|it| it.is_asked).map(|it| it.root.clone()).collect()
            }
            Section::Tools | Section::Volume | Section::Agents => HashSet::new(),
        };
        if is_reading {
            // One that takes minutes goes on while another section is looked at.
            let is_going = |it: &&Open| {
                it.is_chosen && it.is_asked && self.reads.census.progress(&it.root).is_some()
            };
            wanted.extend(self.open.iter().filter(is_going).map(|it| it.root.clone()));
            // What is ticked is asked about by a young reading.
            wanted.extend(self.ticked.readings.keys().cloned());
        }
        self.wants.retain(|path, _| wanted.contains(path));
        for path in wanted {
            if !self.wants.contains_key(&path) {
                let want = self.reads.census.want(&path, self.how(&path));
                self.wants.insert(path, want);
            }
        }
        self.make(cx);
    }

    /// Something was read.
    fn heard(&mut self, cx: &mut Context<Self>) {
        if self.is_reading() {
            self.follow_ticked();
            self.make(cx);
            cx.notify();
        }
    }

    /// Asks the windows for their tabs, once they are done with what they are at.
    pub fn gather(&mut self, cx: &mut Context<Self>) {
        if !self.is_reading() || self.is_gathering {
            return;
        }
        self.is_gathering = true;
        let (page, context) = (cx.entity().downgrade(), self.reads.sampler.context());
        cx.defer(move |cx| {
            let tabs = known::tabs(&context, cx);
            let _ = page.update(cx, |this, cx| {
                this.is_gathering = false;
                if this.is_shown {
                    let front = this.window.read_with(cx, |it, _| {
                        it.tabs().selected().and_then(|tab| Some(it.checkout(tab)?.top.clone()))
                    });
                    #[cfg(test)]
                    if let Some((tabs, front)) = this.made_up.clone() {
                        return this.gathered(tabs, front, cx);
                    }
                    this.gathered(tabs, front.ok().flatten(), cx);
                }
            });
        });
    }

    fn gathered(&mut self, tabs: Tabs, front: Option<PathBuf>, cx: &mut Context<Self>) {
        let has_moved = self.front != front;
        self.front = front;
        if self.listed.is_some() && self.tabs == tabs {
            if has_moved && self.scope == Scope::Tab {
                self.look(cx);
                cx.notify();
            }
            return;
        }
        let tops =
            |it: &Tabs| -> HashSet<PathBuf> { it.all.iter().map(|tab| tab.top.clone()).collect() };
        let is_same = self.listed.is_some() && tops(&self.tabs) == tops(&tabs);
        self.tabs = tabs;
        if is_same {
            self.combine(cx);
        } else {
            self.list(cx);
        }
    }

    /// Which worktrees there are, asked of git away from the interface.
    pub fn list(&mut self, cx: &mut Context<Self>) {
        if self.listing.is_some() {
            self.is_listed_anew = true;
            return;
        }
        let tops: HashSet<PathBuf> = self.tabs.all.iter().map(|it| it.top.clone()).collect();
        let mut tops: Vec<PathBuf> = tops.into_iter().collect();
        tops.sort();
        let git = self.reads.git.clone();
        let listed =
            cx.background_executor().spawn(async move { known::listed(&tops, git.as_ref()) });
        self.listing = Some(cx.spawn(async move |this, cx| {
            let listed = listed.await;
            let _ = this.update(cx, |this, cx| {
                this.listing = None;
                this.listed = Some(listed);
                this.combine(cx);
                if std::mem::take(&mut this.is_listed_anew) {
                    this.list(cx);
                }
            });
        }));
    }

    fn combine(&mut self, cx: &mut Context<Self>) {
        let Some(listed) = &self.listed else { return };
        let known = listed.checkouts(self.tabs.all.iter().map(OfTab::in_it));
        if self.known != known {
            self.known = known;
            let checkouts = self.known.iter().map(|it| it.path.clone());
            self.reads.minds(self.wished.low, checkouts, cx);
            self.tell_meter();
        }
        self.look(cx);
        cx.notify();
    }

    fn tell_meter(&self) {
        let (checkouts, downloads) = (self.known.to_vec(), self.downloads.clone());
        let about = meter::About { checkouts, docker: self.wished.docker.is_on, downloads };
        self.reads.agents.set_about(about.clone());
        self.reads.meter.set_about(about);
    }

    /// What Docker's own takes, which only its engine knows. The meter wakes the page.
    fn ask_docker(&mut self, cx: &Context<Self>) {
        let docker = self.wished.docker.clone();
        if !docker.is_on || self.looks_at_tools.is_none() {
            return;
        }
        let (around, meter) = (self.reads.around.clone(), self.reads.meter.clone());
        self.asks_docker = Some(cx.background_executor().spawn(async move {
            meter.set_docker(around.sizes(&docker));
        }));
    }

    /// Only because the person asks: a Mac may ask them in turn.
    pub fn look_in_downloads(&mut self, cx: &mut Context<Self>) {
        self.downloads = Some(self.reads.downloads.clone());
        self.tell_meter();
        self.reads.meter.again();
        self.make(cx);
        cx.notify();
    }

    /// The reading of that checkout is made anew, if anybody looks at it.
    pub fn read_again(&self, root: &Path) {
        if let Some(want) = self.wants.get(root) {
            want.again();
        }
    }

    /// What is ticked is what was read last of it.
    pub fn follow_ticked(&mut self) {
        let census = self.reads.census.clone();
        self.ticked.follow(|root| census.latest(root).map(|it| it.reading));
    }

    fn read_kept(&mut self, cx: &mut Context<Self>) {
        let (folder, keeps) = (self.reads.kept.clone(), self.wished.keeps);
        let history = self.wished.history;
        let read = cx.background_executor().spawn(async move {
            if !history {
                compared::sweep(&folder, false);
                let _ = Checkpoints::forget(&folder);
            }
            if keeps {
                return kept::load(&folder, Timestamp::now());
            }
            // The person wants none: neither shown nor there.
            let _ = kept::forget(&folder);
            Vec::new()
        });
        self.reading_kept = Some(cx.spawn(async move |this, cx| {
            let read = read.await;
            let _ = this.update(cx, |this, cx| {
                this.kept = Arc::new(read);
                this.make(cx);
            });
        }));
    }

    /// What this run read, for the next one.
    fn keep(&self, cx: &mut Context<Self>) {
        let Some(made) = self.shown.as_ref().filter(|_| self.wished.keeps && self.wished.is_on)
        else {
            return;
        };
        let of = |(path, it): (&PathBuf, &crate::making::Counted)| {
            kept::Reading::of(path, &it.figures, it.at())
        };
        let newer: Vec<kept::Reading> = made.counts.iter().filter_map(of).collect();
        if newer.is_empty() {
            return;
        }
        let folder = self.reads.kept.clone();
        let write = async move { drop(kept::keep(&folder, newer, Timestamp::now())) };
        cx.background_executor().spawn(write).detach();
    }

    /// Makes the rows, one time after the other.
    pub fn make(&mut self, cx: &mut Context<Self>) {
        // Without the tabs' checkouts nothing true can be said of either list.
        if !self.is_reading() || self.listed.is_none() {
            return;
        }
        if self.making.is_some() {
            self.is_due = true;
            return;
        }
        let part = self.part();
        let is_measured = |it: &Meter| it.measured().is_some() && !it.is_measuring();
        let job = Job {
            section: self.section,
            census: self.reads.census.clone(),
            known: self.known.clone(),
            shown: self.in_scope(),
            wanted: self.wants.keys().cloned().collect(),
            counts: self.counts(),
            kept: self.kept.clone(),
            grouping: self.grouping_shown(),
            folded: self.folded.clone(),
            filter: part.filter.clone(),
            sort: part.listing.sort.as_ref().map(|it| (it.column, it.is_descending)),
            tools: self.reads.meter.list(),
            agents: self.reads.agents.list(),
            is_measured: (is_measured(&self.reads.meter), is_measured(&self.reads.agents)),
            open: self.open.clone(),
            shows_changes: self.shows_changes,
            histories: self.reads.histories.clone(),
            checkpoints: self.reads.checkpoints.clone(),
            since: self.since,
            space: self.reads.guard.volumes().first().map(|it| it.space),
            files: (self.reads.kept.clone(), self.wished.history),
            cleaner: self.reads.cleaner.clone(),
            home: self.reads.home.clone(),
            now: Timestamp::now(),
        };
        let made = cx.background_executor().spawn(async move { job.make() });
        self.making = Some(cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.making = None;
                this.land(made);
                if std::mem::take(&mut this.is_due) {
                    this.make(cx);
                }
                cx.notify();
            });
        }));
    }

    fn land(&mut self, made: Made) {
        // The person went to another section meanwhile: its rows come next.
        if made.section == self.section {
            let places = &made.places;
            if self.part_mut().listing.chosen.keep(|it| places.contains_key(it)) {
                self.said = None;
            }
            // The folder that was looked at went, and one above it is shown.
            if let (Some(open), Some(opened)) = (&mut self.open, &made.opened)
                && open.root == opened.reading.scan.path
                && opened.reading.scan.folder(&open.shown).is_none()
            {
                open.shown.clone_from(&opened.shown);
            }
            // Whichever group it is in.
            let same = |one: &At, other: &At| match (one, other) {
                (
                    At::Checkout(Id::Checkout { path, .. }),
                    At::Checkout(Id::Checkout { path: other, group: None }),
                ) => path == other,
                _ => one == other,
            };
            let next = self.choose_next.as_ref();
            let next = next.and_then(|it| made.rows.iter().position(|row| same(&row.at(), it)));
            if let Some(at) = next {
                self.choose_next = None;
                let listing = &mut self.part_mut().listing;
                listing.chosen.one(made.rows[at].at());
                listing.show(at);
            }
        }
        self.shown = Some(made);
    }

    // What is shown.

    pub fn counts(&self) -> Arc<Counts> {
        self.shown.as_ref().map(|it| it.counts.clone()).unwrap_or_default()
    }

    /// Why a key did nothing, else what was done last.
    pub fn says(&self) -> Option<&String> {
        self.said.as_ref().or(self.done.as_ref())
    }

    pub fn part(&self) -> &Part {
        &self.parts[self.section as usize]
    }

    pub fn part_mut(&mut self) -> &mut Part {
        &mut self.parts[self.section as usize]
    }

    /// The rows in sight. Those of another section are none of them, for the
    /// moment until its own are made.
    pub fn made(&self) -> Option<&Made> {
        self.shown.as_ref().filter(|it| it.section == self.section)
    }

    pub fn wanted(&self) -> HashSet<PathBuf> {
        self.wants.keys().cloned().collect()
    }

    /// The tools, the agents, the volumes.
    #[cfg(test)]
    pub fn looks_at(&self) -> (bool, bool, bool) {
        let agents = self.looks_at_agents.is_some();
        (self.looks_at_tools.is_some(), agents, self.looks_at_volumes.is_some())
    }

    pub fn row(&self, at: usize) -> Option<&Row> {
        self.made()?.rows.get(at)
    }

    pub fn chosen_rows(&self) -> Vec<&Row> {
        let place = |it| Some(*self.made()?.places.get(it)?);
        let names = resource_list::chosen_names(self);
        names.iter().filter_map(|it| self.row(place(it)?)).collect()
    }

    /// The checkout of the one chosen row.
    pub fn chosen_checkout(&self) -> Option<&Checkout> {
        let At::Checkout(Id::Checkout { path, .. }) = self.part().listing.chosen.single()? else {
            return None;
        };
        self.known.iter().find(|it| it.path == *path)
    }

    pub fn tab_in(&self, checkout: &Checkout) -> Option<TabId> {
        let listed = self.listed.as_ref()?;
        let is_in = |top: &PathBuf| listed.path_of(top) == Some(&checkout.path);
        // The one in front, where it is that.
        self.tabs.all.iter().find(|it| is_in(&it.top)).map(|it| it.id)
    }

    /// The checkout of the tab in front, by the name the list has it under.
    pub fn front(&self) -> Option<&PathBuf> {
        self.listed.as_ref()?.path_of(self.front.as_ref()?)
    }

    pub fn scoped(&self) -> Option<&PathBuf> {
        match &self.scope {
            Scope::Computer => None,
            Scope::Checkout(path) => Some(path),
            Scope::Tab => self.front(),
        }
    }

    fn in_scope(&self) -> Vec<Checkout> {
        match self.scope {
            Scope::Computer => self.known.to_vec(),
            _ => {
                let scoped = self.scoped();
                self.known.iter().filter(|it| Some(&it.path) == scoped).cloned().collect()
            }
        }
    }

    /// One checkout alone needs no heading over it.
    pub fn grouping_shown(&self) -> Grouping {
        if self.scope == Scope::Computer { self.grouping } else { Grouping::Flat }
    }

    // What the person makes of it.

    pub fn go(&mut self, section: Section, cx: &mut Context<Self>) {
        if self.section != section {
            self.take(cx);
            self.section = section;
            self.choose_next = None;
            (self.snapshots, self.reading_snapshots) = (None, None);
            (self.said, self.done) = (None, None);
            // The checkout one is in, until another is opened.
            if section == Section::Folders && self.open.is_none() {
                self.open = self.front().cloned().map(Open::new);
            }
            let filter = self.part().filter.clone();
            self.filter.update(cx, |field, cx| field.set_text(&filter, cx));
            self.look(cx);
            cx.notify();
        }
    }

    pub fn set_filter(&mut self, filter: &str, cx: &mut Context<Self>) {
        if self.part().filter != filter {
            filter.clone_into(&mut self.part_mut().filter);
            self.make(cx);
        }
        if self.filter.read(cx).text() != filter {
            self.filter.update(cx, |field, cx| field.set_text(filter, cx));
        }
        cx.notify();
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

    pub fn set_grouping(&mut self, grouping: Grouping, cx: &mut Context<Self>) {
        self.grouping = grouping;
        self.make(cx);
        cx.notify();
    }

    pub fn set_scope(&mut self, scope: Scope, cx: &mut Context<Self>) {
        if self.scope != scope {
            self.scope = scope;
            self.look(cx);
            cx.notify();
        }
    }

    pub fn step_scope(&mut self, is_wider: bool, cx: &mut Context<Self>) {
        let whole = whole_computer();
        let front = self.front().cloned();
        let no_checkout = format!("This tab isn’t in a checkout: the scope stays {whole}");
        let next = match (&self.scope, is_wider) {
            (Scope::Computer, true) => return self.refuse(format!("Already {whole}"), cx),
            (Scope::Tab, false) => {
                return self.refuse(format!("Already at the tab: ] goes back to {whole}"), cx);
            }
            (Scope::Checkout(_), true) => Scope::Computer,
            (Scope::Checkout(_), false) => Scope::Tab,
            (Scope::Tab, true) => front.map_or(Scope::Computer, Scope::Checkout),
            (Scope::Computer, false) => match front {
                Some(front) => Scope::Checkout(front),
                None => return self.refuse(no_checkout, cx),
            },
        };
        self.set_scope(next, cx);
    }

    pub fn fold(&mut self, group: Group, is_folded: bool, cx: &mut Context<Self>) {
        if is_folded {
            self.folded.insert(group);
        } else {
            self.folded.remove(&group);
        }
        self.make(cx);
        cx.notify();
    }

    /// The chosen row is read again, or all of Tools where none is chosen.
    pub fn measure_again(&mut self, cx: &mut Context<Self>) {
        match self.section {
            // A folder's size is its checkout's reading.
            Section::Folders => return self.scan_again(cx),
            Section::Volume => {
                self.reads.guard.again();
                return self.read_snapshots(cx);
            }
            Section::Grew => {
                self.wants.values().for_each(Want::again);
                self.reads.meter.again();
                self.ask_docker(cx);
                self.reads.agents.again();
                return self.make(cx);
            }
            Section::Checkouts | Section::Tools | Section::Agents => {}
        }
        let meter = match self.section {
            Section::Agents => self.reads.agents.clone(),
            _ => self.reads.meter.clone(),
        };
        self.ask_docker(cx);
        let names = resource_list::chosen_names(self);
        if names.is_empty() {
            if self.section != Section::Checkouts {
                meter.again();
                return cx.notify();
            }
            return self.refuse(crate::keys::NOTHING_CHOSEN, cx);
        }
        let reading = self
            .chosen_rows()
            .iter()
            .any(|it| matches!(it, Row::Checkout(row) if row.checkout.is_some() && row.is_reading));
        if reading {
            return self.refuse("Still reading", cx);
        }
        for name in names {
            match name {
                At::Checkout(Id::Checkout { path, .. }) => {
                    if let Some(want) = self.wants.get(&path) {
                        want.again();
                    }
                }
                At::Checkout(Id::Group(_)) => {
                    return self
                        .refuse("Not for this row: a group’s checkouts are read one by one", cx);
                }
                At::Tool(id) => meter.again_one(&id),
                At::Folder(..) | At::Grew(_) => {}
            }
        }
        // What a person asks for anew may have come or gone as well.
        if self.section == Section::Checkouts {
            self.list(cx);
        }
        self.make(cx);
    }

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

/// The widest scope, as a sentence has it.
pub(crate) fn whole_computer() -> &'static str {
    match Os::HERE {
        Os::Mac => "the whole Mac",
        _ => "the whole computer",
    }
}

impl Render for DiskPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let line = || div().flex_none().bg(theme.border);
        let list = match self.section {
            Section::Volume => self.volume_page().into_any_element(),
            _ => {
                let empty = self.empty();
                let list = resource_list::list(self, "disk", Some(empty), window, cx);
                div().flex_1().min_h_0().child(list).into_any_element()
            }
        };
        let (banner, status) = (self.banner(cx), self.status());
        let body = resource_list::beside_side(div())
            .flex()
            .flex_col()
            .h_full()
            .child(self.head(cx))
            .child(line().h(px(1.0)).w_full())
            .children(banner)
            .children(self.folder_bar(cx))
            .children(self.map(cx))
            .child(list)
            .children(status.map(|it| {
                div().flex_none().w_full().border_t_1().border_color(theme.border).child(it)
            }));
        div()
            .id("disk page")
            .track_focus(&self.focus)
            .key_context("Disk")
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
