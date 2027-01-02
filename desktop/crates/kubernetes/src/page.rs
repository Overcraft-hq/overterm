//! One window's page: which cluster, kind and namespaces it looks at, and what it follows
//! for that.
//!
//! - **It follows the kind that is shown, and only while the page is.** The namespaces are
//!   followed besides, for as long as a picker or the command bar wants their names. A page
//!   that goes from the screen closes all it has open and keeps its rows, for when it comes
//!   back; the way to the cluster goes when nobody used it for a while
//!   ([`Limits::idle`](overterm_kube::Limits)).
//! - **It changes nothing in a cluster without a yes** ([`changing`](crate::changing)). What
//!   can't be done yet is there, greyed, with the reason.

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    AnyWindowHandle, Context as Cx, Entity, FocusHandle, Focusable as _, Pixels, Point,
    Subscription, Task, WeakEntity, Window, prelude::*,
};
use overterm_field::{Field, FieldEvent, here};
use overterm_kube::change::{Act, Replicas, Wish};
use overterm_kube::tab::Runs;
use overterm_kube::{Client, Context, Kept, Stand, seed};
use overterm_kube_detail::object::Place;
use overterm_kube_detail::tab::Tab;
use overterm_kube_detail::visits::Visits;
use overterm_kube_gitops::object::Tool;
use overterm_kube_metrics::asked::Measured;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::filter::Filter;
use overterm_kube_rows::follow::{Follow, News};
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::list::List;
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::selectors::Selectors;
use overterm_kube_rows::shown::{self, ColumnId, Layout, Shown};
use overterm_kube_rows::slots::For;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::view::{Drawn, Sort, View};
use overterm_kube_rows::wire::Occasion;
use overterm_resource_list::{Detail, Listing, chosen_names, typed};
use overterm_window::{ChromeTheme, Entry, Workspace};

use crate::catalog::{Catalog, Offered, Section};
use crate::clusters::{Clusters, wall};
use crate::command::{Command, Does, Named};
use crate::detail::metrics::Charts;
use crate::detail::{ChartLook, From, Lent, LogLook, Opened, WantedLog};
use crate::editing::{self, Edit};
use crate::forwarding::{Asks, Then};
use crate::gitops::{self, GitOps};
use crate::glance::Glance;
use crate::going::Going;
use crate::helm::Helm;
use crate::keys::{self, AUTO_SYNC, FORCE, HARD_REFRESH, TERMINATE, TO_ENTRY, Tabbed};
use crate::kubectl;
use crate::numbers::{Numbers, Wanted};
use crate::panel::{self, Finds, Types};
use crate::picker::{Choice, Known, Of, Picker};
use crate::pinned::Everywhere;
use crate::remembered;
use crate::used::{Shares, Volumes};

/// What the page begins with.
const FIRST: &str = "pods";
const NAMESPACES: &str = "namespaces";
/// Changes that come at once are drawn at once: no more often than this.
const APART: Duration = Duration::from_millis(100);

pub const NO_OBJECT: &str =
    "This app is read from Argo CD's marks: it has no object of its own  ↩ shows its objects";
const NO_COMMAND: &str = "Nothing is selected that argocd or flux knows by a name.";

/// What is over the page.
pub enum Over {
    Picker {
        picker: Picker,
        field: Entity<Field>,
        _hears: Subscription,
    },
    Command {
        field: Entity<Field>,
        chosen: usize,
        _hears: Subscription,
    },
    Keys,
    Quick(crate::quick::Card),
    Compared(crate::compare::Compared),
    Namespaces(Box<crate::namespaces::Compared>),
    Access(Box<crate::access::Access>),
    Setting(Box<crate::setting::Setting>),
    /// Another CPU and memory for a pod's containers.
    Resize(Box<crate::resizing::Resize>),
    /// Those of several that weren't changed, and why.
    Left {
        title: String,
        lines: Vec<String>,
    },
    /// How many replicas an object is to have.
    Scale {
        place: Place,
        has: u32,
        field: Entity<Field>,
        why: Option<String>,
        _hears: Subscription,
    },
    /// What has to be typed before something is asked.
    Asks {
        asks: Prompt,
        field: Entity<Field>,
        why: Option<String>,
        _hears: Subscription,
    },
    /// Which port of an object, and which one here.
    Forward {
        asks: Box<Asks>,
        field: Entity<Field>,
        why: Option<String>,
        _hears: Subscription,
    },
}

/// What is typed, and what for.
pub enum Prompt {
    /// The image of a debug container that looks at that one.
    Image(Box<overterm_kube::inside::Entry>, Option<String>),
    /// The name of a new namespace.
    Namespace,
    /// A folder of the container whose files show.
    Folder,
    /// What a filter is to be called.
    Filter(String),
    /// The next value that a saved command wants.
    Snippet(Box<crate::snippets::Fills>),
}

/// A list that is followed.
pub struct Followed {
    pub kind: Kind,
    pub follow: Kept<Follow>,
    _runs: Task<()>,
}

/// The cluster that is looked at.
pub struct Looks {
    pub context: Context,
    pub client: Rc<Client>,
    _runs: Task<()>,
    /// Which ways it goes by.
    generation: u64,
    pub discovery: Option<Discovery>,
    pub catalog: Catalog,
    pub version: Option<String>,
    /// Why what it serves wasn't read.
    pub problem: Option<Status>,
    pub scope: Scope,
    pub list: Option<Followed>,
    names: Option<Followed>,
    /// All of it at a glance, while that shows.
    pub glance: Option<Entity<Glance>>,
    /// What Argo CD and Flux deploy: kept for a while after it showed.
    pub gitops: Option<(Entity<GitOps>, Subscription)>,
    pub helm: Helm,
    /// What the cluster uses: the same for all windows that look at it.
    pub numbers: Entity<Numbers>,
    _numbers: Subscription,
    /// The object beside the list, and those before it.
    pub opened: Option<Opened>,
    pub visits: Visits<Place>,
}

/// What the middle of the page shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Shows {
    /// A kind's objects.
    #[default]
    List,
    Overview,
    Helm,
    GitOps,
    /// The port forwards, of all contexts.
    Forwards,
    /// A kind's objects in all pinned contexts.
    Pinned,
}

pub struct Page {
    pub clusters: Entity<Clusters>,
    pub window: WeakEntity<Workspace>,
    pub types: Types,
    pub theme: ChromeTheme,
    pub focus: FocusHandle,
    pub is_shown: bool,
    /// The switcher lies over the window and looks at the cluster by this page.
    is_held: bool,
    /// One of its charts stands at the right of the window, and is read for that.
    pub lent: Option<Lent>,
    /// The text that is edited stands there.
    pub has_text_apart: bool,
    /// The context that was picked in this window.
    pub wanted: Option<String>,
    /// One that is looked for among the contexts, and what is still to say if it isn't there.
    sought: Option<(Finds, Option<String>)>,
    /// Where somebody asked it to go, until it is known what the cluster serves.
    pub going: Option<Going>,
    pub looks: Option<Looks>,
    /// What the page looks at, or looked at until its name came to lead elsewhere.
    followed: Option<Context>,
    /// By its full name, for not every cluster serves it in one version.
    pub kind: String,
    pub shows: Shows,
    /// The sections of the sidebar that are open.
    pub open: HashSet<Section>,
    pub shows_hidden: bool,
    pub finds: Entity<Field>,
    pub filters: Entity<Field>,
    /// The filter's words that ask the server for nothing it has.
    pub refused: Vec<String>,
    pub selectors: Selectors,
    pub layout: Layout,
    pub columns: Vec<Shown>,
    pub view: View,
    pub listing: Listing<RowId, ColumnId>,
    pub shares: Shares,
    pub volumes: Volumes,
    /// The person's saved commands, one list for the app.
    pub snippets: Entity<overterm_snippets_view::Kept>,
    /// What is read for an agent goes into a note instead.
    pub told_is_kept: bool,
    /// What the checkout says of it.
    pub told_besides: Vec<overterm_kube_gitops::brief::Part>,
    /// One kind of all pinned contexts, while that shows.
    pub everywhere: Option<Everywhere>,
    /// What the last key came to, until the next.
    pub says: Option<String>,
    /// A checkout's files are looked for, for an agent.
    pub mending: Option<Task<()>>,
    pub over: Option<Over>,
    /// Kept from one object to the next.
    pub tab: Tab,
    /// The sections of an overview that were unfolded, by their titles.
    pub unfolded: HashSet<String>,
    pub log: LogLook,
    pub charting: ChartLook,
    /// The log that was asked for from a chart.
    pub wanted_log: Option<WantedLog>,
    /// When somebody did something in the window.
    pub touched: Instant,
    /// The window that it is in.
    pub own: AnyWindowHandle,
    /// How wide the detail is.
    pub pane: Detail,
    tells: mpsc::UnboundedSender<()>,
    _told: Task<()>,
    _hears: [Subscription; 5],
    /// Ages go on while nothing changes.
    ages: Option<Task<()>>,
    /// What is checked for a question, or done after a yes. Whoever closes the page before
    /// that is sent has stopped it.
    pub changing: Option<Task<()>>,
    /// Something is done once the page is where it goes.
    pub arriving: Option<Task<()>>,
    /// The object whose text somebody edits. It outlives what the page looks at.
    pub edit: Option<Edit>,
    /// The one whose text is to be edited once it is read.
    pub begins: Option<Place>,
    /// The forward that is selected in their list.
    pub forward: Option<u64>,
    /// The one that was started last, until it is known what became of it, and whether it is
    /// opened then.
    pub started: Option<(u64, Then)>,
}

