//! The column: the pages of the tab in front, one of them shown, its address
//! and buttons over it, what it says under it.

use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use futures::channel::oneshot;
use gpui::{
    AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, IntoElement,
    Render, SharedString, Subscription, Task, WeakEntity, Window, canvas, div, prelude::*, px,
};
use overterm_browser::access::{self, Origin, Start};
use overterm_browser::actions::AgentActions;
use overterm_browser::agent_hosts::{NavigationGuard, Stopped};
use overterm_browser::device;
use overterm_browser::driving;
use overterm_browser::links::url_from_typed;
use overterm_browser::network::{Console, NetworkLog};
use overterm_browser::permissions::{self, Decision, Kind, Outcome as Granted};
use overterm_browser::status_line::{self, Facts, Mode, Tab};
use overterm_field::{Field, FieldColors, FieldEvent};
use overterm_layout::TabId;
use overterm_webview::{Config, Event, Guard, Place, State, Store, WebView, World};

use crate::agents::{Allows, Ask, NetworkReading, PageNow, Reply};
use overterm_window::{ChromeTheme, Icon, Workspace, button, plain};

use crate::keys::{
    BROWSER, Back, ClosePage, Forward, NewPage, NextPage, OpenLocation, PreviousPage, Reload,
    ReloadFromOrigin, ReopenPage, Stop,
};
use crate::pages::{Pages, Then};
use crate::{BROWSER as ABOUT, Wishes};

/// How often the page in sight is read: its title, whether it loads, whether
/// a press in it took the keyboard.
const EVERY: Duration = Duration::from_millis(200);

/// Said where no page can be laid in the window.
pub(crate) const ELSEWHERE: &str =
    "Pages can’t be shown inside the window on this system yet: they open in your browser.";

/// The profile of a page no tab has any more.
const PROFILE: &str = "default";

pub(crate) fn now() -> f64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |it| it.as_secs_f64())
}

/// Where a page is: its view's word, else where it was sent.
fn now_of(shown: &Shown, page: &crate::pages::Page) -> String {
    let address = shown.view.as_ref().map(|it| it.state().address).unwrap_or_default();
    if address.is_empty() { page.address.clone() } else { address }
}

/// One page's view and what it last said.
pub(crate) struct Shown {
    pub(crate) view: Option<Rc<WebView>>,
    state: State,
    /// Why its last load failed, until the next.
    failed: Option<String>,
    /// What its page logged, and the requests it made: memory only.
    pub(crate) console: Console,
    network: NetworkLog,
    /// What agents did on it: the Agent tab's rows.
    actions: AgentActions,
    /// What it tells, heard as long as it is there.
    _heard: Task<()>,
}

/// A tab's agents driving its browser (Swift's `BrowserSession+Driving`,
/// for the tab's pages together): how many calls run, the band's state,
/// whether the person holds it, and why the calls in flight are ending.
#[derive(Default)]
struct Drive {
    calls: usize,
    state: Option<driving::State>,
    taken_over: bool,
    /// What the calls in flight read now: the person stopped them or took
    /// over; until the last of them ends.
    ending: Option<String>,
    linger: Option<Task<()>>,
}

/// A tab's guard while its agent's calls run: what it holds, and what the
/// pages it holds may go to.
#[derive(Default)]
struct Guarding {
    state: NavigationGuard,
    allows: Option<Allows>,
}

pub(crate) struct Column {
    pub(crate) workspace: WeakEntity<Workspace>,
    pub(crate) wishes: Rc<dyn Fn(&App) -> Wishes>,
    pub(crate) theme: ChromeTheme,
    pub(crate) focus: FocusHandle,
    address: Entity<Field>,
    /// Each terminal tab's pages.
    tabs: HashMap<TabId, Pages>,
    /// The tab whose pages show.
    front: Option<TabId>,
    /// Each tab's guard on its pages' own navigations, while an agent acts.
    guards: HashMap<TabId, Guarding>,
    /// Agents' scripts waiting on a page, by page: a dialog opening ends them
    /// at once rather than leaving the agent waiting.
    ends: HashMap<u64, Vec<oneshot::Sender<String>>>,
    /// Each tab's agents driving its browser.
    drives: HashMap<TabId, Drive>,
    /// The pages' requests for a device the person is asked about, by page.
    asking: Vec<(u64, overterm_webview::Permission)>,
    /// A prompt's answer, typed by the person.
    prompt: Entity<Field>,
    /// The drawer under the page, open at a tab.
    drawer: Option<Tab>,
    /// Each tab's servers, for the new-page view; and those it last listed.
    pub(crate) servers: Option<crate::Servers>,
    listed: Vec<crate::Server>,
    /// The page's storage as the drawer last read it.
    storage: Option<Result<Vec<overterm_browser::agent_data::Storage>, String>>,
    pub(crate) views: HashMap<u64, Shown>,
    next: u64,
    pub(crate) is_shown: bool,
    /// Where it shows: beside the terminal, full size over the tabs. One
    /// browser, lent to either — never both at once.
    aside: bool,
    full: bool,
    store: Store,
    /// Where its files go: none until the app says (tests, mostly).
    pub(crate) files: Option<crate::downloads::Files>,
    /// The app's history, and the History view while it shows.
    pub(crate) history: Option<crate::history::History>,
    pub(crate) history_view: Option<crate::history::HistoryView>,
    /// What each page was last recorded as: its address and title.
    pub(crate) visited: HashMap<u64, String>,
    /// This run's downloads; those going, by the column's number; the one an
    /// agent started, waiting on the person.
    pub(crate) downloads: overterm_browser::downloads::Downloads,
    pub(crate) running_downloads: HashMap<u64, crate::downloads::Running>,
    pub(crate) next_download: u64,
    pub(crate) asking_download: Option<u64>,
    /// The profiles there are, the one new pages open in, and whether the
    /// profile chip's list shows.
    pub(crate) profiles: Option<crate::device::Profiles>,
    pub(crate) new_page_profile: String,
    pub(crate) profile_menu: bool,
    /// The installed Safari's version, for the user agents.
    pub(crate) safari: String,
    /// The scale the device in sight was last laid at.
    pub(crate) device_scale: Rc<std::cell::Cell<Option<f64>>>,
    /// What Shields went by when last laid; how the column writes a setting.
    pub(crate) shields_wanted: crate::shields::Wanted,
    pub(crate) writes: Option<crate::Writes>,
    /// What pages' notifications and the location reach outside the app.
    pub(crate) system: crate::System,
    /// The notifications posted this run, where they weren't shown
    /// (recorded: a test, an isolated run).
    pub(crate) recorded: Vec<permissions::PageNotice>,
    /// The site menu shows, under the toolbar.
    pub(crate) site_menu: bool,
    reading: Option<Task<()>>,
    _heard: Vec<Subscription>,
}

impl Column {
    pub(crate) fn new(
        workspace: WeakEntity<Workspace>,
        wishes: Rc<dyn Fn(&App) -> Wishes>,
        store: Store,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx.new(|cx| Field::new("Address, :port or search", cx));
        let field =
            cx.subscribe_in(
                &address,
                window,
                |this: &mut Self, _, event, window, cx| match event {
                    FieldEvent::Entered(_) => this.go(window, cx),
                    FieldEvent::Escaped => {
                        this.show_address(true, window, cx);
                        this.focus_page(window, cx);
                    }
                    _ => {}
                },
            );
        let focus = cx.focus_handle();
        // A press elsewhere in the window: the page lets go of the keyboard, which
        // the system would leave with it.
        let left = cx.on_focus_out(&focus, window, |this: &mut Self, _, _, cx| {
            if let Some(shown) = this.active_shown(cx)
                && let Some(view) = &shown.view
            {
                view.give_keyboard_back();
            }
        });
        Self {
            workspace,
            wishes,
            theme: ChromeTheme::default(),
            focus,
            address,
            tabs: HashMap::new(),
            front: None,
            guards: HashMap::new(),
            ends: HashMap::new(),
            drives: HashMap::new(),
            asking: Vec::new(),
            prompt: cx.new(|cx| Field::new("Answer", cx)),
            drawer: None,
            servers: None,
            listed: Vec::new(),
            storage: None,
            views: HashMap::new(),
            next: 1,
            is_shown: false,
            aside: false,
            full: false,
            store,
            files: None,
            history: None,
            history_view: None,
            visited: HashMap::new(),
            downloads: Default::default(),
            running_downloads: HashMap::new(),
            next_download: 0,
            asking_download: None,
            profiles: None,
            new_page_profile: overterm_browser::profiles::DEFAULT_ID.to_owned(),
            profile_menu: false,
            safari: overterm_webview::safari_version(),
            device_scale: Rc::default(),
            shields_wanted: Default::default(),
            writes: None,
            system: crate::System::default(),
            recorded: Vec::new(),
            site_menu: false,
            reading: None,
            _heard: vec![field, left],
        }
    }

    pub(crate) fn color(&mut self, cx: &mut Context<Self>) {
        let theme = &self.theme;
        let colors = FieldColors {
            text: theme.text,
            dim: theme.text3,
            selection: theme.accent.opacity(0.4),
        };
        self.address.update(cx, |it, _| it.colors = colors);
        cx.notify();
    }

