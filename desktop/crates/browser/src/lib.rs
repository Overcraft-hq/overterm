//! The browser at the right of the window (Swift's `BrowserViewController`
//! and `BrowserWorkspace`): each terminal tab has its own pages, and those of
//! the tab in front show. Over the page its address with Back, Forward and
//! Reload, its chips where it has company, under it how far it loaded or why
//! it didn't.
//!
//! The page itself is `overterm-webview`'s, laid over the room this keeps
//! for it. Where a system has no engine in a window yet, the column says so
//! and an address typed opens in the person's browser.
//!
//! The rules — what typed text means, where a link from outside goes — are
//! `overterm-browser`'s; the keys are the settings' registry's
//! ([`bind_keys`]).

mod agents;
mod column;
mod described;
mod device;
mod downloads;
mod history;
mod keys;
mod pages;
mod permissions;
mod shields;
mod site;
#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Global, WeakEntity, Window,
    WindowHandle,
};
pub use overterm_browser::access::NewPage;
pub use overterm_browser::links::SearchEngine;
use overterm_layout::TabId;
pub use overterm_webview::Store;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

pub use crate::agents::{
    AgentWishes, Ask, Asked, Browse, GIVEN, PageNow, Reply, feature, feature_over,
};
use crate::column::Column;
pub use crate::device::Profiles;
pub use crate::downloads::Files;
pub use crate::history::History;
pub use crate::keys::bind_keys;
pub use crate::permissions::SitePermissions;

/// The chrome's colours, as the browser was last given them: Settings'
/// Site Permissions draws in them.
pub(crate) struct Theme(pub ChromeTheme);

impl Global for Theme {}
pub use overterm_browser::device::Choice as UserAgentChoice;
pub use overterm_browser::profiles::{Profile, list as profiles};

pub static BROWSER: About = About {
    id: "browser",
    name: "Browser",
    icon: Icon::GLOBE,
    key: Some(("cmd-shift-b", "ctrl-shift-x shift-b")),
    stands: Stands::Right,
    commands: &[],
};

/// The same browser, full size over the tabs (⌥⌘L): the column lent, never
/// a second browser.
pub static BROWSER_PAGE: About = About {
    id: "browser-page",
    name: "Browser Full Size",
    icon: Icon::GLOBE,
    key: Some(("alt-cmd-l", "ctrl-shift-x l")),
    stands: Stands::Over,
    commands: &[],
};

/// One of a tab's servers, as the new-page view lists it (Swift's
/// `BrowserServers`): what runs it, where, and its address.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Server {
    pub name: String,
    /// `:5173` on this machine, else the endpoint.
    pub place: String,
    pub port: u16,
    pub url: String,
}

/// A notification a page posts, shown by the app's notifier: whether its
/// page is in sight now.
pub type Notices = Rc<dyn Fn(&overterm_browser::permissions::PageNotice, bool, &mut App)>;

/// What pages reach outside the app, as the app's platform allows.
#[derive(Clone, Default)]
pub struct System {
    /// The app's notifier; none records them instead (a test, an isolated
    /// run: nothing is shown).
    pub notices: Option<Notices>,
    /// `Platform::shares_location`: a page the person allowed gets the
    /// computer's location from its engine. Never in a test or an isolated run.
    pub shares_location: bool,
}

