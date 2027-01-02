//! GitOps: what Argo CD and Flux deploy into the namespaces that were picked, and from
//! where, what isn't well first.
//!
//! - **It follows its lists only while it shows.** What it read stays for a few minutes
//!   after that: whoever comes back soon finds it, and only what changed is read.
//! - **What a cluster has no Application for is read from Argo CD's marks**, as rows first
//!   and then one object at a time, within the minute that all pages share. Where the
//!   Applications say it all, no marked object is ever asked for.
//! - The rows are made off the main thread ([`making`]) and only shown here.
//! - It changes nothing, and tells the page what was pressed: it is drawn and given its
//!   keys while the page is at work, so it can't reach into that.

mod making;
mod marked;
mod view;

use std::collections::HashSet;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{
    Context as Cx, EventEmitter, FocusHandle, Pixels, Point, SharedString, Task, WeakEntity, Window,
};
use overterm_kube::{Client, Kept, Marked, seed};
use overterm_kube_detail::object::Link;
use overterm_kube_gitops::filter::{Filter, Part, View};
use overterm_kube_gitops::groups::{By, Heading, grouped};
use overterm_kube_gitops::health::Kind as MarkedKind;
use overterm_kube_gitops::ladder::State;
use overterm_kube_gitops::lists::{self, Looked, Pace, looked_in};
use overterm_kube_gitops::object::{Role, Tool};
use overterm_kube_gitops::objects::{self, Objects};
use overterm_kube_gitops::reads::Reads;
use overterm_kube_gitops::section::{Of, Row};
use overterm_kube_gitops::summary::served;
use overterm_kube_gitops::{command, controllers};
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::list::List;
use overterm_kube_rows::rows::Limits;
use overterm_kube_rows::scope::{ONE_BY_ONE, Scope};
use overterm_kube_rows::wire::Occasion;
use overterm_resource_list::{Arranged, Listing, Lists as _, chosen_names};
use overterm_window::{ChromeTheme, Entry, Workspace, keep_look, look};

use self::making::{Held, Made, Making};
use crate::clusters::wall;
use crate::page::Page;

/// It is made of thousands of rows at most this often.
const APART: Duration = Duration::from_millis(250);
/// Ages go on, though nothing new came.
const AGES: i64 = 30_000;
/// What was read is let go of when nobody looked for so long.
const RESTS: Duration = Duration::from_secs(300);
/// Of a kind that may not be listed across the cluster, so many places are followed.
const PLACES: usize = 2;
const PAGE: &str = "kubernetes";
const ARRANGED: &str = "gitops";

/// What the page is to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The detail of this one.
    Open(Of),
    /// The same of an object of an app that is open.
    Link(Link),
    Scope(Scope),
    Refresh,
    Copy(String, &'static str),
    /// What an agent is told of the app that is open, or why it isn't asked.
    Ask(Result<overterm_kube_gitops::brief::Brief, String>),
}

/// What a line of the list is told by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Name {
    Group(Heading),
    Row(Of),
}

/// A line as it is drawn.
enum Line {
    Group {
        heading: Heading,
        /// What is written over it, and how many it has.
        title: SharedString,
        said: SharedString,
        /// How what heads it is.
        head: Option<State>,
        is_open: bool,
    },
    /// Where it is in what was made.
    Row(usize),
}

struct Followed<K> {
    of: K,
    follow: Arc<Kept<Follow>>,
    /// Read where it may be, for it was refused across the cluster.
    is_instead: bool,
    _runs: Task<()>,
}

/// What is asked for, for as long as it is kept.
struct Asks {
    discovery: Arc<Discovery>,
    looked: Arc<[Looked]>,
    objects: Arc<Kept<Objects>>,
    roles: Vec<Followed<Role>>,
    /// Argo CD's and Flux's own programs, and where they are.
    controllers: Vec<Followed<Tool>>,
    argo_cds: Option<String>,
    marked: Arc<Kept<Marked>>,
    lists: Vec<Followed<MarkedKind>>,
    /// How those lists are read now.
    pace: Pace,
    _objects: Task<()>,
    _marked: Task<()>,
}