    /// Shown or put away in one of its two places: shown in one, it leaves
    /// the other.
    pub(crate) fn set_shown_in(
        &mut self,
        full: bool,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let other_shown = if full { self.aside } else { self.full };
        if full {
            self.full = shown;
        } else {
            self.aside = shown;
        }
        if shown && other_shown {
            let workspace = self.workspace.clone();
            window.defer(cx, move |window, cx| {
                let _ = workspace.update(cx, |it, cx| {
                    if full {
                        it.close_aside(ABOUT.id, window, cx);
                    } else {
                        // The page over the tabs goes as its key would take it.
                        it.show_panel(crate::BROWSER_PAGE.id, window, cx);
                    }
                });
            });
        }
        let shown = self.aside || self.full;
        if shown != self.is_shown {
            self.set_shown(shown, window, cx);
        }
    }

    /// Where it shows: beside the terminal, full size.
    #[cfg(test)]
    pub(crate) fn places(&self) -> (bool, bool) {
        (self.aside, self.full)
    }

    pub(crate) fn set_shown(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.is_shown = shown;
        if shown {
            self.reading = Some(cx.spawn_in(window, async move |this, cx| {
                loop {
                    cx.background_executor().timer(EVERY).await;
                    if this.update_in(cx, |this, window, cx| this.read(window, cx)).is_err() {
                        return;
                    }
                }
            }));
        } else {
            self.reading = None;
            self.hide_all();
            self.read_servers(cx);
        }
        cx.notify();
    }

    pub(crate) fn hide_all(&self) {
        for view in self.views.values().filter_map(|it| it.view.as_ref()) {
            view.place(None);
        }
    }