impl Page {
    pub fn new(
        clusters: Entity<Clusters>,
        workspace: WeakEntity<Workspace>,
        types: Types,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) -> Self {
        let (tells, mut told) = mpsc::unbounded::<()>();
        let _told = cx.spawn(async move |this, cx| {
            while told.next().await.is_some() {
                while told.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.heard(cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(APART).await;
            }
        });
        let finds = cx.new(|cx| Field::new("Find a kind", cx));
        let filters = cx.new(|cx| Field::new("Filter", cx));
        let log_filters = cx.new(|cx| Field::new("Filter the log", cx));
        editing::known(cx.weak_entity(), cx);
        let snippets = overterm_snippets::file(clusters.read(cx).platform().folders());
        let snippets = overterm_snippets_view::kept(snippets, cx);
        let own = cx.entity_id();
        // A window that is closed asks for nothing more.
        cx.on_release(move |this, cx| {
            this.clusters.update(cx, |it, cx| it.show(own, false, cx));
            if let Some(looks) = &this.looks {
                looks.numbers.update(cx, |it, _| it.show(own, Wanted::default()));
            }
        })
        .detach();
        let _hears = [
            cx.observe(&clusters, |this, _, cx| this.sync(cx)),
            cx.observe_self(|this, cx| remembered::keep_detail(&this.pane, cx)),
            here::subscribe(&finds, window, cx, Self::finds_said),
            here::subscribe(&filters, window, cx, Self::filter_said),
            here::subscribe(&log_filters, window, cx, Self::log_filter_said),
        ];
        Self {
            clusters,
            window: workspace,
            types,
            theme: ChromeTheme::default(),
            focus: cx.focus_handle(),
            is_shown: false,
            is_held: false,
            lent: None,
            has_text_apart: false,
            wanted: None,
            sought: None,
            going: None,
            looks: None,
            followed: None,
            kind: FIRST.into(),
            shows: Shows::List,
            open: HashSet::from([Section::Workloads]),
            shows_hidden: false,
            finds,
            filters,
            refused: Vec::new(),
            selectors: Selectors::default(),
            layout: Layout::default(),
            columns: Vec::new(),
            view: View::default(),
            shares: Shares::default(),
            volumes: Volumes::default(),
            snippets,
            told_is_kept: false,
            told_besides: Vec::new(),
            everywhere: None,
            listing: Listing::new(Vec::new()),
            says: None,
            mending: None,
            over: None,
            tab: Tab::Overview,
            unfolded: HashSet::new(),
            log: LogLook::new(log_filters),
            charting: ChartLook::default(),
            wanted_log: None,
            touched: cx.background_executor().now(),
            own: window.window_handle(),
            pane: remembered::detail(cx),
            tells,
            _told,
            _hears,
            ages: None,
            changing: None,
            arriving: None,
            edit: None,
            begins: None,
            forward: None,
            started: None,
        }
    }

    pub fn set_shown(&mut self, is_shown: bool, cx: &mut Cx<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        let was_looked_at = self.is_looked_at();
        self.is_shown = is_shown;
        self.looked_at(was_looked_at, cx);
        self.look_at_lists();
        if !is_shown {
            (self.over, self.sought) = (None, None);
            self.keep_time(cx);
            self.going = None;
            self.rest_all_pinned();
            if let Some(looks) = &mut self.looks {
                if !self.is_held {
                    looks.names = None;
                }
                looks.helm.rest();
                if let Some(glance) = &looks.glance {
                    glance.update(cx, |it, cx| it.look(false, cx));
                }
                looks.rest_gitops(cx);
            }
            self.look_again(cx);
            return;
        }
        self.shown_apart(cx);
        self.look_again(cx);
        self.heard(cx);
        self.keep_time(cx);
    }

    /// Each second counts while the page shows, or one of its charts does.
    fn keep_time(&mut self, cx: &mut Cx<Self>) {
        if !self.is_shown && !self.is_lending() && !self.is_text_apart() {
            self.ages = None;
        } else if self.ages.is_none() {
            self.ages = Some(cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_secs(1)).await;
                    if this.update(cx, |this, cx| this.ages(cx)).is_err() {
                        return;
                    }
                }
            }));
        }
    }

    /// Whether anybody looks at the cluster by this page.
    pub fn is_looked_at(&self) -> bool {
        self.is_shown || self.is_held || self.is_lending() || self.is_text_apart()
    }

    /// A chart that stands apart is no reason to follow a list.
    fn look_at_lists(&self) {
        let is_looked_at = self.is_shown || self.is_held;
        for list in self.looks.iter().flat_map(|it| it.list.iter().chain(&it.names)) {
            list.follow.with(|it, now| it.look(is_looked_at, now));
        }
    }

    /// Another chart stands apart, or none does any more.
    pub fn lent_another(&mut self, was_looked_at: bool, cx: &mut Cx<Self>) {
        self.looked_at(was_looked_at, cx);
        self.look_at_lists();
        self.keep_time(cx);
        self.look_again(cx);
    }

    /// Begins to follow what it is on, or leaves off, where that is another than before.
    fn looked_at(&mut self, was: bool, cx: &mut Cx<Self>) {
        let (own, is) = (cx.entity_id(), self.is_looked_at());
        if is == was {
            return;
        }
        self.clusters.update(cx, |it, cx| it.show(own, is, cx));
        self.sync(cx);
        if let Some(looks) = &self.looks {
            looks.look(is);
        }
    }

    /// The switcher shows what this page would, whether the page is on screen or not: its
    /// contexts, its namespaces, and the rows of the kind it is on.
    pub fn hold(&mut self, is_held: bool, cx: &mut Cx<Self>) {
        if self.is_held == is_held {
            return;
        }
        let was_looked_at = self.is_looked_at();
        self.is_held = is_held;
        self.looked_at(was_looked_at, cx);
        self.look_at_lists();
        if is_held {
            self.want_names(cx);
            self.heard(cx);
        } else if self.over.is_none()
            && let Some(looks) = &mut self.looks
        {
            looks.names = None;
        }
    }

    /// A filter by age has others from one second to the next.
    fn ages(&mut self, cx: &mut Cx<Self>) {
        if self.view.filter().asks_age() {
            self.refresh(cx);
        }
        self.charts_age(cx);
        if let Some(glance) = self.looks.as_ref().and_then(|it| it.glance.as_ref()) {
            glance.update(cx, |it, cx| it.ages(cx));
        }
        if let Some(gitops) = self.gitops() {
            gitops.update(cx, |it, cx| it.ages(cx));
        }
        cx.notify();
    }

    // What is looked at.

    /// Goes to the context that is found, now or once they are read.
    pub fn seek(&mut self, finds: Finds, missing: String, cx: &mut Cx<Self>) {
        self.sought = Some((finds, Some(missing)));
        self.sync(cx);
    }

    /// Goes by the contexts and the settings as they are now.
    fn sync(&mut self, cx: &mut Cx<Self>) {
        let clusters = self.clusters.read(cx);
        let Some((finds, missing)) = self.sought.as_mut().filter(|_| clusters.is_read) else {
            return self.go_on(cx);
        };
        let known = clusters.contexts.iter().map(|it| panel::Known {
            name: it.name.clone(),
            cluster: it.cluster.clone(),
            server: it.server.clone(),
        });
        match finds(&known.collect::<Vec<_>>()) {
            Some(name) => self.pick_context(&name, cx),
            None => {
                let missing = missing.take();
                self.go_on(cx);
                if let Some(missing) = missing {
                    self.say(missing, cx);
                }
            }
        }
    }

    fn go_on(&mut self, cx: &mut Cx<Self>) {
        if !self.is_looked_at() {
            return;
        }
        cx.notify();
        self.hear_forward(cx);
        if let Some(why) = self.moved(cx).map(Context::moved) {
            // Under a name that is another's now, or in a context nobody picked, it would show
            // another cluster for the same.
            if self.looks.is_some() {
                self.over = None;
                self.says = Some(why);
            }
            self.leave_numbers(cx);
            self.looks = None;
            self.empty();
            return;
        }
        let clusters = self.clusters.read(cx);
        let (last, pinned) = (clusters.remembered.context(), &clusters.options().pinned);
        let context = clusters.contexts.first(self.wanted.as_deref(), last, pinned).cloned();
        let can = clusters.ways().is_some();
        let Some(context) = context.filter(|_| can) else {
            self.leave_numbers(cx);
            self.looks = None;
            return;
        };
        let generation = clusters.generation;
        match &mut self.looks {
            // Its class or its name may be another: the cluster is the same.
            Some(looks)
                if looks.generation == generation
                    && looks.context.name == context.name
                    && looks.context.is_same_way(&context) =>
            {
                self.followed = Some(context.clone());
                looks.context = context;
            }
            _ => self.look_at(context, cx),
        }
    }

    /// The context it looked at, where that isn't the same any more: a person picks again.
    pub fn moved(&self, cx: &gpui::App) -> Option<&Context> {
        let clusters = self.clusters.read(cx);
        let was = self.followed.as_ref().filter(|_| clusters.is_read)?;
        let now = clusters.contexts.get(&was.name);
        now.is_none_or(|now| !now.is_same_way(was)).then_some(was)
    }

    fn look_at(&mut self, context: Context, cx: &mut Cx<Self>) {
        let tell = self.tell();
        let clusters = self.clusters.read(cx);
        let Some(ways) = clusters.ways() else { return };
        let (client, runs) = Client::new(ways, &context, For::Page, tell);
        let client = Rc::new(client);
        let begins = || Scope::of([context.opens_in().unwrap_or("default")]);
        let scope = clusters.remembered.scope(&context.name).unwrap_or_else(begins);
        let generation = clusters.generation;
        let _runs = cx.background_executor().spawn(runs);
        self.leave_numbers(cx);
        let numbers = self.clusters.update(cx, |it, cx| it.numbers(&context, &client, cx));
        let _numbers = cx.observe(&numbers, |this, _, cx| this.numbers_heard(cx));
        self.over = None;
        if self.looks.is_some() {
            self.says = None;
        }
        self.followed = Some(context.clone());
        self.looks = Some(Looks {
            context,
            client,
            _runs,
            generation,
            discovery: None,
            catalog: Catalog::default(),
            version: None,
            problem: None,
            scope,
            list: None,
            names: None,
            glance: None,
            gitops: None,
            helm: Helm::default(),
            numbers,
            _numbers,
            opened: None,
            visits: Visits::default(),
        });
        self.empty();
        cx.notify();
    }

    /// What it showed of the cluster before isn't asked for on its account any more.
    fn leave_numbers(&mut self, cx: &mut Cx<Self>) {
        let own = cx.entity_id();
        if let Some(looks) = &self.looks {
            looks.numbers.update(cx, |it, _| it.show(own, Wanted::default()));
        }
    }

    pub fn tell(&self) -> impl Fn() + Send + Sync + 'static {
        let tells = self.tells.clone();
        move || drop(tells.unbounded_send(()))
    }

    /// Nothing of the list before is shown for the one to come.
    fn empty(&mut self) {
        self.view = View::new(self.view.filter().clone(), self.layout.sort());
        self.listing.chosen.clear();
        self.listing.show(0);
    }

    /// The kind whose list shows.
    pub fn offered(&self) -> Option<&Offered> {
        if self.shows != Shows::List {
            return None;
        }
        self.looks.as_ref()?.catalog.by_full_name(&self.kind)
    }

    pub fn follow(&self) -> Option<&Kept<Follow>> {
        Some(&self.looks.as_ref()?.list.as_ref()?.follow)
    }

    /// Something came from the cluster.
    fn heard(&mut self, cx: &mut Cx<Self>) {
        let is_looked_at = self.is_looked_at();
        let Some(looks) = self.looks.as_mut().filter(|_| is_looked_at) else { return };
        let is_new = looks.client.cluster().read(|cluster| {
            let is_new = cluster.news();
            if is_new {
                looks.problem = cluster.problem().cloned();
                looks.version = cluster.version().map(|it| it.full.clone());
                if looks.discovery.as_ref() != cluster.discovery() {
                    looks.discovery = cluster.discovery().cloned();
                    if let Some((opened, discovery)) =
                        looks.opened.as_ref().zip(looks.discovery.clone())
                    {
                        opened.kept.with(|it, _| it.discovered(Arc::new(discovery)));
                    }
                }
            }
            is_new
        });
        if is_new {
            looks.catalog = looks.discovery.as_ref().map(Catalog::new).unwrap_or_default();
            let measured = looks.discovery.as_ref().map(Measured::of).unwrap_or_default();
            looks.numbers.update(cx, |it, _| it.measure(measured));
            if let Some(discovery) = &looks.discovery {
                // One that was typed before it was known what there is, or that only another
                // cluster has.
                let found = looks.catalog.by_full_name(&self.kind);
                let found = found.or_else(|| looks.catalog.resolve(&self.kind, discovery));
                self.kind = found.map_or(FIRST.into(), |it| it.kind().to_string());
            }
            let kind = looks.catalog.by_full_name(&self.kind).map(|it| it.kind().clone());
            let has = looks.list.as_ref().map(|it| &it.kind);
            // It is served in another version now, or was waited for.
            if self.shows != Shows::List {
                self.shown_apart(cx);
            } else if kind.is_some() && kind.as_ref() != has {
                self.follows(cx);
            }
            self.arrive(cx);
            cx.notify();
        }
        if self.is_held {
            // Not before it is known that there are any.
            self.want_names(cx);
        }
        self.heard_helm(cx);
        self.learn_names(cx);
        let news = self.follow().map(|it| it.read(Follow::news)).unwrap_or_default();
        if news == News::Rows {
            self.refresh(cx);
        }
        if news != News::Nothing || self.over.is_some() || self.is_held {
            cx.notify();
        }
        self.heard_detail(cx);
    }

    /// The Overview, by what is known now.
    fn glance(&mut self, cx: &mut Cx<Self>) {
        let (page, theme, is_shown) = (cx.weak_entity(), self.theme, self.is_shown);
        let Some(looks) = self.looks.as_mut().filter(|it| it.discovery.is_some()) else { return };
        let glance = looks.glance.get_or_insert_with(|| {
            let (client, numbers) = (looks.client.clone(), looks.numbers.clone());
            let (settings, scope) = (looks.context.settings.clone(), looks.scope.clone());
            let (clusters, own) = (self.clusters.clone(), looks.context.name.clone());
            cx.new(|cx| {
                let mut it = Glance::new(page, client, settings, numbers, scope, theme, cx);
                it.is_of(&clusters, own, cx);
                it
            })
        });
        let discovery = looks.discovery.as_ref();
        glance.update(cx, |it, cx| {
            it.discovered(discovery, cx);
            it.look(is_shown, cx);
        });
    }

    /// What shows in the lists' place, by what is known now.
    fn shown_apart(&mut self, cx: &mut Cx<Self>) {
        match self.shows {
            _ if !self.is_shown => {}
            Shows::List | Shows::Forwards => {}
            Shows::Pinned => self.look_at_all_pinned(cx),
            Shows::Overview => self.glance(cx),
            Shows::Helm => self.read_helm(cx),
            Shows::GitOps => self.show_gitops(cx),
        }
    }

    /// The GitOps section, by what is known now.
    fn show_gitops(&mut self, cx: &mut Cx<Self>) {
        let (window, focus, theme) = (self.window.clone(), self.focus.clone(), self.theme);
        let agents_place = self.agents_place();
        let Some(looks) = &mut self.looks else { return };
        let Some(discovery) = &looks.discovery else { return };
        let (gitops, _) = looks.gitops.get_or_insert_with(|| {
            let place = gitops::Place {
                page: Some(cx.weak_entity()),
                window,
                focus,
                client: looks.client.clone(),
                context: looks.context.name.clone(),
                agents_place,
                may: looks.context.settings.accessible_namespaces.clone(),
                scope: looks.scope.clone(),
            };
            let made = cx.new(|cx| GitOps::new(place, theme, cx));
            let hears = cx.subscribe(&made, |this, _, event, cx| this.gitops_said(event, cx));
            (made, hears)
        });
        gitops.update(cx, |it, cx| {
            it.look(true, cx);
            it.discovered(discovery, cx);
        });
    }

    /// The section, while it is what shows.
    pub fn gitops(&self) -> Option<&Entity<GitOps>> {
        let gitops = &self.looks.as_ref()?.gitops;
        gitops.as_ref().map(|it| &it.0).filter(|_| self.shows == Shows::GitOps)
    }

    fn gitops_said(&mut self, event: &gitops::Event, cx: &mut Cx<Self>) {
        use overterm_kube_gitops::section::Of;
        match event {
            gitops::Event::Open(of) => {
                let again = gitops::Event::Open(of.clone());
                if self.holds(None, move |it, cx| it.gitops_said(&again, cx), cx) {
                    return;
                }
                self.leave_detail(cx);
                let Some(gitops) = self.gitops().cloned() else { return };
                if let Of::App(key) = of {
                    return gitops.update(cx, |it, cx| it.open_app(key.clone(), cx));
                }
                gitops.update(cx, |it, cx| it.close_app(cx));
                if let Some(place) = self.place_of_gitops(of) {
                    self.open_place(place, From::List, cx);
                }
            }
            gitops::Event::Link(link) => {
                if let Some(gitops) = self.gitops().cloned() {
                    gitops.update(cx, |it, _| it.went(link));
                }
                self.follow_link(link, cx);
            }
            gitops::Event::Scope(scope) => self.show_namespaces(scope.clone(), cx),
            gitops::Event::Refresh => self.try_again(cx),
            gitops::Event::Ask(brief) => match brief {
                Ok(brief) => self.hand_over(brief.clone(), cx),
                Err(why) => self.say(why.clone(), cx),
            },
            gitops::Event::Copy(text, says) => {
                self.copy(text.clone(), cx);
                self.say(*says, cx);
            }
        }
    }

    /// The object that a row of the section is. An app that only marks tell of is none.
    pub fn place_of_gitops(&self, of: &overterm_kube_gitops::section::Of) -> Option<Place> {
        let key = of.object()?;
        let discovery = self.looks.as_ref()?.discovery.as_ref()?;
        let mut served = overterm_kube_gitops::summary::served(discovery);
        let served = served.find(|it| it.0 == key.role)?.1;
        Some(crate::detail::place_of(served, key.namespace.as_deref(), &key.name))
    }

    /// Shows something that is no list of a kind.
    pub fn show_apart(&mut self, shows: Shows, cx: &mut Cx<Self>) {
        if self.shows == shows || self.holds(None, move |it, cx| it.show_apart(shows, cx), cx) {
            return;
        }
        self.shows = shows;
        (self.says, self.everywhere) = (None, None);
        self.forget_filter(cx);
        if let Some(looks) = &mut self.looks {
            looks.rest_gitops(cx);
            (looks.list, looks.opened, looks.glance) = (None, None, None);
            looks.helm.rest();
            looks.visits.leave();
        }
        self.empty();
        self.chart_again(cx);
        self.shown_apart(cx);
        cx.notify();
    }

    /// The words of a filter are about what it was typed for.
    fn forget_filter(&mut self, cx: &mut Cx<Self>) {
        if !self.filters.read(cx).text().is_empty() {
            self.filters.update(cx, |it, cx| it.set_text("", cx));
        }
        self.view.set_filter(Filter::default());
        (self.selectors, self.refused) = (Selectors::default(), Vec::new());
        if let Some((gitops, _)) = self.looks.as_ref().and_then(|it| it.gitops.as_ref()) {
            gitops.update(cx, |it, cx| it.set_filter("", cx));
        }
    }

    /// Follows the kind that is shown, from nothing.
    fn follows(&mut self, cx: &mut Cx<Self>) {
        let tell = self.tell();
        let selectors = self.selectors.clone();
        self.layout = remembered::layout(&self.kind, cx);
        self.empty();
        let kind = self.offered().map(|it| it.kind().clone());
        let Some(looks) = &mut self.looks else { return };
        looks.list = kind.map(|kind| {
            let list = List::new(kind.clone(), looks.scope.clone());
            let follow = Follow::new(list, seed()).of(&selectors);
            looks.follow(kind, follow, tell, cx)
        });
        self.columns = Vec::new();
        self.lay_out();
        // Another list needs other numbers beside it.
        self.chart_again(cx);
        cx.notify();
    }

    /// The rows as they are now, in their order.
    pub fn refresh(&mut self, cx: &mut Cx<Self>) {
        let Some(follow) = self.looks.as_ref().and_then(|it| it.list.as_ref()) else { return };
        let (view, now) = (&mut self.view, wall());
        let drawn = follow.follow.read(|follow| {
            let rows = follow.list().rows()?;
            Some(view.refresh(rows, now))
        });
        if let Some(drawn) = drawn.filter(|it| *it != Drawn::Same) {
            let gone = !matches!(&drawn, Drawn::Some(steps) if steps.gone.is_empty());
            if gone && !self.listing.chosen.is_empty() {
                let (listing, follow) = (&mut self.listing, &follow.follow);
                follow.read(|follow| {
                    let Some(rows) = follow.list().rows() else { return };
                    listing.chosen.keep(|id| rows.get(id.as_ref()).is_some());
                });
            }
            cx.notify();
        }
        self.lay_out();
    }

    /// The columns as the server has them and the person left them.
    fn lay_out(&mut self) {
        let Some(looks) = &self.looks else { return };
        let beside = self.beside();
        let columns = looks.list.as_ref().and_then(|it| {
            it.follow.read(|follow| {
                let rows = follow.list().rows()?;
                // Those that are hidden are the list's to know: it offers them again.
                let layout = Layout { hidden: Vec::new(), ..self.layout.clone() };
                Some((
                    shown::columns(rows, &looks.scope, &layout, beside),
                    rows.columns().of_name(),
                ))
            })
        });
        let Some((columns, name)) = columns else { return };
        if self.columns != columns || self.listing.columns.is_empty() {
            let has_strips = self.kind == "nodes";
            self.listing.set_columns(crate::list::columns(&columns, name, has_strips));
            self.columns = columns;
        }
        let kept = crate::list::kept(&self.layout);
        if *self.listing.columns.kept() != kept {
            self.listing.columns.restore(kept);
        }
        self.listing.sort = self.layout.sort().map(crate::list::sort);
    }

    // The namespaces' names.

    /// Follows them from when somebody wants to know.
    pub fn want_names(&mut self, cx: &mut Cx<Self>) {
        let tell = self.tell();
        let Some(looks) = &mut self.looks else { return };
        // Whoever may not list them has said which there are.
        if looks.names.is_some() || !looks.context.settings.accessible_namespaces.is_empty() {
            return;
        }
        let Some(kind) = looks.catalog.by_full_name(NAMESPACES).map(|it| it.kind().clone()) else {
            return;
        };
        let follow = Follow::new(List::new(kind.clone(), Scope::all()), seed());
        looks.names = Some(looks.follow(kind, follow, tell, cx));
    }

    /// Those that are known by now, whether they are all, and why not.
    pub fn names(&self) -> (Vec<String>, bool, Option<String>) {
        let Some(looks) = &self.looks else { return Default::default() };
        let said = &looks.context.settings.accessible_namespaces;
        if !said.is_empty() {
            return (said.clone(), true, None);
        }
        let Some(names) = &looks.names else { return Default::default() };
        names.follow.read(|follow| {
            let list = follow.list();
            let note = match (list.is_refused(), follow.stopped()) {
                (true, _) => Some("Listing namespaces isn't allowed here: type one.".into()),
                (_, Some(why)) => Some(why.message.clone()),
                _ => None,
            };
            let rows = list.rows().filter(|_| note.is_none());
            let is_whole = rows.is_some_and(|rows| !rows.is_cut());
            let names = rows.into_iter().flat_map(|rows| rows.iter());
            let mut names: Vec<String> = names.map(|row| row.id().name.to_owned()).collect();
            names.sort_unstable();
            (names, is_whole, note)
        })
    }

    pub fn picks_namespaces(&self, had: Option<Picker>) -> Option<Picker> {
        let (listed, is_whole, note) = self.names();
        let looks = self.looks.as_ref()?;
        let known = Known {
            listed: &listed,
            is_whole,
            favourites: &looks.context.settings.favourite_namespaces,
            own: looks.context.opens_in(),
            note,
        };
        Some(match had {
            Some(mut picker) => {
                picker.learn(known);
                picker
            }
            None => Picker::namespaces(known, &looks.scope),
        })
    }

    fn learn_names(&mut self, cx: &mut Cx<Self>) {
        let Some(Over::Picker { picker, .. }) = &self.over else { return };
        if let Of::Elsewhere { .. } = picker.of {
            return self.learn_elsewhere(cx);
        }
        if picker.of != Of::Namespaces {
            return;
        }
        let next = self.picks_namespaces(Some(picker.clone()));
        if let (Some(next), Some(Over::Picker { picker, .. })) = (next, &mut self.over) {
            *picker = next;
        }
    }

    // What a person does.

    pub fn pick_context(&mut self, name: &str, cx: &mut Cx<Self>) {
        if !self.clusters.read(cx).contexts.iter().any(|it| it.name == name) {
            self.say(format!("There is no context “{name}”."), cx);
            return;
        }
        let is_another = self.looks.as_ref().is_none_or(|it| it.context.name != name);
        let again = name.to_owned();
        if is_another && self.holds(None, move |it, cx| it.pick_context(&again, cx), cx) {
            return;
        }
        (self.sought, self.going) = (None, None);
        self.wanted = Some(name.to_owned());
        self.followed = None;
        self.clusters.update(cx, |it, cx| it.remember(|kept| kept.set_context(name), cx));
        self.sync(cx);
        if let Some(looks) = &self.looks {
            looks.look(true);
        }
    }

    pub fn show_kind(&mut self, name: &str, cx: &mut Cx<Self>) {
        let section = self.looks.as_ref().and_then(|it| it.catalog.by_full_name(name));
        self.open.extend(section.map(|it| it.section));
        let was_apart = std::mem::take(&mut self.shows) != Shows::List;
        self.everywhere = None;
        if self.kind != name || was_apart {
            self.kind = name.to_owned();
            if let Some(looks) = &mut self.looks {
                looks.glance = None;
                looks.helm.rest();
                looks.rest_gitops(cx);
            }
            self.says = None;
            self.forget_filter(cx);
            self.follows(cx);
        }
        cx.notify();
    }

    pub fn show_section(&mut self, section: Section, cx: &mut Cx<Self>) {
        match section {
            Section::Overview => return self.show_apart(Shows::Overview, cx),
            Section::Helm => return self.show_apart(Shows::Helm, cx),
            Section::GitOps => return self.show_apart(Shows::GitOps, cx),
            Section::Forwards => return self.show_apart(Shows::Forwards, cx),
            _ => {}
        }
        let looks = self.looks.as_ref();
        let Some(first) = looks.and_then(|it| it.catalog.of(section).next()) else {
            return self.say(format!("This cluster serves nothing under {}.", section.title()), cx);
        };
        let is_in = self.offered().is_some_and(|it| it.section == section);
        let first = first.kind().to_string();
        self.open.insert(section);
        if !is_in {
            self.show_kind(&first, cx);
        }
        cx.notify();
    }

    pub fn show_namespaces(&mut self, scope: Scope, cx: &mut Cx<Self>) {
        let Some(looks) = self.looks.as_mut().filter(|it| it.scope != scope) else { return };
        looks.scope = scope.clone();
        (looks.glance, looks.helm) = (None, Helm::default());
        if let Some((gitops, _)) = &looks.gitops {
            gitops.update(cx, |it, cx| it.set_scope(scope.clone(), cx));
        }
        let (context, is_namespaced) =
            (looks.context.name.clone(), looks.list.as_ref().is_none_or(|it| it.kind.namespaced));
        self.clusters.update(cx, |it, cx| {
            it.remember(|kept| kept.set_scope(&context, &scope), cx);
        });
        self.says = None;
        if self.shows != Shows::List {
            self.shown_apart(cx);
        } else if is_namespaced {
            self.follows(cx);
        }
        cx.notify();
    }

    /// Another filter. What it asks of the server is asked anew, and the rest is held to
    /// the rows that are there.
    pub fn set_filter(&mut self, text: &str, cx: &mut Cx<Self>) {
        if self.filters.read(cx).text() != text {
            self.filters.update(cx, |it, cx| it.set_text(text, cx));
        }
        if self.shows == Shows::Pinned {
            return self.merge_pinned(cx);
        }
        if let Some(gitops) = self.gitops() {
            return gitops.update(cx, |it, cx| it.set_filter(text, cx));
        }
        let filter = Filter::new(text);
        if *self.view.filter() == filter {
            return;
        }
        let (selectors, refused) = Selectors::read(&filter);
        self.refused = refused;
        self.view.set_filter(filter);
        if self.selectors == selectors {
            self.refresh(cx);
        } else {
            self.selectors = selectors;
            self.follows(cx);
        }
        cx.notify();
    }

    /// Keeps how the list is laid out, and lays it out so.
    pub fn set_layout(&mut self, layout: Layout, cx: &mut Cx<Self>) {
        self.layout = layout.clone();
        let kind = self.kind.clone();
        remembered::keep_layout(&kind, layout, cx);
        self.view.set_sort(self.layout.sort());
        self.chart_again(cx);
        self.use_numbers(cx);
        self.refresh(cx);
        self.lay_out();
        cx.notify();
    }

    pub fn sort_by(&mut self, sort: Option<Sort>, cx: &mut Cx<Self>) {
        let column = sort.map(|it| it.column.to_string());
        let ascending = sort.is_none_or(|it| !it.descending);
        self.set_layout(Layout { sort: column, ascending, ..self.layout.clone() }, cx);
    }

    /// Asks again for what failed.
    pub fn try_again(&mut self, cx: &mut Cx<Self>) {
        let Some(looks) = &self.looks else { return };
        let name = looks.context.name.clone();
        self.clusters.update(cx, |it, _| it.retry(&name, Occasion::Press));
        looks.client.cluster().with(|it, now| it.retry(Occasion::Press, now));
        for list in looks.list.iter().chain(&looks.names) {
            list.follow.with(|it, _| it.retry(Occasion::Press));
        }
        if let Some(glance) = &looks.glance {
            glance.update(cx, |it, cx| it.try_again(cx));
        }
        if self.shows == Shows::Helm {
            self.read_helm_again(cx);
        }
        if let Some(gitops) = self.gitops() {
            gitops.update(cx, |it, cx| it.try_again(cx));
        }
        self.read_again(cx);
    }

    pub fn stand(&self, cx: &gpui::App) -> Stand {
        let ways = self.clusters.read(cx).ways();
        let looks = self.looks.as_ref();
        ways.zip(looks).map_or(Stand::Closed, |(ways, it)| ways.stand(&it.context.name))
    }

    /// A menu at a place in the window, for one who hears of it without the window.
    pub fn open_menu(&mut self, entries: Vec<Entry>, at: Point<Pixels>, cx: &mut Cx<Self>) {
        let (own, workspace) = (self.own, self.window.clone());
        cx.defer(move |cx| {
            let _ = own.update(cx, |_, window, cx| {
                let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
            });
        });
    }

    pub fn say(&mut self, words: impl Into<String>, cx: &mut Cx<Self>) {
        self.says = Some(words.into());
        cx.notify();
    }

    pub fn copy(&mut self, text: String, cx: &mut Cx<Self>) {
        let _ = self.window.update(cx, |it, cx| it.copy(text, cx));
    }

    /// The commands of those that are chosen, a line each, else the list's.
    pub fn as_kubectl(&self) -> Option<String> {
        let (looks, offered) = (self.looks.as_ref()?, self.offered()?);
        let (discovery, name) = (looks.discovery.as_ref()?, &looks.context.name);
        let chosen = chosen_names(self);
        if chosen.is_empty() {
            return self.list_as_kubectl();
        }
        let line = |id: &RowId| kubectl::object(name, &offered.served, discovery, id.as_ref());
        Some(chosen.iter().map(line).collect::<Vec<_>>().join("\n"))
    }

    pub fn list_as_kubectl(&self) -> Option<String> {
        let (looks, offered) = (self.looks.as_ref()?, self.offered()?);
        let (discovery, name) = (looks.discovery.as_ref()?, &looks.context.name);
        let (scope, wide) = (&looks.scope, self.layout.wide);
        Some(kubectl::list(name, &offered.served, discovery, scope, &self.selectors, wide))
    }

    /// Writes a text into a file that the person names.
    pub fn save(&mut self, name: String, text: String, cx: &mut Cx<Self>) {
        let folders = self.clusters.read(cx).platform().folders().clone();
        let folder = folders.path(overterm_platform::Folder::Downloads).to_owned();
        let asked = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(path))) = asked.await else { return };
            let written = {
                let path = path.clone();
                cx.background_executor().spawn(async move { std::fs::write(path, text) }).await
            };
            let says = match written {
                Ok(()) => format!("Written to {}.", path.display()),
                Err(error) => format!("{} couldn't be written: {error}.", path.display()),
            };
            let _ = this.update(cx, |this, cx| this.say(says, cx));
        })
        .detach();
    }

    // What lies over it.

    pub fn open_picker(&mut self, of: Of, window: &mut Window, cx: &mut Cx<Self>) {
        let picker = match of {
            Of::Namespaces => {
                self.want_names(cx);
                self.picks_namespaces(None)
            }
            Of::Contexts => {
                let shown = self.looks.as_ref().map(|it| &*it.context.name);
                Some(Picker::contexts(&self.clusters.read(cx).contexts, shown))
            }
            Of::Elsewhere { .. } => self.picks_elsewhere(cx),
            // Of a pod that was looked at: `Page::enter_these`.
            Of::Containers | Of::Revisions => None,
            // Once their files are read: `Page::open_templates`.
            Of::Templates => None,
        };
        let Some(picker) = picker else { return };
        let asks = match of {
            Of::Namespaces => "Namespaces — find one, type its name, or a,b",
            Of::Contexts => "Contexts",
            Of::Elsewhere { .. } => "Compare with… a context, or another namespace",
            Of::Containers | Of::Revisions | Of::Templates => return,
        };
        let (field, _hears) = self.asks(asks, window, cx);
        self.over = Some(Over::Picker { picker, field, _hears });
        cx.notify();
    }

    pub fn open_command(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        self.want_names(cx);
        let asks = "deploy · po shop · svc @fake-dev · widgets /blue · ctx · ns";
        let (field, _hears) = self.asks(asks, window, cx);
        self.over = Some(Over::Command { field, chosen: 0, _hears });
        cx.notify();
    }

    pub fn asks(
        &mut self,
        asks: &'static str,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) -> (Entity<Field>, Subscription) {
        let field = cx.new(|cx| Field::new(asks, cx));
        self.color(&field, cx);
        let hears = here::subscribe(&field, window, cx, Self::over_said);
        window.focus(&field.focus_handle(cx), cx);
        (field, hears)
    }

    /// The keyboard is the list's again.
    pub fn close_over(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        if self.over.take().is_some() {
            if let Some(looks) = &mut self.looks {
                looks.names = None;
            }
            window.focus(&self.focus, cx);
            cx.notify();
        }
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Cx<Self>) {
        self.theme = *theme;
        let over = match &self.over {
            Some(
                Over::Picker { field, .. }
                | Over::Command { field, .. }
                | Over::Scale { field, .. }
                | Over::Asks { field, .. }
                | Over::Forward { field, .. },
            ) => Some(field.clone()),
            Some(Over::Access(it)) => Some(it.field.clone()),
            _ => None,
        };
        let fields = [self.finds.clone(), self.filters.clone(), self.log.filters.clone()];
        for field in fields.iter().chain(&over) {
            self.color(field, cx);
        }
        if let Some(Over::Setting(it)) = &self.over {
            it.all_fields().for_each(|it| self.color(it, cx));
        }
        if let Some(Over::Resize(it)) = &self.over {
            it.fields().for_each(|it| self.color(it, cx));
        }
        self.color_charts(cx);
        self.color_edit(cx);
        if let Some(glance) = self.looks.as_ref().and_then(|it| it.glance.as_ref()) {
            glance.update(cx, |it, cx| it.apply(theme, cx));
        }
        if let Some((gitops, _)) = self.looks.as_ref().and_then(|it| it.gitops.as_ref()) {
            gitops.update(cx, |it, cx| it.apply(theme, cx));
        }
        cx.notify();
    }

    pub fn color(&self, field: &Entity<Field>, cx: &mut Cx<Self>) {
        let theme = &self.theme;
        let colors = overterm_field::FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        field.update(cx, |field, cx| {
            field.colors = colors;
            cx.notify();
        });
    }

    pub fn clipboard(&mut self, field: &Entity<Field>, event: &FieldEvent, cx: &mut Cx<Self>) {
        let (field, event) = (field.clone(), event.clone());
        let _ = self.window.update(cx, |it, cx| it.field_said(&field, &event, cx));
    }

    fn finds_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        match event {
            FieldEvent::Changed => cx.notify(),
            FieldEvent::Entered(_) => {
                let text = field.read(cx).text().to_owned();
                let first = self
                    .looks
                    .as_ref()
                    .and_then(|it| Some(it.catalog.matches(&text).first()?.kind().to_string()));
                if let Some(first) = first {
                    field.update(cx, |it, cx| it.set_text("", cx));
                    self.show_kind(&first, cx);
                    window.focus(&self.focus, cx);
                }
            }
            FieldEvent::Escaped => {
                field.update(cx, |it, cx| it.set_text("", cx));
                window.focus(&self.focus, cx);
                cx.notify();
            }
            _ => self.clipboard(field, event, cx),
        }
    }

    fn filter_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        match event {
            FieldEvent::Changed => {
                let text = field.read(cx).text().to_owned();
                self.set_filter(&text, cx);
            }
            FieldEvent::Entered(_) => window.focus(&self.focus, cx),
            // First the words go, then the field is left.
            FieldEvent::Escaped if !field.read(cx).text().is_empty() => self.set_filter("", cx),
            FieldEvent::Escaped => window.focus(&self.focus, cx),
            _ => self.clipboard(field, event, cx),
        }
    }

    fn over_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        match (event, &mut self.over) {
            (FieldEvent::Changed, Some(Over::Picker { picker, .. })) => {
                picker.set_query(field.read(cx).text());
                cx.notify();
            }
            (FieldEvent::Changed, Some(Over::Command { chosen, .. })) => {
                *chosen = 0;
                cx.notify();
            }
            (FieldEvent::Entered(_), Some(Over::Picker { picker, .. })) => {
                if let Some(item) = picker.selected() {
                    self.picked(item.choice, window, cx);
                }
            }
            (FieldEvent::Entered(_), Some(Over::Command { .. })) => self.enter(window, cx),
            (FieldEvent::Changed, Some(Over::Access(_))) => cx.notify(),
            (FieldEvent::Changed, Some(Over::Setting(it))) => {
                it.why = None;
                cx.notify();
            }
            (FieldEvent::Entered(_), Some(Over::Setting(_))) => self.save_setting(window, cx),
            (FieldEvent::Changed, Some(Over::Resize(it))) => {
                it.why = None;
                cx.notify();
            }
            (FieldEvent::Entered(_), Some(Over::Resize(_))) => self.resize_typed(window, cx),
            (FieldEvent::Changed, Some(Over::Scale { why, .. } | Over::Asks { why, .. })) => {
                *why = None;
                cx.notify();
            }
            (FieldEvent::Changed, Some(Over::Forward { why, .. })) => {
                *why = None;
                cx.notify();
            }
            (FieldEvent::Entered(_), Some(Over::Forward { .. })) => self.forward_typed(window, cx),
            (FieldEvent::Entered(_), Some(Over::Scale { .. })) => self.scale_typed(window, cx),
            (FieldEvent::Entered(_), Some(Over::Asks { .. })) => self.answered(window, cx),
            (FieldEvent::Escaped, _) => self.close_over(window, cx),
            _ => self.clipboard(field, event, cx),
        }
    }

    pub fn picked(&mut self, choice: Choice, window: &mut Window, cx: &mut Cx<Self>) {
        self.close_over(window, cx);
        match choice {
            Choice::Scope(scope) => self.show_namespaces(scope, cx),
            Choice::Context(name) => self.pick_context(&name, cx),
            Choice::Elsewhere { context, namespace } => {
                self.compare(context, namespace, window, cx)
            }
            Choice::Fills(fills, name) => self.fills_container(*fills, name, window, cx),
            Choice::Here(what, it) => self.container_here(what, *it, window, cx),
            Choice::Template(Ok(it)) => self.new_from(it, cx),
            Choice::Template(Err(why)) => self.say(why, cx),
            Choice::Runs(runs) => {
                let besides = match &*runs {
                    Runs::Release(..) => self.kinds_of_release(),
                    _ => Vec::new(),
                };
                self.wants_to_run(*runs, besides, window, cx);
            }
            Choice::Container(entry, name) => {
                self.enter_container(*entry, Some(name), window, cx);
            }
        }
    }

    /// Ticks one, and the list shows it at once: the picker stays.
    pub fn tick(&mut self, cx: &mut Cx<Self>) {
        let Some(Over::Picker { picker, .. }) = &mut self.over else { return };
        if let Some(scope) = picker.toggle() {
            self.show_namespaces(scope, cx);
        }
        cx.notify();
    }

    /// Up, down and ⌥↩ in what lies over the page. Whether it had a use for the key.
    pub fn over_key(&mut self, key: &str, is_alt: bool, cx: &mut Cx<Self>) -> bool {
        let by = match key {
            "up" => -1,
            "down" => 1,
            "enter" if is_alt && matches!(self.over, Some(Over::Picker { .. })) => {
                self.tick(cx);
                return true;
            }
            _ => return false,
        };
        if matches!(self.over, Some(Over::Forward { .. })) {
            self.step_port(by, cx);
            return true;
        }
        let count = self.completions(cx).len();
        match &mut self.over {
            Some(Over::Picker { picker, .. }) => picker.step(by),
            Some(Over::Command { chosen, .. }) if count > 0 => {
                *chosen = (*chosen as isize + by).rem_euclid(count as isize) as usize;
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Another of the ports the card offers: the field says it.
    pub fn step_port(&mut self, by: isize, cx: &mut Cx<Self>) {
        let Some(Over::Forward { asks, field, .. }) = &mut self.over else { return };
        if let Some(text) = asks.step(by) {
            field.update(cx, |it, cx| {
                it.set_text(&text, cx);
                it.select_all(cx);
            });
        }
        cx.notify();
    }

    /// What the command bar offers for what is typed.
    pub fn completions(&self, cx: &gpui::App) -> Vec<crate::command::Completion> {
        self.named(cx, |named, text, _| named.completions(text)).unwrap_or_default()
    }

    fn named<R>(&self, cx: &gpui::App, with: impl FnOnce(Named, &str, usize) -> R) -> Option<R> {
        let Some(Over::Command { field, chosen, .. }) = &self.over else { return None };
        let (names, looks) = (self.names().0, self.looks.as_ref());
        let contexts = self.clusters.read(cx).contexts.iter().map(|it| it.name.clone());
        let contexts: Vec<_> = contexts.collect();
        let none = Catalog::default();
        let catalog = looks.map_or(&none, |it| &it.catalog);
        let named = Named { catalog, namespaces: &names, contexts: &contexts };
        Some(with(named, field.read(cx).text(), *chosen))
    }

    /// Tab: the word becomes what is chosen.
    pub fn complete(&mut self, cx: &mut Cx<Self>) {
        let done = self.named(cx, |named, text, chosen| {
            Some(Named::complete(text, named.completions(text).get(chosen)?) + " ")
        });
        if let (Some(text), Some(Over::Command { field, chosen, .. })) =
            (done.flatten(), &mut self.over)
        {
            *chosen = 0;
            field.update(cx, |it, cx| it.set_text(&text, cx));
            cx.notify();
        }
    }

    fn enter(&mut self, window: &mut Window, cx: &mut Cx<Self>) {
        let command = self.named(cx, |named, text, chosen| {
            named.entered(text, named.completions(text).get(chosen))
        });
        match command.flatten() {
            Some(command) => {
                self.close_over(window, cx);
                self.run(&command, window, cx);
            }
            None => self.say("Not a command: a kind, then a namespace, /filter or @context.", cx),
        }
    }

    pub fn run(&mut self, command: &Command, window: &mut Window, cx: &mut Cx<Self>) {
        self.says = None;
        match command.does() {
            Does::Context(None) => return self.open_picker(Of::Contexts, window, cx),
            Does::Context(Some(name)) => return self.pick_context(&name, cx),
            Does::Namespace(None) => return self.open_picker(Of::Namespaces, window, cx),
            Does::Namespace(Some(name)) => return self.typed_namespace(&name, cx),
            Does::Everywhere => return self.show_namespaces(Scope::all(), cx),
            Does::GitOps(tool) => {
                if let Some(context) = &command.context {
                    self.pick_context(context, cx);
                    if self.says.is_some() {
                        return;
                    }
                }
                if let Some(why) = self.has_no(tool) {
                    return self.say(why, cx);
                }
                self.show_section(Section::GitOps, cx);
                if let Some(gitops) = self.gitops() {
                    gitops.update(cx, |it, cx| it.show_tool(tool, cx));
                }
            }
            Does::Kind(name) => {
                if let Some(context) = &command.context {
                    self.pick_context(context, cx);
                    if self.says.is_some() {
                        return;
                    }
                }
                let looks = self.looks.as_ref();
                let found = looks.and_then(|it| it.catalog.resolve(&name, it.discovery.as_ref()?));
                // A context that was picked just now hasn't said yet what it serves.
                let kind = match (found, looks.is_some_and(|it| it.discovery.is_none())) {
                    (Some(found), _) => found.kind().to_string(),
                    (None, true) => name,
                    (None, false) => {
                        return self.say(format!("This cluster has no kind “{name}”."), cx);
                    }
                };
                self.show_kind(&kind, cx);
            }
        }
        if command.is_everywhere {
            self.show_namespaces(Scope::all(), cx);
        } else if let Some(name) = &command.namespace {
            self.typed_namespace(name, cx);
        }
        let words = command.labels.as_ref().map(|it| format!("label:{it}"));
        let words: Vec<_> = command.filter.clone().into_iter().chain(words).collect();
        self.set_filter(&words.join(" "), cx);
    }

    /// Why `:flux` shows nothing. Argo CD's marks are looked for wherever it isn't.
    fn has_no(&self, tool: Option<Tool>) -> Option<String> {
        let looks = self.looks.as_ref().filter(|_| tool == Some(Tool::Flux))?;
        let mut served = overterm_kube_gitops::summary::served(looks.discovery.as_ref()?);
        let is_there = served.any(|(role, _)| role.tool() == Tool::Flux);
        (!is_there).then(|| format!("Flux isn't served by {}.", looks.context.name))
    }

    fn typed_namespace(&mut self, name: &str, cx: &mut Cx<Self>) {
        match crate::picker::typed_namespace(name) {
            Some(name) => self.show_namespaces(Scope::of([name]), cx),
            None => self.say(format!("“{name}” is no namespace's name."), cx),
        }
    }

    // Keys.

    /// Does what a key says, and says why where it does nothing. Whether it is one of the
    /// page's.
    pub fn press(&mut self, sign: &str, window: &mut Window, cx: &mut Cx<Self>) -> bool {
        self.says = None;
        cx.notify();
        if let Some(section) = Section::ALL.into_iter().find(|it| it.key() == sign) {
            self.show_section(section, cx);
            return true;
        }
        if self.forwards_press(sign, window, cx) || self.pinned_press(sign, cx) {
            return true;
        }
        match sign {
            ":" => self.open_command(window, cx),
            "n" => self.open_picker(Of::Namespaces, window, cx),
            "c" => self.open_picker(Of::Contexts, window, cx),
            "0" => self.show_namespaces(Scope::all(), cx),
            "/" | "w" if self.shows == Shows::Overview => {
                self.say("The Overview has no list. A card's press shows one.", cx);
            }
            "/" | "w" if self.shows == Shows::Helm => {
                self.say("Helm's releases have no filter and no wide columns.", cx);
            }
            "w" if self.shows == Shows::GitOps => {
                self.say("The GitOps section has no wide columns.", cx);
            }
            "k" if self.shows == Shows::GitOps => {
                let line = self.gitops().and_then(|it| it.read(cx).as_commands());
                match line {
                    Some(line) => {
                        self.copy(line, cx);
                        self.say("Copied.", cx);
                    }
                    None => self.say(NO_COMMAND, cx),
                }
            }
            "G" => match self.gitops() {
                Some(gitops) => gitops.update(cx, |it, cx| it.group_on(cx)),
                None => self.say("Only the GitOps section is grouped  g", cx),
            },
            "k" if self.shows == Shows::Helm => {
                if let Some(line) = self.as_helm() {
                    self.copy(line, cx);
                    self.say("Copied as helm.", cx);
                }
            }
            "w" => self.set_layout(Layout { wide: !self.layout.wide, ..self.layout.clone() }, cx),
            "/" => window.focus(&self.filters.focus_handle(cx), cx),
            "k" => {
                if let Some(line) = self.as_kubectl() {
                    self.copy(line, cx);
                    self.say("Copied as kubectl.", cx);
                }
            }
            "?" => self.over = Some(Over::Keys),
            "P" => self.show_all_pinned(cx),
            "C" => self.open_picker(Of::Elsewhere { is_namespaced: true }, window, cx),
            "l" => self.open_tab(Tab::Logs, cx),
            "i" => self.open_tab(Tab::Yaml, cx),
            "v" => self.open_tab(Tab::Events, cx),
            "h" => self.open_tab(Tab::History, cx),
            "x" => self.show_tree(cx),
            "m" => self.open_tab(Tab::Metrics, cx),
            "a" => self.ask_why(cx),
            "," => self.step_range(-1, cx),
            "." => self.step_range(1, cx),
            "[" => self.go_back(cx),
            "]" => self.go_forward(cx),
            "{" => self.step_tab(-1, cx),
            "}" => self.step_tab(1, cx),
            "r" => self.press_r(window, cx),
            "+" => self.wants(Wish::Scale(Replicas::By(1)), window, cx),
            "-" => self.wants(Wish::Scale(Replicas::By(-1)), window, cx),
            "=" => self.open_scale(window, cx),
            "R" => self.open_resize(window, cx),
            "p" => self.wants(Wish::Pause, window, cx),
            "s" => self.press_s(window, cx),
            "u" => self.wants(Wish::Cordon, window, cx),
            "y" => self.edit_chosen(cx),
            "N" => self.open_new(window, cx),
            "T" => self.open_templates(window, cx),
            "e" | "A" | "t" | "E" | "D" => {
                if let Some(inside) = keys::inside(sign) {
                    self.enter_chosen(inside, window, cx);
                }
            }
            "f" => self.forward_chosen(false, window, cx),
            "F" => self.forward_chosen(true, window, cx),
            "o" => self.open_forward(window, cx),
            "d" => match self.target(cx) {
                Ok(places) => self.connects(places, window, cx),
                Err(why) => self.say(why, cx),
            },
            "⌫" => self.wants(Wish::Delete, window, cx),
            // What has no key, by a button of the open object.
            TO_ENTRY => {
                let places = self.target(cx).unwrap_or_default();
                self.runs_of(Tabbed::ToEntry, places, window, cx);
            }
            FORCE | HARD_REFRESH | AUTO_SYNC | TERMINATE => {
                let act = keys::act(sign, None);
                if let Some(Act::Steer(steer)) = act {
                    self.wants(Wish::Steer(steer), window, cx);
                }
            }
            _ => return false,
        }
        true
    }

    /// What lies over the page has its keys before the field in it does, which would take
    /// ⌥↩ for ↩.
    pub fn over_key_down(
        &mut self,
        event: &gpui::KeyDownEvent,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let key = &event.keystroke;
        let is_done = match &mut self.over {
            None => false,
            Some(Over::Keys) => {
                self.over = None;
                cx.notify();
                true
            }
            Some(Over::Namespaces(_)) => self.namespaces_key(&key.key, cx),
            Some(Over::Compared(it)) => {
                self.over = it.under.take().map(|it| *it);
                cx.notify();
                true
            }
            // It came by itself: whoever types on hasn't read it yet.
            Some(Over::Left { .. }) => {
                if matches!(&*key.key, "escape" | "enter") {
                    self.over = None;
                    cx.notify();
                }
                true
            }
            Some(Over::Quick(_)) => self.quick_key(&key.key, cx),
            // A button in it may have the keyboard.
            Some(Over::Access(_) | Over::Setting(_) | Over::Resize(_)) if key.key == "escape" => {
                self.close_over(window, cx);
                true
            }
            Some(Over::Setting(_)) if key.key == "tab" => {
                self.next_setting(key.modifiers.shift, window, cx);
                true
            }
            Some(Over::Resize(_)) if key.key == "tab" => {
                self.next_size(key.modifiers.shift, window, cx);
                true
            }
            Some(Over::Access(it)) if key.key == "tab" => {
                let shows = !it.shows_holders;
                self.show_holders(shows, cx);
                true
            }
            Some(Over::Command { .. }) if key.key == "tab" => {
                self.complete(cx);
                true
            }
            Some(_) => self.over_key(&key.key, key.modifiers.alt, cx),
        };
        if is_done {
            cx.stop_propagation();
        }
    }

    /// Whether a key is the page's: a button that was pressed has the keyboard after that,
    /// and no use for it but to be pressed again. A field has all of them.
    fn has_keys(&self, key: &str, window: &Window, cx: &gpui::App) -> bool {
        let opened = self.opened_detail();
        let form = opened.and_then(|it| it.form.as_ref()).into_iter().flat_map(|it| &it.fields);
        let dates = opened.and_then(|it| it.charts.as_ref()).into_iter().flat_map(Charts::fields);
        let fields = [&self.finds, &self.filters, &self.log.filters].into_iter();
        let mut fields = fields.chain(form).chain(dates);
        let edit = self.edit.as_ref().map(|it| it.pane.focus_handle(cx));
        let is_editing = edit.is_some_and(|it| it.contains_focused(window, cx));
        let mut is_typing =
            || is_editing || fields.any(|it| it.focus_handle(cx).is_focused(window));
        self.focus.is_focused(window)
            || (self.over.is_none()
                && !matches!(key, "enter" | "space" | "tab")
                && self.focus.contains_focused(window, cx)
                && !is_typing())
    }

    pub fn key_down(&mut self, event: &gpui::KeyDownEvent, window: &mut Window, cx: &mut Cx<Self>) {
        self.touched(cx);
        let key = &event.keystroke;
        let stops = |cx: &mut Cx<Self>| cx.stop_propagation();
        if !self.has_keys(&key.key, window, cx) {
            return;
        }
        let sign = match &*key.key {
            "backspace" | "delete" => Some("⌫"),
            _ => typed(event),
        };
        if !key.modifiers.modified()
            && (self.runs_key(&key.key, cx)
                || self.helm_key(&key.key, cx)
                || self.pinned_key(&key.key, cx)
                || self.forwards_key(&key.key, window, cx))
        {
            return stops(cx);
        }
        // First a closer look at the charts goes, then the detail, then what is chosen.
        if key.key == "escape" && (self.leave_closer(cx) || self.close_detail(window, cx)) {
            return stops(cx);
        }
        // Under it is the app whose object it was.
        if !key.modifiers.modified()
            && self.opened_detail().is_none()
            && let Some(gitops) = self.gitops().cloned()
            && gitops.update(cx, |it, cx| {
                (key.key == "escape" && it.close_app(cx)) || it.app_key(&key.key, cx)
            })
        {
            return stops(cx);
        }
        // `m` is the list's, where it opens the menu of what is chosen; here it is the
        // metrics'.
        let is_ours = sign.is_some_and(|sign| sign == "m" || sign == "⌫");
        let is_done = !is_ours
            && match self.gitops() {
                Some(gitops) => {
                    gitops.update(cx, |it, cx| overterm_resource_list::key(it, event, window, cx))
                }
                None => overterm_resource_list::key(self, event, window, cx),
            };
        if is_done {
            return stops(cx);
        }
        if let Some(sign) = sign.map(ToOwned::to_owned)
            && self.press(&sign, window, cx)
        {
            stops(cx);
        }
    }
}

impl Looks {
    /// It isn't looked at now, and may be again soon.
    fn rest_gitops(&self, cx: &mut Cx<Page>) {
        if let Some((gitops, _)) = &self.gitops {
            gitops.update(cx, |it, cx| it.look(false, cx));
        }
    }

    pub fn follow(
        &self,
        kind: Kind,
        follow: Follow,
        tell: impl Fn() + Send + Sync + 'static,
        cx: &mut Cx<Page>,
    ) -> Followed {
        let (follow, runs) = self.client.follow(follow, tell);
        Followed { kind, follow, _runs: cx.background_executor().spawn(runs) }
    }

    fn look(&self, is_looked_at: bool) {
        self.client.cluster().with(|it, now| it.look(is_looked_at, now));
        for list in self.list.iter().chain(&self.names) {
            list.follow.with(|it, now| it.look(is_looked_at, now));
        }
    }
}