/// A setting written by the column itself, as the person's own edit.
pub type Writes = Rc<dyn Fn(&'static str, serde_json::Value, &mut App)>;

/// A tab's servers, read while the new-page view shows; `None` when it no
/// longer does, so nothing is read for it.
pub type Servers = Rc<dyn Fn(Option<TabId>, &mut App) -> Vec<Server>>;

/// What the person set, read when it is used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Wishes {
    /// What the address searches with when it isn't an address.
    pub engine: SearchEngine,
    /// `browser.newPageAccess`: what a new page starts as.
    pub new_page: NewPage,
    /// `browser.history`: visits are recorded.
    pub history: bool,
    /// `browser.historyDays`: visits older go, at the next start.
    pub history_days: i64,
    /// `browser.downloadsAsk`: each download's place is asked.
    pub downloads_ask: bool,
    /// `browser.userAgent` and `browser.userAgentCustom`: what a new page
    /// says it is when nothing else says.
    pub user_agent: UserAgentChoice,
    pub user_agent_custom: String,
    /// `browser.shields`, `browser.shieldsOff`: the lists, and the sites they
    /// are off for; `browser.agentHosts`, never shielded.
    pub shields: bool,
    pub shields_off: Vec<String>,
    pub agent_hosts: Vec<String>,
}

impl Default for Wishes {
    fn default() -> Self {
        Self {
            engine: SearchEngine::default(),
            new_page: NewPage::default(),
            history: true,
            history_days: 90,
            downloads_ask: false,
            user_agent: UserAgentChoice::default(),
            user_agent_custom: String::new(),
            shields: false,
            shields_off: Vec::new(),
            agent_hosts: Vec::new(),
        }
    }
}

/// Whether this system lays a page in the window: agents get the browser
/// only there.
pub const fn can_lay_pages() -> bool {
    overterm_webview::WebView::is_supported()
}

/// Every window's column, for the agents' questions.
#[derive(Default)]
struct Columns(Vec<WeakEntity<Column>>);

impl Global for Columns {}

/// An agent's question about the pages of `tab` in `window`. Where the tab is
/// in front, a page it opens brings the browser beside the terminal, the
/// keyboard left where it is.
pub fn serve(asked: Asked, window: WindowHandle<Workspace>, tab: TabId, cx: &mut App) {
    let Asked { ask, answer, .. } = asked;
    let columns = cx.try_global::<Columns>().map(|it| it.0.clone()).unwrap_or_default();
    let _ = window.update(cx, move |workspace, window, cx| {
        let me = cx.entity_id();
        let mine = |it: &Entity<Column>, cx: &App| it.read(cx).workspace.entity_id() == me;
        let column = columns.iter().filter_map(WeakEntity::upgrade).find(|it| mine(it, cx));
        let Some(column) = column else {
            let _ = answer.send(Err("This window has no browser.".to_owned()));
            return;
        };
        let opens = matches!(ask, Ask::Load(_) | Ask::Open(_));
        if opens && workspace.tabs().selected_id() == Some(tab) {
            workspace.show_aside(BROWSER.id, window, cx);
        }
        column.update(cx, |it, cx| it.agent(tab, ask, answer, window, cx));
    });
}

/// Opens an address among the pages of the tab in front of `window`, beside whatever is
/// shown there. For a system that [can](can_lay_pages).
pub fn open(address: String, window: &mut Window, cx: &mut App) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        workspace.update(cx, |it, cx| it.show_aside(BROWSER.id, window, cx));
        let columns = cx.try_global::<Columns>().map(|it| it.0.clone()).unwrap_or_default();
        let is_its =
            |it: &Entity<Column>| it.read(cx).workspace.entity_id() == workspace.entity_id();
        let column = columns.iter().filter_map(WeakEntity::upgrade).find(is_its);
        if let Some(column) = column {
            column.update(cx, |it, cx| it.open(&address, window, cx));
        }
    });
}

/// Where the pages of `tab` in the window `workspace` are, in their order — each as its
/// view last said, else as it was sent; new pages left out. What a checkout's working
/// set keeps of the browser.
pub fn addresses(workspace: gpui::EntityId, tab: TabId, cx: &App) -> Vec<String> {
    let columns = cx.try_global::<Columns>().map(|it| it.0.clone()).unwrap_or_default();
    let column = columns
        .iter()
        .filter_map(WeakEntity::upgrade)
        .find(|it| it.read(cx).workspace.entity_id() == workspace);
    column.map(|it| it.read(cx).addresses(tab)).unwrap_or_default()
}