    fn next_id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// The tab in front, by the window's own word; its pages, made where it
    /// has none yet. Those of tabs that are gone are dropped.
    fn settle_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(workspace) = self.workspace.upgrade() else { return };
        let tabs = workspace.read(cx).tabs();
        let front = tabs.selected_id();
        let gone: Vec<TabId> =
            self.tabs.keys().copied().filter(|it| tabs.get(*it).is_none()).collect();
        for tab in gone {
            self.guards.remove(&tab);
            if let Some(pages) = self.tabs.remove(&tab) {
                for id in pages.ids() {
                    self.views.remove(&id);
                    self.visited.remove(&id);
                    self.downloads_gone(id);
                }
            }
        }
        if front != self.front {
            self.hide_all();
            self.front = front;
            self.show_address(true, window, cx);
        }
    }

    /// Every tab's pages.
    pub(crate) fn tabs_pages(&self) -> impl Iterator<Item = &Pages> {
        self.tabs.values()
    }

    /// Where `tab`'s pages are, in their order; new pages left out.
    pub(crate) fn addresses(&self, tab: TabId) -> Vec<String> {
        let Some(pages) = self.tabs.get(&tab) else { return Vec::new() };
        let now = |page: &crate::pages::Page| match self.views.get(&page.id) {
            Some(shown) => now_of(shown, page),
            None => page.address.clone(),
        };
        pages.list().iter().map(now).filter(|it| !it.is_empty()).collect()
    }

    pub(crate) fn pages(&self) -> Option<&Pages> {
        self.tabs.get(&self.front?)
    }

    pub(crate) fn pages_mut(&mut self) -> Option<&mut Pages> {
        let front = self.front?;
        Some(self.tabs.entry(front).or_default())
    }

    fn active_shown(&self, _: &App) -> Option<&Shown> {
        self.views.get(&self.pages()?.active()?.id)
    }

    /// What a change to the pages asks for: a view made where the page has
    /// none, and an address loaded.
    fn then(&mut self, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        self.then_in(self.front, then, window, cx);
    }

    fn then_in(
        &mut self,
        tab: Option<TabId>,
        then: Then,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.then_as(tab, then, true, window, cx);
    }

    /// `personal`: the load is the person's (or an agent's checked one),
    /// which no guard holds; else the page's own, as a popup's is.
    fn then_as(
        &mut self,
        tab: Option<TabId>,
        then: Then,
        personal: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.make_views_of(tab, window, cx);
        if let Some(tab) = tab {
            self.sync_guards(tab);
        }
        if let Then::Load(id, address) = then {
            match self.views.get_mut(&id) {
                Some(Shown { view: Some(view), failed, .. }) => {
                    *failed = None;
                    if personal {
                        view.load(&address);
                    } else {
                        view.load_as_page(&address);
                    }
                }
                _ if !WebView::is_supported() => cx.open_url(&address),
                _ => {}
            }
        }
        self.show_address(true, window, cx);
        cx.notify();
    }

    fn make_views(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.make_views_of(self.front, window, cx);
    }

    fn make_views_of(&mut self, tab: Option<TabId>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(pages) = tab.and_then(|it| self.tabs.get(&it)) else { return };
        let missing: Vec<(u64, String)> = pages
            .list()
            .iter()
            .filter(|it| !self.views.contains_key(&it.id))
            .map(|it| (it.id, it.profile.clone()))
            .collect();
        let wishes = (self.wishes)(cx);
        let list = self.profile_list(cx);
        let mut made = false;
        for (id, profile) in missing {
            let (tell, mut events) = mpsc::unbounded();
            let heard = cx.spawn_in(window, async move |this, cx| {
                while let Some(event) = events.next().await {
                    let told =
                        this.update_in(cx, |this, window, cx| this.told(id, event, window, cx));
                    if told.is_err() {
                        return;
                    }
                }
            });
            let profile = overterm_browser::profiles::profile(Some(&profile), &list);
            let notifications = crate::permissions::book(cx).notification_states(&profile.id);
            let config = Config {
                permissions: Some(overterm_webview::Permissions { notifications }),
                store: self.store,
                user_agent: device::fallback(wishes.user_agent, &wishes.user_agent_custom),
                application_name: device::application_name(wishes.user_agent, &self.safari),
                profile: profile.store().map(str::to_owned),
                ..Config::default()
            };
            let view = WebView::new(window, &config, tell).map(Rc::new);
            let shown = Shown {
                view,
                state: State::default(),
                failed: None,
                console: Console::default(),
                network: NetworkLog::default(),
                actions: AgentActions::default(),
                _heard: heard,
            };
            self.views.insert(id, shown);
            made = true;
        }
        if made {
            self.lay_shields(true, cx);
        }
    }

    /// Whether an agent drives the page's tab now: its calls run, or its band shows.
    pub(crate) fn driven(&self, id: u64) -> bool {
        self.tab_of(id)
            .and_then(|tab| self.drives.get(&tab))
            .is_some_and(|it| it.calls > 0 || it.state.is_some())
    }

    /// The tab whose pages have this one.
    fn tab_of(&self, id: u64) -> Option<TabId> {
        self.tabs.iter().find(|(_, it)| it.ids().any(|it| it == id)).map(|it| *it.0)
    }

    /// Each page of `tab` held to what its guard allows, or let go.
    fn sync_guards(&self, tab: TabId) {
        let Some(pages) = self.tabs.get(&tab) else { return };
        let guarding = self.guards.get(&tab);
        for id in pages.ids() {
            let Some(view) = self.views.get(&id).and_then(|it| it.view.as_ref()) else { continue };
            let allows = guarding
                .filter(|it| it.state.holds(id))
                .and_then(|it| it.allows.clone())
                .map(|Allows(allows)| -> Guard { Rc::new(move |address: &str| allows(address)) });
            view.guard(allows);
        }
    }

    /// One hold of `tab`'s guard ends.
    fn release(&mut self, tab: TabId) {
        if let Some(guarding) = self.guards.get_mut(&tab) {
            guarding.state.release();
            if !guarding.state.is_holding() {
                guarding.allows = None;
            }
        }
        self.sync_guards(tab);
    }

    fn told(&mut self, id: u64, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Changed => {}
            Event::Console { level, message, uncaught } => {
                if let Some(shown) = self.views.get_mut(&id) {
                    shown.console.log(&level, &message, uncaught, now());
                }
                cx.notify();
            }
            Event::Network(event) => {
                if let Some(shown) = self.views.get_mut(&id) {
                    shown.network.apply(event, false);
                }
                cx.notify();
            }
            Event::Permission(asked) => self.requested(id, asked, cx),
            Event::Notification { id: asked, notice } => self.notified(id, asked, notice, cx),
            Event::Download(event) => self.downloaded(id, event, window, cx),
            Event::Dialog(_) => {
                let said = "The page opened a dialog: its script waits on it.";
                for end in self.ends.remove(&id).unwrap_or_default() {
                    let _ = end.send(said.to_owned());
                }
                if self.pages().and_then(|it| it.active()).is_some_and(|it| it.id == id) {
                    let text = self
                        .views
                        .get(&id)
                        .and_then(|it| it.view.as_ref())
                        .and_then(|it| it.dialog())
                        .and_then(|it| it.default_text)
                        .unwrap_or_default();
                    self.prompt.update(cx, |it, cx| it.set_text(&text, cx));
                }
                cx.notify();
            }
            Event::Stopped { address, method } => {
                if let Some(tab) = self.tab_of(id) {
                    let stopped = Stopped { address, method, page: id };
                    self.guards.entry(tab).or_default().state.stopped(stopped);
                }
            }
            Event::Failed { address, error } => {
                if let Some(shown) = self.views.get_mut(&id) {
                    shown.failed = Some(if address.is_empty() {
                        error
                    } else {
                        format!("{address} can’t be opened: {error}")
                    });
                }
            }
            Event::Opens(address) => {
                if let Some(tab) = self.tab_of(id) {
                    let new = self.next_id();
                    let then = self.tabs.entry(tab).or_default().open(new, &address);
                    // A popup made while a call runs is held as its opener;
                    // its load is the page's own, never the person's. Of a
                    // page an agent's call drives, it is that agent's.
                    let guard = &mut self.guards.entry(tab).or_default().state;
                    let by_agent = guard.holds(id);
                    guard.opened(new);
                    let origin = if by_agent { Origin::Agent } else { Origin::Tab };
                    self.mark_new(tab, new, origin, cx);
                    // A popup is its opener's: the same profile, so the same store.
                    let pages = self.tabs.entry(tab).or_default();
                    let opener =
                        pages.list().iter().find(|it| it.id == id).map(|it| it.profile.clone());
                    if let (Some(opener), Some(page)) = (opener, pages.get_mut(new)) {
                        page.profile = opener;
                    }
                    self.then_as(Some(tab), then, false, window, cx);
                }
            }
        }
        self.read(window, cx);
    }

    /// The tab's servers read again while the new-page view shows; let go
    /// when it doesn't.
    fn read_servers(&mut self, cx: &mut Context<Self>) {
        let Some(servers) = self.servers.clone() else { return };
        let blank = self.pages().and_then(|it| it.active()).is_none_or(|it| it.address.is_empty());
        let tab = self.front.filter(|_| blank && self.is_shown);
        let listed = servers(tab, cx);
        if listed != self.listed {
            self.listed = listed;
            cx.notify();
        }
    }

    /// The page in sight, read again; the keyboard follows a press in it.
    fn read(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.read_servers(cx);
        self.lay_shields(false, cx);
        if self.read_downloads() {
            cx.notify();
        }
        let Some(id) = self.pages().and_then(|it| it.active()).map(|it| it.id) else { return };
        let Some(shown) = self.views.get_mut(&id) else { return };
        let Some(view) = &shown.view else { return };
        let state = view.state();
        if state.has_keyboard && !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        }
        if state != shown.state {
            // None at all is a load that failed before anything was committed: the
            // page is still where it was asked to go, as Safari keeps it.
            let address = (state.address != shown.state.address && !state.address.is_empty())
                .then(|| state.address.clone());
            let title = state.title.clone();
            let settled = (!state.is_loading).then(|| (state.address.clone(), state.title.clone()));
            shown.state = state;
            if let Some((address, title)) = settled {
                self.record_visit(id, &address, &title, cx);
            }
            if let Some(page) = self.pages_mut().and_then(|it| it.get_mut(id)) {
                if let Some(address) = address {
                    page.address = address;
                }
                page.title = title;
            }
            self.show_address(false, window, cx);
            cx.notify();
        }
    }

    /// The address field says where the page is, unless the person is typing
    /// in it; `always` even then.
    fn show_address(&mut self, always: bool, window: &Window, cx: &mut Context<Self>) {
        let address = self
            .pages()
            .and_then(|it| it.active())
            .map(|it| it.address.clone())
            .unwrap_or_default();
        let field = self.address.read(cx);
        let typing = field.focus_handle(cx).is_focused(window);
        if (always || !typing) && field.text() != address {
            self.address.update(cx, |it, cx| it.set_text(&address, cx));
        }
    }

    /// What was typed, opened.
    fn go(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let typed = self.address.read(cx).text().to_owned();
        let engine = (self.wishes)(cx).engine;
        // A bare port: one of the tab's servers, the only one it begins.
        let ports: Vec<u16> = self.listed.iter().map(|it| it.port).collect();
        let server = overterm_browser::start::server_for_typed(&typed, &ports)
            .and_then(|port| self.listed.iter().find(|it| it.port == port))
            .and_then(|it| overterm_browser::url::Url::parse(&it.url));
        let Some(url) = server.or_else(|| url_from_typed(&typed, engine)) else { return };
        let id = self.next_id();
        let Some(pages) = self.pages_mut() else { return };
        let then = pages.load(id, url.as_str());
        self.mark_new_here(id, cx);
        self.then(then, window, cx);
        self.focus_page(window, cx);
    }

    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        if let Some(view) = self.active_shown(cx).and_then(|it| it.view.clone()) {
            view.focus();
        }
    }

    /// An address from elsewhere in the app: a port, a link in a terminal.
    pub(crate) fn open(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(url) = overterm_browser::url::Url::parse(address) else { return };
        self.settle_front(window, cx);
        let id = self.next_id();
        let Some(pages) = self.pages_mut() else { return };
        let then = pages.take(id, &url);
        self.mark_new_here(id, cx);
        self.then(then, window, cx);
    }

    fn active_view(&self, cx: &App) -> Option<Rc<WebView>> {
        self.active_shown(cx).and_then(|it| it.view.clone())
    }

    /// An agent's question about the pages of `tab`, answered on `answer`.
    pub(crate) fn agent(
        &mut self,
        tab: TabId,
        ask: Ask,
        answer: oneshot::Sender<Result<Reply, String>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = |shown: Option<&Shown>, page: &crate::pages::Page| {
            let state =
                shown.and_then(|it| it.view.as_ref()).map(|it| it.state()).unwrap_or_default();
            PageNow {
                ask_first: page.ask_first,
                title: if state.title.is_empty() { page.title.clone() } else { state.title },
                address: if state.address.is_empty() {
                    page.address.clone()
                } else {
                    state.address
                },
                is_loading: state.is_loading,
            }
        };
        let active = self.tabs.get(&tab).and_then(|it| it.active()).map(|it| it.id);
        let view = active.and_then(|it| self.views.get(&it)).and_then(|it| it.view.clone());
        let no_page = || Err("No page open: browser_navigate opens one.".to_owned());
        // Stopped or taken over: what the calls in flight ask now ends them,
        // but their end and their guard's release.
        let ending = self.drives.get(&tab).and_then(|it| it.ending.clone());
        if let Some(why) = ending
            && !matches!(ask, Ask::End { .. } | Ask::Release(_))
        {
            let _ = answer.send(Err(why));
            return;
        }
        // A locked page showing: no agent reaches it; its tab's own pages
        // are still listed, opened, chosen and closed.
        let kept = self.tabs.get(&tab).and_then(|it| it.active()).is_some_and(|it| it.locked);
        let still = matches!(
            ask,
            Ask::Pages
                | Ask::Open(_)
                | Ask::Select(_)
                | Ask::Close(_)
                | Ask::Network(Some(_))
                | Ask::Begin(_)
                | Ask::End { .. }
                | Ask::Hold(_)
                | Ask::Release(_)
                | Ask::TakeStopped
        );
        if kept && !still {
            let _ = answer.send(Err(access::KEPT_REFUSAL.to_owned()));
            return;
        }
        // An index an agent gives is of its tab's own pages.
        let own = |pages: Option<&Pages>, at: usize| {
            pages.and_then(|it| it.own().get(at).map(|(real, _)| *real))
        };
        let given = match &ask {
            Ask::Select(at) | Ask::Close(at) | Ask::Network(Some(at)) => Some(*at),
            _ => None,
        };
        let real = given.map(|at| own(self.tabs.get(&tab), at));
        let ask = match (ask, real) {
            (Ask::Network(Some(_)), Some(None)) => {
                let _ = answer.send(Ok(Reply::Network(None)));
                return;
            }
            (Ask::Select(at) | Ask::Close(at), Some(None)) => {
                let _ = answer.send(Err(format!("No tab {at}: browser_tabs lists them.")));
                return;
            }
            (Ask::Select(_), Some(Some(real))) => Ask::Select(real),
            (Ask::Close(_), Some(Some(real))) => Ask::Close(real),
            (Ask::Network(Some(_)), Some(Some(real))) => Ask::Network(Some(real)),
            (other, _) => other,
        };
        let reply = match ask {
            Ask::Begin(asker) => self.begin(tab, asker, cx),
            Ask::Access(open) => {
                if let Some(page) = self.tabs.get_mut(&tab).and_then(|pages| {
                    let id = pages.active()?.id;
                    pages.get_mut(id)
                }) {
                    page.ask_first = false;
                    page.locked = !open;
                }
                cx.notify();
                Ok(Reply::Done)
            }
            Ask::End { began, asker, tool, action, outcome } => {
                if let Some(shown) = active.and_then(|it| self.views.get_mut(&it)) {
                    shown.actions.append(&tool, &action, &asker, outcome, self::now());
                }
                if began {
                    self.end(tab, &action, window, cx);
                }
                Ok(Reply::Done)
            }
            Ask::Page => {
                let page = self.tabs.get(&tab).and_then(|it| it.active());
                Ok(Reply::Page(page.map(|it| now(self.views.get(&it.id), it))))
            }
            Ask::Pages => {
                // Its own pages, never a locked one.
                let pages = self.tabs.get(&tab);
                let own = pages.map(Pages::own).unwrap_or_default();
                let list =
                    own.iter().map(|(_, page)| now(self.views.get(&page.id), page)).collect();
                let active_at = pages.map(Pages::active_index);
                let active = own.iter().position(|(real, _)| Some(*real) == active_at);
                Ok(Reply::Pages(list, active))
            }
            Ask::Load(address) => {
                let id = self.next_id();
                let then = self.tabs.entry(tab).or_default().load(id, &address);
                // The page it loads in is held, a new one too: a redirect
                // from its first load is stopped and asked.
                self.agent_page(tab);
                self.mark_new(tab, id, Origin::Agent, cx);
                self.then_in(Some(tab), then, window, cx);
                Ok(Reply::Done)
            }
            Ask::Open(address) => {
                let id = self.next_id();
                let then = self
                    .tabs
                    .entry(tab)
                    .or_default()
                    .open(id, address.as_deref().unwrap_or_default());
                self.agent_page(tab);
                self.mark_new(tab, id, Origin::Agent, cx);
                self.then_in(Some(tab), then, window, cx);
                Ok(Reply::Done)
            }
            Ask::Hold(allows) => {
                let guarding = self.guards.entry(tab).or_default();
                guarding.state.hold(active);
                guarding.allows = Some(allows);
                self.sync_guards(tab);
                Ok(Reply::Done)
            }
            Ask::Release(after) => {
                if after.is_zero() {
                    self.release(tab);
                } else {
                    cx.spawn_in(window, async move |this, cx| {
                        cx.background_executor().timer(after).await;
                        let _ = this.update(cx, |this, _| this.release(tab));
                    })
                    .detach();
                }
                Ok(Reply::Done)
            }
            Ask::TakeStopped => {
                let stopped = self.guards.get_mut(&tab).and_then(|it| it.state.take(active));
                Ok(Reply::Stopped(stopped))
            }
            Ask::Follow(stopped) => {
                let page = self
                    .tabs
                    .get(&tab)
                    .and_then(|pages| pages.ids().find(|it| *it == stopped.page).or(active));
                let view = page.and_then(|it| self.views.get(&it)).and_then(|it| it.view.clone());
                match view {
                    Some(view) => {
                        // Not the person's load: what it does next is held as the step's was.
                        view.load_as_page(&stopped.address);
                        Ok(Reply::Done)
                    }
                    None => no_page(),
                }
            }
            Ask::Select(at) | Ask::Close(at)
                if self.tabs.get(&tab).is_none_or(|it| at >= it.list().len()) =>
            {
                Err(format!("No tab {at}: browser_tabs lists them."))
            }
            Ask::Select(at) => {
                if let Some(pages) = self.tabs.get_mut(&tab) {
                    pages.select(at);
                }
                self.hide_all();
                self.then_in(Some(tab), Then::Nothing, window, cx);
                Ok(Reply::Done)
            }
            Ask::Close(at) => {
                let id = self.tabs.get(&tab).and_then(|it| it.list().get(at)).map(|it| it.id);
                if let Some(gone) = id.and_then(|id| self.tabs.get_mut(&tab)?.close(id)) {
                    self.views.remove(&gone);
                    if let Some(guarding) = self.guards.get_mut(&tab) {
                        guarding.state.forget(gone);
                    }
                }
                self.then_in(Some(tab), Then::Nothing, window, cx);
                Ok(Reply::Done)
            }
            Ask::Back | Ask::Reload | Ask::Run(_) if view.is_none() => no_page(),
            Ask::Back => {
                view.iter().for_each(|it| it.back());
                Ok(Reply::Done)
            }
            Ask::Reload => {
                view.iter().for_each(|it| it.reload(false));
                Ok(Reply::Done)
            }
            Ask::Run(script) => {
                let (Some(view), Some(id)) = (view, active) else { return };
                let ran = view.call(&script, World::Agent);
                self.script_call(id, ran, answer, cx);
                return;
            }
            Ask::Evaluate(script) => {
                let (Some(view), Some(id)) = (view, active) else {
                    let _ = answer.send(no_page());
                    return;
                };
                let body = format!(
                    "const source = {};\n{}",
                    overterm_webview::quoted(&script),
                    overterm_browser::agent::EVALUATE
                );
                let ran = view.call(&body, World::Page);
                self.script_call(id, ran, answer, cx);
                return;
            }
            Ask::Mask(script) => {
                let (Some(view), Some(id)) = (view, active) else {
                    let _ = answer.send(no_page());
                    return;
                };
                let ran = view.call(&script, World::Mask);
                self.script_call(id, ran, answer, cx);
                return;
            }
            Ask::Picture => {
                let Some(view) = view else {
                    let _ = answer.send(no_page());
                    return;
                };
                let picture = view.snapshot();
                cx.background_executor()
                    .spawn(async move {
                        let reply = match picture.await {
                            Ok(Ok(png)) => Ok(Reply::Picture(png)),
                            Ok(Err(error)) => Err(format!("No screenshot: {error}")),
                            Err(_) => Err("The page went away.".to_owned()),
                        };
                        let _ = answer.send(reply);
                    })
                    .detach();
                return;
            }
            Ask::Cookies => {
                let Some(view) = view else {
                    let _ = answer.send(Ok(Reply::Cookies(Vec::new())));
                    return;
                };
                let cookies = view.cookies();
                cx.background_executor()
                    .spawn(async move {
                        let _ = answer.send(Ok(Reply::Cookies(cookies.await.unwrap_or_default())));
                    })
                    .detach();
                return;
            }
            Ask::Dialog => Ok(Reply::Dialog(view.and_then(|it| it.dialog()))),
            Ask::Console(only_errors, limit) => {
                let shown = active.and_then(|it| self.views.get(&it));
                Ok(Reply::Value(
                    shown.map(|it| it.console.text(only_errors, limit)).unwrap_or_default(),
                ))
            }
            Ask::Network(index) => {
                let pages = self.tabs.get(&tab);
                let page = match index {
                    Some(at) => pages.and_then(|it| it.list().get(at)),
                    None => pages.and_then(|it| it.active()),
                };
                let reading = page.and_then(|page| {
                    let shown = self.views.get(&page.id)?;
                    Some(NetworkReading {
                        log: shown.network.clone(),
                        available: shown.view.as_ref().is_some_and(|it| it.records_network()),
                        address: now_of(shown, page),
                    })
                });
                Ok(Reply::Network(reading))
            }
            Ask::AnswerDialog(accept, text) => {
                if view.is_some_and(|it| it.answer_dialog(accept, text.as_deref())) {
                    cx.notify();
                    Ok(Reply::Done)
                } else {
                    Err("No dialog is open on the page.".to_owned())
                }
            }
        };
        let _ = answer.send(reply);
    }

    /// An agent's call begins on `tab`'s browser; refused while the person
    /// holds it.
    fn begin(
        &mut self,
        tab: TabId,
        asker: String,
        cx: &mut Context<Self>,
    ) -> Result<Reply, String> {
        let drive = self.drives.entry(tab).or_default();
        if drive.taken_over {
            return Err(driving::TAKEN_OVER_REFUSAL.to_owned());
        }
        drive.calls += 1;
        drive.linger = None;
        let last_action = drive.state.as_ref().and_then(|it| it.last_action.clone());
        drive.state = Some(driving::State { asker, last_action, running: true });
        cx.notify();
        Ok(Reply::Done)
    }

    /// A call on `tab`'s browser ended, having done `action`: the band stays
    /// a moment after the last.
    fn end(&mut self, tab: TabId, action: &str, window: &mut Window, cx: &mut Context<Self>) {
        let drive = self.drives.entry(tab).or_default();
        drive.calls = drive.calls.saturating_sub(1);
        if let Some(state) = &mut drive.state
            && !action.is_empty()
        {
            state.last_action = Some(action.to_owned());
        }
        if drive.calls == 0 {
            drive.ending = None;
            if let Some(state) = &mut drive.state {
                state.running = false;
            }
            drive.linger = Some(cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(driving::LINGER).await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(drive) = this.drives.get_mut(&tab)
                        && drive.calls == 0
                    {
                        drive.state = None;
                        cx.notify();
                    }
                });
            }));
        }
        cx.notify();
    }

    /// The scripts agents wait on in `tab`'s pages end now with `why`.
    fn end_scripts(&mut self, tab: TabId, why: &str) {
        let ids: Vec<u64> = self.tabs.get(&tab).map(|it| it.ids().collect()).unwrap_or_default();
        for id in ids {
            for end in self.ends.remove(&id).unwrap_or_default() {
                let _ = end.send(why.to_owned());
            }
        }
    }

    /// Stop: the agent's calls in flight end now, saying the person stopped them.
    pub(crate) fn stop_agent(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.front else { return };
        let drive = self.drives.entry(tab).or_default();
        if drive.calls > 0 {
            drive.ending = Some(driving::STOPPED_BY_PERSON.to_owned());
        }
        drive.linger = None;
        drive.state = None;
        self.end_scripts(tab, driving::STOPPED_BY_PERSON);
        cx.notify();
    }

    /// Take Over: the calls in flight end, and the next ones are held until Give Back.
    pub(crate) fn take_over(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.front else { return };
        let drive = self.drives.entry(tab).or_default();
        if drive.taken_over {
            return;
        }
        drive.taken_over = true;
        if drive.calls > 0 {
            drive.ending = Some(driving::TAKEN_OVER_IN_FLIGHT.to_owned());
        }
        if let Some(state) = &mut drive.state {
            state.running = false;
        }
        self.end_scripts(tab, driving::TAKEN_OVER_IN_FLIGHT);
        cx.notify();
    }

    /// Give Back: the agent's calls run again.
    pub(crate) fn give_back(&mut self, cx: &mut Context<Self>) {
        let Some(drive) = self.front.and_then(|it| self.drives.get_mut(&it)) else { return };
        drive.taken_over = false;
        if drive.calls == 0 {
            drive.state = None;
        }
        cx.notify();
    }

    /// The band over the page while an agent drives it, or the person holds it.
    fn driving_band(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let drive = self.drives.get(&self.front?)?;
        if !driving::shows(drive.state.as_ref(), drive.taken_over) {
            return None;
        }
        let theme = &self.theme;
        let fallback =
            driving::State { asker: "The agent".to_owned(), last_action: None, running: false };
        let words = driving::words(drive.state.as_ref().unwrap_or(&fallback), drive.taken_over);
        let pill = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex_none()
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.border)
                .bg(theme.card)
                .text_color(theme.text)
                .child(label)
        };
        let hand = if drive.taken_over {
            pill("give back", "Give Back")
                .on_click(cx.listener(|this, _, _, cx| this.give_back(cx)))
        } else {
            pill("take over", "Take Over")
                .on_click(cx.listener(|this, _, _, cx| this.take_over(cx)))
        };
        let stop =
            pill("stop agent", "Stop").on_click(cx.listener(|this, _, _, cx| this.stop_agent(cx)));
        let band = div()
            .id("driving")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .px(px(10.0))
            .h(px(30.0))
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.orange_text.opacity(0.14))
            .text_size(px(11.5))
            .child(div().text_color(theme.orange_text).child("✦"))
            .child(div().flex_1().min_w_0().overflow_hidden().text_ellipsis().child(words))
            .child(hand)
            .when(!drive.taken_over, |it| it.child(stop));
        Some(band.into_any_element())
    }

    /// An agent's script on the page `id`, answered when it is done, or at
    /// once when the page opens a dialog (its script is paused on it).
    fn script_call(
        &mut self,
        id: u64,
        ran: oneshot::Receiver<overterm_webview::Answer>,
        answer: oneshot::Sender<Result<Reply, String>>,
        cx: &mut Context<Self>,
    ) {
        let (end, ended) = oneshot::channel();
        let ends = self.ends.entry(id).or_default();
        ends.retain(|it| !it.is_canceled());
        ends.push(end);
        cx.background_executor()
            .spawn(async move {
                let reply = match futures::future::select(ran, ended).await {
                    futures::future::Either::Left((Ok(Ok(value)), _)) => Ok(Reply::Value(value)),
                    futures::future::Either::Left((Ok(Err(error)), _)) => {
                        Err(format!("The page's script failed: {error}"))
                    }
                    futures::future::Either::Left((Err(_), _)) => {
                        Err("The page went away.".to_owned())
                    }
                    futures::future::Either::Right((why, _)) => {
                        Err(why.unwrap_or_else(|_| "The page went away.".to_owned()))
                    }
                };
                let _ = answer.send(reply);
            })
            .detach();
    }

    /// A page asks for a device: its site's decision, refused while an agent
    /// drives it, else the person asked (Swift's `mediaRequested`).
    fn requested(&mut self, id: u64, asked: overterm_webview::Permission, cx: &mut Context<Self>) {
        let driving = self
            .tab_of(id)
            .and_then(|tab| self.drives.get(&tab))
            .is_some_and(|it| it.state.is_some());
        let profile = self.profile_of(id);
        let decisions: Vec<(Kind, Decision)> = asked
            .kinds
            .iter()
            .map(|kind| (*kind, crate::permissions::decision(*kind, &asked.site, &profile, cx)))
            .collect();
        let view = self.views.get(&id).and_then(|it| it.view.clone());
        match permissions::outcome_of(&decisions, driving) {
            Granted::Grant => {
                let grant = self.may_grant(id, &asked);
                view.iter().for_each(|it| it.answer_permission(asked.id, grant));
            }
            Granted::Deny => view.iter().for_each(|it| it.answer_permission(asked.id, false)),
            Granted::RefusedForAgent => {
                view.iter().for_each(|it| it.answer_permission(asked.id, false));
                let words = permissions::agent_refusal(asked.kinds[0], &asked.site);
                if let Some(shown) = self.views.get_mut(&id) {
                    shown.console.log("warning", &words, false, now());
                }
            }
            Granted::Ask => self.asking.push((id, asked)),
        }
        cx.notify();
    }

    /// The profile a page is in.
    pub(crate) fn profile_of(&self, id: u64) -> String {
        let page = self
            .tab_of(id)
            .and_then(|tab| self.tabs.get(&tab))
            .and_then(|it| it.list().iter().find(|it| it.id == id));
        page.map_or_else(|| PROFILE.to_owned(), |it| it.profile.clone())
    }

    /// The person answers the page's request: kept for its site — a Don't
    /// Allow always, an Allow but for screen sharing, asked each time. The
    /// same request the page made again meanwhile gets the same answer.
    pub(crate) fn answer_permission(&mut self, grant: bool, cx: &mut Context<Self>) {
        let Some(id) = self.pages().and_then(|it| it.active()).map(|it| it.id) else { return };
        let Some(at) = self.asking.iter().position(|it| it.0 == id) else { return };
        let (_, asked) = self.asking.remove(at);
        let decision = if grant { Decision::Allow } else { Decision::Block };
        let profile = self.profile_of(id);
        for kind in &asked.kinds {
            if grant && !kind.keeps_allow() {
                continue;
            }
            crate::permissions::set(decision, *kind, &asked.site, &profile, cx);
        }
        let same = |it: &(u64, overterm_webview::Permission)| {
            it.0 == id && it.1.site == asked.site && it.1.kinds == asked.kinds
        };
        let mut answered = vec![asked.id];
        self.asking.retain(|it| {
            let is_same = same(it);
            if is_same {
                answered.push(it.1.id);
            }
            !is_same
        });
        let engine_grant = grant && self.may_grant(id, &asked);
        if let Some(view) = self.views.get(&id).and_then(|it| it.view.clone()) {
            for number in answered {
                view.answer_permission(number, engine_grant);
            }
        }
        cx.notify();
    }

    /// Over the page: a device it asks for, for the person to allow.
    fn permission_band(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let id = self.pages()?.active()?.id;
        let (_, asked) = self.asking.iter().find(|it| it.0 == id)?;
        let theme = &self.theme;
        let words = permissions::question(&asked.kinds, &asked.host);
        let pill = |label: &'static str| {
            div()
                .px(px(10.0))
                .py(px(3.0))
                .rounded(px(5.0))
                .border_1()
                .border_color(theme.border)
                .child(label)
        };
        let band = div()
            .id("permission")
            .flex_none()
            .flex()
            .items_center()
            .gap(px(6.0))
            .p(px(10.0))
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.tab)
            .text_size(px(12.0))
            .child(div().flex_1().child(words))
            .child(
                pill("Don't Allow")
                    .id("permission deny")
                    .on_click(cx.listener(|this, _, _, cx| this.answer_permission(false, cx))),
            )
            .child(
                pill("Allow")
                    .id("permission allow")
                    .on_click(cx.listener(|this, _, _, cx| this.answer_permission(true, cx))),
            );
        Some(band.into_any_element())
    }

    /// The question the page in sight waits on the person for.
    pub(crate) fn question(&self) -> Option<String> {
        let id = self.pages()?.active()?.id;
        let (_, asked) = self.asking.iter().find(|it| it.0 == id)?;
        Some(permissions::question(&asked.kinds, &asked.host))
    }

    /// The requests the person is asked about now.
    #[cfg(test)]
    pub(crate) fn asking(&self) -> usize {
        self.asking.len()
    }

    /// The person answers the dialog of the page in sight.
    fn answer_dialog(&mut self, accept: bool, cx: &mut Context<Self>) {
        let text = self.prompt.read(cx).text().to_owned();
        if let Some(view) = self.active_view(cx) {
            view.answer_dialog(accept, Some(&text));
        }
        cx.notify();
    }

    /// Over the page: the dialog it waits on, for the person to answer.
    fn dialog_band(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let dialog = self.active_view(cx)?.dialog()?;
        let theme = &self.theme;
        let who = if dialog.host.is_empty() {
            "The page says".to_owned()
        } else {
            format!("{} says", dialog.host)
        };
        let ok = div()
            .id("dialog ok")
            .px(px(10.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .bg(theme.accent)
            .text_color(theme.card)
            .child("OK")
            .on_click(cx.listener(|this, _, _, cx| this.answer_dialog(true, cx)));
        let cancel = div()
            .id("dialog cancel")
            .px(px(10.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(theme.border)
            .child("Cancel")
            .on_click(cx.listener(|this, _, _, cx| this.answer_dialog(false, cx)));
        let field = (dialog.kind == overterm_webview::DialogKind::Prompt).then(|| {
            div()
                .h(px(24.0))
                .px(px(6.0))
                .flex()
                .items_center()
                .rounded(px(5.0))
                .bg(theme.term)
                .border_1()
                .border_color(theme.border)
                .child(self.prompt.clone())
        });
        let band = div()
            .id("dialog")
            .flex_none()
            .flex()
            .flex_col()
            .gap(px(6.0))
            .p(px(10.0))
            .border_b_1()
            .border_color(theme.border)
            .bg(theme.tab)
            .text_size(px(12.0))
            .child(div().text_color(theme.text2).child(who))
            .child(div().child(dialog.message))
            .children(field)
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.0))
                    .when(dialog.kind != overterm_webview::DialogKind::Alert, |it| it.child(cancel))
                    .child(ok),
            );
        Some(band.into_any_element())
    }

    /// A page just made in `tab` with the number `id` starts as
    /// `browser.newPageAccess` says for where it came from; nothing where no
    /// page was made.
    fn mark_new(&mut self, tab: TabId, id: u64, origin: Origin, cx: &App) {
        let setting = (self.wishes)(cx).new_page;
        let profile = self.new_page_profile(cx);
        let Some(page) = self.tabs.get_mut(&tab).and_then(|it| it.get_mut(id)) else { return };
        page.profile = profile;
        let start = access::start(setting, origin);
        page.locked = start == Start::Locked;
        page.ask_first = start == Start::AskFirst;
    }

    /// The same for a page the person made in the tab in front: full size
    /// is its own place.
    fn mark_new_here(&mut self, id: u64, cx: &App) {
        let origin = if self.full { Origin::Full } else { Origin::Tab };
        if let Some(tab) = self.front {
            self.mark_new(tab, id, origin, cx);
        }
    }

    /// ✦ / 🔒: the page in sight locked from every agent, or its tab's again.
    pub(crate) fn toggle_lock(&mut self, cx: &mut Context<Self>) {
        let Some(page) = self.pages_mut().and_then(|pages| {
            let id = pages.active()?.id;
            pages.get_mut(id)
        }) else {
            return;
        };
        page.locked = !page.locked;
        page.ask_first = false;
        // A page locked under a call ends it: no agent reaches it from now.
        if page.locked
            && let Some(tab) = self.front
        {
            self.end_scripts(tab, access::KEPT_REFUSAL);
        }
        cx.notify();
    }

    /// The page an agent's step just made or loaded in `tab`: held while a
    /// call runs.
    fn agent_page(&mut self, tab: TabId) {
        let active = self.tabs.get(&tab).and_then(|it| it.active()).map(|it| it.id);
        if let Some(id) = active {
            self.guards.entry(tab).or_default().state.opened(id);
        }
    }

    /// The addresses of the pages that show, and which of them is in sight.
    #[cfg(test)]
    pub(crate) fn in_sight(&self) -> (Vec<String>, usize) {
        let pages = self.pages();
        let addresses = pages.map(|it| it.list().iter().map(|it| it.address.clone()).collect());
        (addresses.unwrap_or_default(), pages.map_or(0, Pages::active_index))
    }

    /// The page in sight's number.
    #[cfg(test)]
    pub(crate) fn active_page(&self) -> Option<u64> {
        self.pages().and_then(|it| it.active()).map(|it| it.id)
    }

    /// What the driving band of the tab in front says, if it shows.
    #[cfg(test)]
    pub(crate) fn band(&self) -> Option<String> {
        let drive = self.drives.get(&self.front?)?;
        if !driving::shows(drive.state.as_ref(), drive.taken_over) {
            return None;
        }
        let fallback = driving::State { asker: String::new(), last_action: None, running: false };
        Some(driving::words(drive.state.as_ref().unwrap_or(&fallback), drive.taken_over))
    }

    /// Which of `tab`'s pages its guard holds, in order.
    #[cfg(test)]
    pub(crate) fn held(&self, tab: TabId) -> Vec<bool> {
        let guarding = self.guards.get(&tab);
        let pages = self.tabs.get(&tab).map(|it| it.ids().collect::<Vec<_>>()).unwrap_or_default();
        pages.into_iter().map(|id| guarding.is_some_and(|it| it.state.holds(id))).collect()
    }

    /// What a page of `tab` tells, as its view would.
    #[cfg(test)]
    pub(crate) fn tell(
        &mut self,
        tab: TabId,
        at: usize,
        event: Event,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = self.tabs.get(&tab).and_then(|it| it.list().get(at)).map(|it| it.id);
        if let Some(id) = id {
            self.told(id, event, window, cx);
        }
    }

    pub(crate) fn address(&self) -> &Entity<Field> {
        &self.address
    }

    // The keys.

    pub(crate) fn new_page(&mut self, _: &NewPage, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_id();
        if let Some(pages) = self.pages_mut() {
            let then = pages.open(id, "");
            self.mark_new_here(id, cx);
            self.then(then, window, cx);
            self.open_location(&OpenLocation, window, cx);
        }
    }

    fn close_page(&mut self, _: &ClosePage, window: &mut Window, cx: &mut Context<Self>) {
        let Some(id) = self.pages().and_then(|it| it.active()).map(|it| it.id) else { return };
        self.close(id, window, cx);
    }

    fn close(&mut self, id: u64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(gone) = self.pages_mut().and_then(|it| it.close(id)) {
            self.views.remove(&gone);
            self.visited.remove(&gone);
            self.downloads_gone(gone);
            if let Some(guarding) = self.front.and_then(|it| self.guards.get_mut(&it)) {
                guarding.state.forget(gone);
            }
        }
        self.then(Then::Nothing, window, cx);
    }

    fn reopen_page(&mut self, _: &ReopenPage, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_id();
        if let Some(pages) = self.pages_mut() {
            let then = pages.reopen(id);
            self.mark_new_here(id, cx);
            self.then(then, window, cx);
        }
    }

    fn open_location(&mut self, _: &OpenLocation, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(view) = self.active_view(cx) {
            view.give_keyboard_back();
        }
        let field = self.address.read(cx).focus_handle(cx);
        window.focus(&field, cx);
        self.address.update(cx, |it, cx| it.select_all(cx));
    }

    fn reload(&mut self, _: &Reload, _: &mut Window, cx: &mut Context<Self>) {
        self.with_view(cx, |it| it.reload(false));
    }

    fn reload_from_origin(&mut self, _: &ReloadFromOrigin, _: &mut Window, cx: &mut Context<Self>) {
        self.with_view(cx, |it| it.reload(true));
    }

    fn back(&mut self, _: &Back, _: &mut Window, cx: &mut Context<Self>) {
        self.with_view(cx, WebView::back);
    }

    fn forward(&mut self, _: &Forward, _: &mut Window, cx: &mut Context<Self>) {
        self.with_view(cx, WebView::forward);
    }

    fn stop(&mut self, _: &Stop, _: &mut Window, cx: &mut Context<Self>) {
        self.with_view(cx, WebView::stop);
    }

    fn next_page(&mut self, _: &NextPage, window: &mut Window, cx: &mut Context<Self>) {
        self.step(1, window, cx);
    }

    fn previous_page(&mut self, _: &PreviousPage, window: &mut Window, cx: &mut Context<Self>) {
        self.step(-1, window, cx);
    }

    fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pages) = self.pages_mut() {
            pages.step(by);
        }
        self.hide_all();
        self.then(Then::Nothing, window, cx);
    }

    pub(crate) fn select_page(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.select(at, window, cx);
    }

    fn select(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(pages) = self.pages_mut() {
            pages.select(at);
        }
        self.hide_all();
        self.then(Then::Nothing, window, cx);
    }

    fn with_view(&self, cx: &App, does: impl FnOnce(&WebView)) {
        if let Some(view) = self.active_view(cx) {
            does(&view);
        }
    }

    fn close_column(&self, window: &mut Window, cx: &mut Context<Self>) {
        let workspace = self.workspace.clone();
        let full = self.full;
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| {
                if full {
                    it.show_panel(crate::BROWSER_PAGE.id, window, cx);
                } else {
                    it.close_aside(ABOUT.id, window, cx);
                }
            });
        });
    }

    // Drawing.

    fn toolbar(&self, state: &State, cx: &Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let size = px(24.0);
        let dim = |it: gpui::Stateful<gpui::Div>, on: bool| if on { it } else { it.opacity(0.35) };
        let back = button("back", Icon::BACK, size, "Back", theme)
            .on_click(cx.listener(|this, _, window, cx| this.back(&Back, window, cx)));
        let forward = button("forward", Icon::MORE, size, "Forward", theme)
            .on_click(cx.listener(|this, _, window, cx| this.forward(&Forward, window, cx)));
        let again = if state.is_loading {
            button("stop", Icon::CLOSE, size, "Stop", theme)
                .on_click(cx.listener(|this, _, window, cx| this.stop(&Stop, window, cx)))
        } else {
            button("reload", Icon::REFRESH, size, "Reload", theme)
                .on_click(cx.listener(|this, _, window, cx| this.reload(&Reload, window, cx)))
        };
        let address = div()
            .id("address")
            .flex_1()
            .min_w_0()
            .h(px(26.0))
            .px(px(8.0))
            .flex()
            .items_center()
            .rounded(px(6.0))
            .bg(theme.term)
            .border_1()
            .border_color(theme.border)
            .font(plain())
            .text_size(px(12.0))
            .child(self.address.clone());
        // ✦: the tab's agents see the page; 🔒: no agent does. A press switches it.
        let locked = self.pages().and_then(|it| it.active()).map(|it| it.locked);
        let access = locked.map(|locked| {
            div()
                .id("access")
                .debug_selector(|| "browser access".to_owned())
                .flex_none()
                .w(size)
                .h(size)
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(5.0))
                .hover(|it| it.bg(theme.row_hovered))
                .text_size(px(12.0))
                .text_color(if locked { theme.text2 } else { theme.orange_text })
                .child(if locked { "🔒" } else { "✦" })
                .on_click(cx.listener(|this, _, _, cx| this.toggle_lock(cx)))
        });
        let on_device =
            self.pages().and_then(|it| it.active()).is_some_and(|it| it.device.is_some());
        let device = button("device mode", Icon::PHONE, size, "Device Mode", theme)
            .when(on_device, |it| it.bg(theme.row_hovered))
            .on_click(cx.listener(|this, _, _, cx| this.toggle_device(cx)));
        let profile = self.profile_chip(cx);
        let history = button("history", Icon::BACK_IN_TIME, size, "History", theme)
            .when(self.shows_history(), |it| it.bg(theme.row_hovered))
            .on_click(cx.listener(|this, _, window, cx| this.toggle_history(window, cx)));
        let new = button("new page", Icon::PLUS, size, "New Page", theme)
            .on_click(cx.listener(|this, _, window, cx| this.new_page(&NewPage, window, cx)));
        let close = button("close the browser", Icon::CLOSE, size, "Close", theme)
            .on_click(cx.listener(|this, _, window, cx| this.close_column(window, cx)));
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .h(px(38.0))
            .border_b_1()
            .border_color(theme.border)
            .child(dim(back, state.can_go_back))
            .child(dim(forward, state.can_go_forward))
            .child(again)
            .child(address)
            .children(self.site_button(cx))
            .children(access)
            .children(profile)
            .children(self.shield_button(cx))
            .child(device)
            .child(history)
            .child(new)
            .child(close)
    }

    /// The chips of the pages, where there are two or more.
    fn chips(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let pages = self.pages()?;
        if pages.list().len() < 2 {
            return None;
        }
        let theme = &self.theme;
        let active = pages.active_index();
        let chips = pages.list().iter().enumerate().map(|(at, page)| {
            let id = page.id;
            let label = page.label();
            let label: SharedString =
                if page.locked { format!("🔒 {label}").into() } else { label.into() };
            let close = button(("close page", id), Icon::CLOSE, px(16.0), "Close Page", theme)
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.close(id, window, cx);
                }));
            div()
                .id(("page", id))
                .debug_selector(move || format!("browser page {at}"))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(4.0))
                .max_w(px(180.0))
                .h(px(24.0))
                .pl(px(8.0))
                .pr(px(2.0))
                .rounded(px(6.0))
                .when(at == active, |it| it.bg(theme.tab).border_1().border_color(theme.tab_edge))
                .hover(|it| it.bg(theme.row_hovered))
                .text_size(px(11.0))
                .text_color(if at == active { theme.text } else { theme.text2 })
                .child(div().min_w_0().flex_1().overflow_hidden().text_ellipsis().child(label))
                .child(close)
                .on_click(cx.listener(move |this, _, window, cx| this.select(at, window, cx)))
        });
        let row = div()
            .id("pages")
            .flex()
            .flex_none()
            .gap(px(4.0))
            .px(px(8.0))
            .py(px(4.0))
            .overflow_x_scroll()
            .border_b_1()
            .border_color(theme.border)
            .children(chips);
        Some(row.into_any_element())
    }

    /// Where the page lies: GPUI keeps the room, the view is laid over it.
    fn page(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let words = |it: &str| {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .px(px(24.0))
                .text_size(px(12.0))
                .text_color(theme.text2)
                .child(it.to_owned())
                .into_any_element()
        };
        let Some(page) = self.pages().and_then(|it| it.active()) else {
            return if WebView::is_supported() { self.start_view(cx) } else { words(ELSEWHERE) };
        };
        if page.address.is_empty() {
            return self.start_view(cx);
        }
        let view = self.views.get(&page.id).and_then(|it| it.view.clone());
        let Some(view) = view else {
            return words(if WebView::is_supported() {
                "The page couldn’t be made."
            } else {
                ELSEWHERE
            });
        };
        let _ = cx;
        let device = page.device.clone();
        let scale = self.device_scale.clone();
        let backdrop = self.theme.tab;
        canvas(
            move |bounds, _, _| match &device {
                Some(mode) => {
                    let (place, fitted) =
                        crate::device::device_place(mode, bounds, view.can_emulate().scale);
                    view.place(Some(place));
                    view.emulate(Some(crate::device::emulation(mode, fitted)));
                    scale.set(Some(fitted));
                }
                None => {
                    scale.set(None);
                    view.place(Some(Place {
                        x: f64::from(bounds.origin.x),
                        y: f64::from(bounds.origin.y),
                        width: f64::from(bounds.size.width),
                        height: f64::from(bounds.size.height),
                    }));
                }
            },
            |_, _, _, _| {},
        )
        .size_full()
        .bg(backdrop)
        .into_any_element()
    }

    /// A new page: what to type, and the tab's servers to open.
    fn start_view(&self, cx: &Context<Self>) -> AnyElement {
        let theme = &self.theme;
        let rows = self.listed.iter().enumerate().map(|(at, server)| {
            let url = server.url.clone();
            div()
                .id(("server", at))
                .debug_selector(move || format!("browser server {at}"))
                .flex()
                .items_center()
                .gap(px(8.0))
                .px(px(10.0))
                .h(px(28.0))
                .rounded(px(6.0))
                .hover(|it| it.bg(theme.row_hovered))
                .child(div().text_color(theme.text).child(server.name.clone()))
                .child(div().text_color(theme.text2).font(plain()).child(server.place.clone()))
                .on_click(cx.listener(move |this, _, window, cx| this.open_here(&url, window, cx)))
        });
        let servers = (!self.listed.is_empty()).then(|| {
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .w(px(320.0))
                .child(
                    div().text_size(px(11.0)).text_color(theme.text3).child("Servers in this tab"),
                )
                .children(rows)
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.0))
            .px(px(24.0))
            .text_size(px(12.0))
            .text_color(theme.text2)
            .child("Type an address, a port such as :5173, or what to search for.")
            .children(servers)
            .into_any_element()
    }

    /// An address opened in the page in sight.
    pub(crate) fn open_here(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        let id = self.next_id();
        let Some(pages) = self.pages_mut() else { return };
        let then = pages.load(id, address);
        self.mark_new_here(id, cx);
        self.then(then, window, cx);
        self.focus_page(window, cx);
    }

    /// The servers the new-page view lists now.
    #[cfg(test)]
    pub(crate) fn listed(&self) -> &[crate::Server] {
        &self.listed
    }

    /// Under the page: how far it loaded, or why it didn't.
    fn status(&self, shown: Option<&Shown>, cx: &Context<Self>) -> Option<AnyElement> {
        let theme = &self.theme;
        let shown = shown?;
        let open = self.drawer.is_some();
        let facts = facts_of(shown, &self.drives, self.front);
        let (words, color) = match (&shown.failed, shown.state.is_loading) {
            (Some(failed), _) => (failed.clone(), theme.orange_text),
            (None, true) => (
                format!("Loading… {}%", (shown.state.progress * 100.0).round() as i64),
                theme.text2,
            ),
            (None, false) => {
                // What its console, network log and agents have to say, in words.
                if !status_line::shows(Mode::Auto, &facts, open) {
                    return None;
                }
                let alarming = facts.errors > 0 || facts.failed > 0 || facts.actions_failed > 0;
                (status_line::text(&facts), if alarming { theme.orange_text } else { theme.text2 })
            }
        };
        // A press opens the drawer at what the line says first.
        let first = status_line::parts(&facts).first().map_or(Tab::Console, |it| it.tab);
        let line = div()
            .id("status")
            .flex_none()
            .h(px(22.0))
            .px(px(10.0))
            .flex()
            .items_center()
            .border_t_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .text_color(color)
            .overflow_hidden()
            .text_ellipsis()
            .hover(|it| it.bg(theme.row_hovered))
            .child(words)
            .on_click(cx.listener(move |this, _, window, cx| {
                let next = if this.drawer.is_some() { None } else { Some(first) };
                this.open_drawer(next, window, cx);
            }));
        Some(line.into_any_element())
    }

    /// The drawer under the page, at `tab`, or shut.
    pub(crate) fn open_drawer(
        &mut self,
        tab: Option<Tab>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drawer = tab;
        if tab == Some(Tab::Storage) {
            self.read_storage(window, cx);
        }
        cx.notify();
    }

    /// The page's stored keys and values, read for the person.
    fn read_storage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(view) = self.active_view(cx) else {
            self.storage = None;
            return;
        };
        let mut arguments = serde_json::Map::new();
        arguments.insert("values".into(), true.into());
        arguments.insert("limit".into(), overterm_browser::agent_data::STORAGE_KEYS.into());
        arguments.insert("valueLimit".into(), 2_000.into());
        let script = overterm_browser::agent::script(overterm_browser::agent::STORAGE, &arguments);
        let ran = view.call(&script, World::Agent);
        cx.spawn_in(window, async move |this, cx| {
            let read = match ran.await {
                Ok(Ok(raw)) => {
                    serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(&raw)
                        .map(|it| overterm_browser::agent::storages(&it))
                        .map_err(|it| it.to_string())
                }
                Ok(Err(error)) => Err(error),
                Err(_) => Err("The page went away.".to_owned()),
            };
            let _ = this.update(cx, |this, cx| {
                this.storage = Some(read);
                cx.notify();
            });
        })
        .detach();
    }

    /// The drawer's lines for `tab`, newest last.
    pub(crate) fn drawer_lines(&self, tab: Tab, cx: &App) -> Vec<(String, bool)> {
        let Some(shown) = self.active_shown(cx) else { return Vec::new() };
        match tab {
            Tab::Console => shown
                .console
                .entries()
                .iter()
                .map(|it| (format!("[{}] {}", it.level, it.message), it.level == "error"))
                .collect(),
            Tab::Network => {
                let available = shown.view.as_ref().is_some_and(|it| it.records_network());
                if !available {
                    return vec![(overterm_browser::network::UNAVAILABLE.to_owned(), false)];
                }
                shown
                    .network
                    .requests()
                    .iter()
                    .map(|it| {
                        let line = format!(
                            "#{} {} {} {} {} {}",
                            it.id,
                            it.method,
                            overterm_browser::network::status(it),
                            it.kind.name(),
                            overterm_browser::network::duration(it),
                            it.url
                        );
                        (line, it.is_failed())
                    })
                    .collect()
            }
            Tab::Storage => match &self.storage {
                None => vec![("Reading…".to_owned(), false)],
                Some(Err(error)) => vec![(format!("Couldn't be read: {error}"), true)],
                Some(Ok(storages)) => storages
                    .iter()
                    .flat_map(|storage| {
                        let head = match &storage.error {
                            Some(error) => (
                                format!("{}: couldn't be read ({error})", storage.kind.name()),
                                true,
                            ),
                            None => {
                                (format!("{} — {} keys", storage.kind.name(), storage.count), false)
                            }
                        };
                        let items = storage.items.iter().map(|it| {
                            (
                                format!("  {} = {}", it.key, it.value.clone().unwrap_or_default()),
                                false,
                            )
                        });
                        std::iter::once(head).chain(items).collect::<Vec<_>>()
                    })
                    .collect(),
            },
            Tab::Agent => {
                let lines = shown.actions.lines(clock);
                let failed =
                    |line: &String| line.contains("— failed") || line.contains("— refused");
                lines
                    .into_iter()
                    .map(|it| {
                        let bad = failed(&it);
                        (it, bad)
                    })
                    .collect()
            }
        }
    }

    /// Under the page: its console, network log, storage and what agents did.
    fn drawer_view(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let tab = self.drawer?;
        let theme = &self.theme;
        let tabs = status_line::tabs(true).into_iter().map(|it| {
            let on = it == tab;
            div()
                .id(SharedString::from(format!("drawer {}", it.name())))
                .px(px(8.0))
                .py(px(2.0))
                .rounded(px(5.0))
                .when(on, |it| it.bg(theme.tab).border_1().border_color(theme.tab_edge))
                .text_color(if on { theme.text } else { theme.text2 })
                .child(it.title())
                .on_click(
                    cx.listener(move |this, _, window, cx| this.open_drawer(Some(it), window, cx)),
                )
        });
        let clear = (tab != Tab::Storage).then(|| {
            div().id("drawer clear").px(px(6.0)).text_color(theme.text2).child("Clear").on_click(
                cx.listener(move |this, _, _, cx| {
                    if let Some(id) = this.pages().and_then(|it| it.active()).map(|it| it.id)
                        && let Some(shown) = this.views.get_mut(&id)
                    {
                        match tab {
                            Tab::Console => shown.console.clear(),
                            Tab::Network => shown.network.clear(),
                            Tab::Agent => shown.actions.clear(),
                            Tab::Storage => {}
                        }
                    }
                    cx.notify();
                }),
            )
        });
        let close = button("close the drawer", Icon::CLOSE, px(18.0), "Close", theme)
            .on_click(cx.listener(|this, _, window, cx| this.open_drawer(None, window, cx)));
        let head = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.0))
            .px(px(8.0))
            .h(px(28.0))
            .border_b_1()
            .border_color(theme.border)
            .children(tabs)
            .child(div().flex_1())
            .children(clear)
            .child(close);
        let lines = self.drawer_lines(tab, cx);
        let empty = lines.is_empty();
        let rows = lines.into_iter().map(|(line, bad)| {
            div()
                .px(px(8.0))
                .text_color(if bad { theme.orange_text } else { theme.text })
                .child(line)
        });
        let body = div()
            .id("drawer lines")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .font(plain())
            .text_size(px(11.0))
            .py(px(4.0))
            .when(empty, |it| {
                it.child(div().px(px(8.0)).text_color(theme.text3).child("Nothing yet."))
            })
            .children(rows);
        let drawer = div()
            .id("drawer")
            .flex_none()
            .h(px(200.0))
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(theme.border)
            .bg(theme.card)
            .text_size(px(11.0))
            .child(head)
            .child(body);
        Some(drawer.into_any_element())
    }
}