pub struct GitOps {
    page: Option<WeakEntity<Page>>,
    window: WeakEntity<Workspace>,
    theme: ChromeTheme,
    /// The page's: it has the keys.
    focus: FocusHandle,
    client: Rc<Client>,
    context: String,
    agents_place: String,
    /// The namespaces that somebody said may be read.
    may: Vec<String>,
    scope: Scope,
    asks: Option<Asks>,
    /// The page of an app that only marks tell of.
    app: Option<marked::Shown>,
    held: Held,
    pub made: Made,
    pub view: View,
    by: Option<By>,
    folded: HashSet<Heading>,
    lines: Vec<Line>,
    listing: Listing<Name, view::Column>,
    is_shown: bool,
    /// Another of these since a making began makes that worth nothing.
    round: u64,
    making: Option<Task<()>>,
    is_new: bool,
    rests: Option<Task<()>>,
    tells: mpsc::UnboundedSender<()>,
    _told: Task<()>,
}

impl EventEmitter<Event> for GitOps {}

/// Where it is, for whom and by what: the page's.
pub struct Place {
    /// What does something to an object of the section; none beside a checkout's panel.
    pub page: Option<WeakEntity<Page>>,
    pub window: WeakEntity<Workspace>,
    pub focus: FocusHandle,
    pub client: Rc<Client>,
    pub context: String,
    /// As an agent is told it.
    pub agents_place: String,
    pub may: Vec<String>,
    pub scope: Scope,
}

impl GitOps {
    pub fn new(place: Place, theme: ChromeTheme, cx: &mut Cx<Self>) -> Self {
        let (tells, mut told) = mpsc::unbounded::<()>();
        let _told = cx.spawn(async move |this, cx| {
            while told.next().await.is_some() {
                while told.try_recv().is_ok() {}
                if this.update(cx, |this, cx| this.make(cx)).is_err() {
                    return;
                }
                cx.background_executor().timer(APART).await;
            }
        });
        let mut listing = Listing::new(view::columns());
        if let Some(arranged) = look::<Arranged<view::Column>>(PAGE, ARRANGED, cx) {
            listing.arrange(arranged);
        }
        let Place { page, window, focus, client, context, agents_place, may, scope } = place;
        Self {
            page,
            window,
            theme,
            focus,
            client,
            context,
            agents_place,
            may,
            scope,
            asks: None,
            app: None,
            held: Held::default(),
            made: Made::default(),
            view: View::default(),
            by: None,
            folded: HashSet::new(),
            lines: Vec::new(),
            listing,
            is_shown: false,
            round: 0,
            making: None,
            is_new: false,
            rests: None,
            tells,
            _told,
        }
    }

    // What is asked for.

    /// What the cluster serves, as it is known now.
    pub fn discovered(&mut self, discovery: &Discovery, cx: &mut Cx<Self>) {
        if self.asks.as_ref().is_some_and(|it| *it.discovery == *discovery) {
            return;
        }
        let discovery = Arc::new(discovery.clone());
        let objects = Objects::new(&discovery, &self.may, &self.scope);
        let (objects, runs) = self.client.gitops(objects, self.tell());
        let _objects = cx.background_executor().spawn(runs);
        let looked: Arc<[Looked]> = looked_in(&discovery).into();
        let (marked, _marked) = self.marked(&looked, cx);
        let followed = objects::follow(&discovery, seed());
        let roles = followed.into_iter().map(|(role, it)| self.follow(role, it, false, cx));
        let mut asks = Asks {
            roles: roles.collect(),
            objects: Arc::new(objects),
            looked,
            controllers: Vec::new(),
            argo_cds: None,
            marked,
            lists: Vec::new(),
            pace: Pace::Not,
            discovery,
            _objects,
            _marked,
        };
        if served(&asks.discovery).any(|(role, _)| role.tool() == Tool::Flux) {
            let its = self.controllers(&asks.discovery, Tool::Flux, controllers::FLUX, cx);
            asks.controllers.extend(its);
        }
        self.asks = Some(asks);
        self.begin();
        self.look_at_all();
        self.make(cx);
    }

    /// The marks are looked for from the beginning.
    fn begin(&mut self) {
        self.round += 1;
        self.held = Held::default();
    }