/// The column as a window has it.
pub struct BrowserPanel(Entity<Column>);

impl BrowserPanel {
    /// `store` is where its pages keep what they keep: in memory for an
    /// isolated run, never the person's there.
    pub fn new(
        wishes: impl Fn(&App) -> Wishes + 'static,
        store: Store,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let workspace = cx.weak_entity();
        let wishes: Rc<dyn Fn(&App) -> Wishes> = Rc::new(wishes);
        let column = cx.new(|cx| Column::new(workspace, wishes, store, window, cx));
        Self::keep(&column, cx);
        Self(column)
    }

    /// The same, its new-page view listing each tab's servers from `servers`.
    pub fn with_servers(self, servers: Servers, cx: &mut App) -> Self {
        self.0.update(cx, |it, _| it.servers = Some(servers));
        self
    }

    /// The same, its history and downloads where `files` says: one history for
    /// the app, opened at the first window's.
    pub fn with_files(self, files: Files, cx: &mut App) -> Self {
        let wishes = self.0.read(cx).wishes.clone();
        let days = wishes(cx).history_days;
        let history = History::shared(files.history.clone(), days, cx);
        permissions::open(files.permissions.clone(), cx);
        self.0.update(cx, |it, _| {
            it.history = Some(history);
            it.files = Some(files);
        });
        self
    }

    /// The same, writing a setting the column changes itself (a site's
    /// Shields) through `writes`.
    pub fn with_writes(self, writes: Writes, cx: &mut App) -> Self {
        self.0.update(cx, |it, _| it.writes = Some(writes));
        self
    }

    /// The same, its pages' notifications and location reaching what `system` says.
    pub fn with_system(self, system: System, cx: &mut App) -> Self {
        self.0.update(cx, |it, _| it.system = system);
        self
    }

    /// The same, its pages each in one of `profiles`: a store of its own.
    pub fn with_profiles(self, profiles: Profiles, cx: &mut App) -> Self {
        self.0.update(cx, |it, _| it.profiles = Some(profiles));
        self
    }

    /// Settings ▸ Browser's Site Permissions, for the settings page.
    pub fn site_permissions(&self, cx: &mut App) -> AnyView {
        let profiles = self.0.read(cx).profiles.clone();
        SitePermissions::view(profiles, cx)
    }

    fn keep(column: &Entity<Column>, cx: &mut Context<Workspace>) {
        let all = &mut cx.default_global::<Columns>().0;
        all.retain(|it| it.upgrade().is_some());
        all.push(column.downgrade());
    }

    /// The same column, full size over the tabs.
    pub fn page(&self) -> BrowserPage {
        BrowserPage(self.0.clone())
    }

    /// Opens an address among the pages of the tab in front, where
    /// `BrowserLinks` puts a link from outside the browser.
    pub fn open(&self, address: &str, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.open(address, window, cx));
    }
}

impl Panel for BrowserPanel {
    fn about(&self) -> &'static About {
        &BROWSER
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown_in(false, shown, window, cx));
    }

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn nodes(&self, cx: &App) -> Vec<overterm_window::Node> {
        self.0.read(cx).nodes(cx)
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        self.0.update(cx, |it, cx| it.press(id, window, cx))
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        cx.set_global(Theme(*theme));
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            it.color(cx);
        });
    }
}

/// The column as the page over the tabs has it: the same one.
pub struct BrowserPage(Entity<Column>);

impl Panel for BrowserPage {
    fn about(&self) -> &'static About {
        &BROWSER_PAGE
    }

    fn nodes(&self, cx: &App) -> Vec<overterm_window::Node> {
        self.0.read(cx).nodes(cx)
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        self.0.update(cx, |it, cx| it.press(id, window, cx))
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown_in(true, shown, window, cx));
    }

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| {
            it.theme = *theme;
            it.color(cx);
        });
    }
}