/// A row's time, on this Mac's clock.
fn clock(at: f64) -> String {
    let time = jiff::Timestamp::from_microsecond((at * 1_000_000.0) as i64).unwrap_or_default();
    time.to_zoned_datetime(jiff::tz::TimeZone::system()).strftime("%H:%M:%S").to_string()
}

/// What a page's console, network log and agents have to say.
fn facts_of(shown: &Shown, drives: &HashMap<TabId, Drive>, front: Option<TabId>) -> Facts {
    let _ = (drives, front);
    let rows = shown.actions.rows();
    let refused = rows
        .iter()
        .filter(|it| matches!(it.outcome, overterm_browser::actions::Outcome::Refused(_)))
        .count();
    let failed = rows
        .iter()
        .filter(|it| matches!(it.outcome, overterm_browser::actions::Outcome::Failed(_)))
        .count();
    let entries = shown.console.entries();
    let count = |level: &str| entries.iter().filter(|it| it.level == level).count();
    Facts {
        errors: count("error"),
        warnings: count("warn"),
        logged: entries.len(),
        requests: shown.network.requests().len(),
        failed: shown.network.failed_count(),
        network_available: shown.view.as_ref().is_some_and(|it| it.records_network()),
        actions: rows.len(),
        refused,
        actions_failed: failed,
        ..Facts::default()
    }
}