    fn tell(&self) -> impl Fn() + Send + Sync + 'static {
        let tells = self.tells.clone();
        move || drop(tells.unbounded_send(()))
    }

    fn follow<K>(&self, of: K, follow: Follow, is_instead: bool, cx: &mut Cx<Self>) -> Followed<K> {
        let (follow, runs) = self.client.follow(follow, self.tell());
        let is_shown = self.is_shown;
        follow.with(|it, now| it.look(is_shown, now));
        let _runs = cx.background_executor().spawn(runs);
        Followed { of, follow: Arc::new(follow), is_instead, _runs }
    }

    fn marked(&self, looked: &[Looked], cx: &mut Cx<Self>) -> (Arc<Kept<Marked>>, Task<()>) {
        let kinds = looked.iter().filter(|it| it.list.is_some()).map(|it| it.kind.clone());
        let (marked, runs) = self.client.marked(Reads::new(kinds), self.tell());
        (Arc::new(marked), cx.background_executor().spawn(runs))
    }

    /// The programs of `tool` that are looked for in `namespace`.
    fn controllers(
        &self,
        discovery: &Discovery,
        tool: Tool,
        namespace: &str,
        cx: &mut Cx<Self>,
    ) -> Vec<Followed<Tool>> {
        let kinds: &[&str] = match tool {
            Tool::ArgoCd => &["deployments.apps", "statefulsets.apps"],
            Tool::Flux => &["deployments.apps"],
        };
        let kinds = kinds.iter().filter_map(|it| discovery.find(it));
        let follow = |kind: &overterm_kube_rows::discovery::Served| {
            let scope = Scope::of([namespace]);
            let list = List::within(kind.kind.clone(), scope, Limits::default());
            self.follow(tool, Follow::new(list, seed()), false, cx)
        };
        kinds.map(follow).collect()
    }

    pub fn set_scope(&mut self, scope: Scope, cx: &mut Cx<Self>) {
        if self.scope == scope {
            return;
        }
        self.scope = scope;
        self.listing.chosen.clear();
        let Some(asks) = &self.asks else { return };
        let looked = asks.looked.clone();
        asks.objects.with(|it, now| it.look_in(&self.may, &self.scope, now));
        let (marked, runs) = self.marked(&looked, cx);
        if let Some(asks) = &mut self.asks {
            (asks.marked, asks._marked) = (marked, runs);
            (asks.lists, asks.pace) = (Vec::new(), Pace::Not);
        }
        self.across_again(cx);
        self.begin();
        self.look_at_all();
        self.make(cx);
    }

    /// What was refused across the cluster is tried there again: elsewhere is another place
    /// now, or somebody may do more than before.
    fn across_again(&mut self, cx: &mut Cx<Self>) {
        let Some(mut asks) = self.asks.take() else { return };
        for (role, follow) in objects::follow(&asks.discovery, seed()) {
            let is_it = |it: &&mut Followed<Role>| it.of == role && it.is_instead;
            if let Some(list) = asks.roles.iter_mut().find(is_it) {
                *list = self.follow(role, follow, false, cx);
            }
        }
        if asks.lists.iter().any(|it| it.is_instead) {
            asks.lists = self.lists(&asks, cx);
        }
        self.asks = Some(asks);
    }

    /// The marks' lists, by the pace that they have now.
    fn lists(&self, asks: &Asks, cx: &mut Cx<Self>) -> Vec<Followed<MarkedKind>> {
        // As many are watched as for any other list, all together.
        let others = asks.roles.len() + asks.controllers.len();
        let watches = ONE_BY_ONE.saturating_sub(others);
        let all = lists::follow(&asks.looked, &self.scope, asks.pace, watches, seed());
        all.into_iter().map(|(of, it)| self.follow(of, it, false, cx)).collect()
    }

    pub fn look(&mut self, is_shown: bool, cx: &mut Cx<Self>) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        self.look_at_all();
        self.look_at_app(is_shown);
        self.rests = (!is_shown).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(RESTS).await;
                let _ = this.update(cx, |this, _| this.rest());
            })
        });
        if is_shown {
            self.make(cx);
        }
    }

    fn look_at_all(&self) {
        let Some(asks) = &self.asks else { return };
        let is_shown = self.is_shown;
        asks.objects.with(|it, _| it.look(is_shown));
        asks.marked.with(|it, _| it.look(is_shown));
        for follow in asks.follows() {
            follow.with(|it, now| it.look(is_shown, now));
        }
    }

    /// The objects that were read, and by whom they are asked for.
    pub fn objects(&self) -> Option<Arc<Kept<Objects>>> {
        Some(self.asks.as_ref()?.objects.clone())
    }

    /// Nobody came back.
    fn rest(&mut self) {
        (self.asks, self.app) = (None, None);
        self.begin();
        (self.made, self.lines) = (Made::default(), Vec::new());
    }

    /// Everything anew.
    pub fn try_again(&mut self, cx: &mut Cx<Self>) {
        let Some(asks) = &self.asks else { return };
        asks.objects.with(|it, now| it.retry(Occasion::Press, now));
        asks.marked.with(|it, _| it.reads.retry(Occasion::Press));
        for follow in asks.follows() {
            follow.with(|it, _| it.retry(Occasion::Press));
        }
        self.across_again(cx);
        self.make(cx);
    }

    /// Each second.
    pub fn ages(&mut self, cx: &mut Cx<Self>) {
        if self.is_shown && wall() - self.made.now >= AGES {
            self.make(cx);
        }
    }

    // What is made of it.

    fn make(&mut self, cx: &mut Cx<Self>) {
        self.is_new = true;
        self.make_on(cx);
    }

    /// One at a time: what comes meanwhile is in the next.
    fn make_on(&mut self, cx: &mut Cx<Self>) {
        if self.asks.is_none() || !self.is_shown || !self.is_new {
            return;
        }
        if self.making.is_some() {
            return;
        }
        self.tell_of_app();
        let Some(asks) = &self.asks else { return };
        let making = Making {
            context: self.context.clone(),
            scope: self.scope.clone(),
            discovery: asks.discovery.clone(),
            looked: asks.looked.clone(),
            objects: asks.objects.clone(),
            roles: asks.roles.iter().map(Followed::list).collect(),
            controllers: asks.controllers.iter().map(Followed::list).collect(),
            marked: asks.marked.clone(),
            lists: asks.lists.iter().map(Followed::list).collect(),
            held: self.held.clone(),
            now: wall(),
        };
        self.is_new = false;
        let round = self.round;
        let made = cx.background_executor().spawn(async move { making.make() });
        self.making = Some(cx.spawn(async move |this, cx| {
            let made = made.await;
            let _ = this.update(cx, |this, cx| {
                this.making = None;
                if this.round == round {
                    this.take(made, cx);
                }
                this.make_on(cx);
            });
        }));
    }

    fn take(&mut self, made: Made, cx: &mut Cx<Self>) {
        self.held = made.held.clone();
        self.made = made;
        self.go_on(cx);
        self.read_app();
        self.tell_agent(cx);
        self.lay_out();
        cx.notify();
    }

    /// Follows what the last look has shown to be of use.
    fn go_on(&mut self, cx: &mut Cx<Self>) {
        let Some(mut asks) = self.asks.take() else { return };
        for at in 0..asks.roles.len() {
            let list = &asks.roles[at];
            if list.is_instead {
                continue;
            }
            let places = asks.objects.read(|it| it.places(list.of).to_vec());
            let next = list.follow.read(|it| objects::instead(it, &places, PLACES, seed()));
            if let Some(next) = next {
                asks.roles[at] = self.follow(list.of, next, true, cx);
            }
        }
        let has_argo_cd = asks.roles.iter().any(|it| it.of == Role::Application);
        let home = self.made.argo_cds.clone().filter(|_| has_argo_cd);
        if home.is_some() && home != asks.argo_cds {
            asks.controllers.retain(|it| it.of != Tool::ArgoCd);
            let of = home.as_deref().unwrap_or_default();
            asks.controllers.extend(self.controllers(&asks.discovery, Tool::ArgoCd, of, cx));
            asks.argo_cds = home;
        }
        if asks.pace == self.held.pace {
            for at in 0..asks.lists.len() {
                let list = &asks.lists[at];
                if list.is_instead {
                    continue;
                }
                if let Some(next) = list.follow.read(|it| lists::instead(it, &self.may, seed())) {
                    asks.lists[at] = self.follow(list.of.clone(), next, true, cx);
                }
            }
        } else {
            asks.pace = self.held.pace;
            asks.lists = self.lists(&asks, cx);
        }
        self.asks = Some(asks);
    }

    /// The lines as the person wants them, of what was made last.
    fn lay_out(&mut self) {
        let section = &self.made.section;
        let mut rows = self.view.of(section);
        if let Some(sort) = &self.listing.sort {
            rows.sort_by(|a, b| {
                let order = view::order(sort.column, a, b);
                if sort.is_descending { order.reverse() } else { order }
            });
        }
        let place = |row: &Row| self.made.place(&row.of).map(Line::Row);
        let mut lines = Vec::new();
        match self.by {
            None => lines.extend(rows.into_iter().filter_map(place)),
            Some(by) => {
                for group in grouped(&rows, by, section) {
                    let is_open = !self.folded.contains(&group.heading);
                    lines.push(Line::Group {
                        title: group.heading.to_string().into(),
                        said: group.to_string().into(),
                        head: group.head.map(|it| it.state),
                        heading: group.heading,
                        is_open,
                    });
                    if is_open {
                        lines.extend(group.rows.into_iter().filter_map(place));
                    }
                }
            }
        }
        self.listing.has_folds = self.by.is_some();
        self.lines = lines;
        // What a filter or a fold hides isn't acted on.
        let shown: HashSet<Name> = (0..self.lines.len()).filter_map(|at| self.name(at)).collect();
        self.listing.chosen.keep(|it| shown.contains(it));
    }

    fn changed(&mut self, cx: &mut Cx<Self>) {
        self.lay_out();
        cx.notify();
    }

    // What the person does.

    pub fn set_filter(&mut self, text: &str, cx: &mut Cx<Self>) {
        let filter = Filter::new(text);
        if self.view.filter != filter {
            self.view.filter = filter;
            self.changed(cx);
        }
    }

    /// `:argo` and `:flux`; `None`: both.
    pub fn show_tool(&mut self, tool: Option<Tool>, cx: &mut Cx<Self>) {
        self.view.tool = tool;
        self.changed(cx);
    }

    fn press_state(&mut self, state: State, cx: &mut Cx<Self>) {
        let is_on = self.view.state == Some(state);
        (self.view.part, self.view.state) = (Part::Rows, (!is_on).then_some(state));
        self.changed(cx);
    }

    fn press_part(&mut self, part: Part, cx: &mut Cx<Self>) {
        self.view.state = None;
        self.view.part = if self.view.part == part { Part::Rows } else { part };
        self.changed(cx);
    }

    pub fn hide_ready(&mut self, hides: bool, cx: &mut Cx<Self>) {
        self.view.hides_ready = Some(hides);
        self.changed(cx);
    }

    /// Whether more than one Argo CD marks what is here.
    fn has_installations(&self) -> bool {
        let rows = self.made.section.rows.iter();
        let apps = rows.filter_map(|it| Some(&it.of.app()?.installation));
        apps.collect::<HashSet<_>>().len() > 1
    }

    /// `G`.
    pub fn group_on(&mut self, cx: &mut Cx<Self>) {
        self.group(By::after(self.by, self.has_installations()), cx);
    }

    fn group(&mut self, by: Option<By>, cx: &mut Cx<Self>) {
        self.by = by;
        self.folded.clear();
        self.changed(cx);
    }

    /// The one that is chosen.
    pub fn chosen(&self) -> Option<Of> {
        match self.listing.chosen.single() {
            Some(Name::Row(of)) => Some(of.clone()),
            _ => None,
        }
    }

    /// Those that are chosen, as their own programs ask for them.
    pub fn as_commands(&self) -> Option<String> {
        let names = chosen_names(self);
        let line = |it: &Name| match it {
            Name::Row(of) => command::of(of, &self.context),
            Name::Group(_) => None,
        };
        let lines: Vec<_> = names.iter().filter_map(line).collect();
        (!lines.is_empty()).then(|| lines.join("\n"))
    }

    pub fn apply(&mut self, theme: &ChromeTheme, cx: &mut Cx<Self>) {
        self.theme = *theme;
        cx.notify();
    }

    fn keep_arranged(&self, cx: &mut Cx<Self>) {
        if let Some(arranged) = self.listing.arranged() {
            keep_look(PAGE, ARRANGED, &arranged, cx);
        }
    }

    /// The page is at work while its keys come here: the menu opens after that.
    fn menu_at(
        &self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Cx<Self>,
    ) {
        let workspace = self.window.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| it.open_menu(entries, at, window, cx));
        });
    }

    #[cfg(test)]
    pub fn grouped_by(&self) -> Option<By> {
        self.by
    }

    #[cfg(test)]
    pub fn lines(&self) -> Vec<String> {
        let line = |line: &Line| match line {
            Line::Group { title, said, .. } => format!("# {title}: {said}"),
            Line::Row(at) => {
                let row = self.made.row(*at).unwrap();
                format!("{} {}: {}", row.of.kind(), row.of.name(), row.word)
            }
        };
        self.lines.iter().map(line).collect()
    }
}

impl<K: Clone> Followed<K> {
    fn list(&self) -> making::List<K> {
        (self.of.clone(), self.follow.clone())
    }
}

impl Asks {
    fn follows(&self) -> impl Iterator<Item = &Kept<Follow>> {
        let roles = self.roles.iter().map(|it| &*it.follow);
        let controllers = self.controllers.iter().map(|it| &*it.follow);
        roles.chain(controllers).chain(self.lists.iter().map(|it| &*it.follow))
    }
}