impl Render for Column {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.settle_front(window, cx);
        self.make_views(window, cx);
        // Only the page in sight is laid; it is placed while its room is.
        let active = self.pages().and_then(|it| it.active()).map(|it| it.id);
        for (id, shown) in &self.views {
            if Some(*id) != active
                && let Some(view) = &shown.view
            {
                view.place(None);
            }
        }
        let shown = active.and_then(|it| self.views.get(&it));
        let state = shown.map(|it| it.state.clone()).unwrap_or_default();
        let status = self.status(shown, cx);
        let drawer = self.drawer_view(cx);
        // History in the page's place: the page is put away while it shows.
        let page = match self.history_page(cx) {
            Some(history) => {
                if let Some(view) = shown.and_then(|it| it.view.as_ref()) {
                    view.place(None);
                }
                history
            }
            None => self.page(cx),
        };
        let theme = &self.theme;
        div()
            .id("browser")
            .key_context(BROWSER)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::new_page))
            .on_action(cx.listener(Self::close_page))
            .on_action(cx.listener(Self::reopen_page))
            .on_action(cx.listener(Self::open_location))
            .on_action(cx.listener(Self::reload))
            .on_action(cx.listener(Self::reload_from_origin))
            .on_action(cx.listener(Self::back))
            .on_action(cx.listener(Self::forward))
            .on_action(cx.listener(Self::stop))
            .on_action(cx.listener(Self::next_page))
            .on_action(cx.listener(Self::previous_page))
            .on_action(cx.listener(|this, _: &crate::keys::History, window, cx| {
                this.toggle_history(window, cx);
            }))
            .on_action(
                cx.listener(|this, _: &crate::keys::DeviceMode, _, cx| this.toggle_device(cx)),
            )
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.card)
            .text_color(theme.text)
            .child(self.toolbar(&state, cx))
            .children(self.profile_strip(cx))
            .children(self.site_strip(cx))
            .children(self.chips(cx))
            .children(self.device_bar(cx))
            .children(self.driving_band(cx))
            .children(self.dialog_band(cx))
            .children(self.permission_band(cx))
            .children(self.download_band(cx))
            .child(div().flex_1().min_h_0().child(page))
            .children(self.download_bar(cx))
            .children(drawer)
            .children(status)
    }
}
