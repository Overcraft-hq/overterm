//! A window: its tabs, what is in their panes, and which of it is in front.
//! The rules are [`Tabs`]'; here they are put to work.

use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use futures::future::{Either, select};
use ghostty_config::{Action, CloseTab};
use ghostty_vt::{CommandMark, CommandStep, Event as Said, Progress, StatusState};
use gpui::{
    AnyElement, App, ClipboardItem, Context, DismissEvent, Entity, FocusHandle, Focusable,
    IntoElement, KeyDownEvent, Pixels, Point, Render, Subscription, Task, Window, WindowId, div,
    prelude::*,
};
use overterm_agents::attention::Attention;
use overterm_agents::card::Agent;
use overterm_field::{Field, FieldColors, FieldEvent, here};
use overterm_layout::{
    Aside, Event, GroupId, History, Opening, PaneId, Place, Placement, Recent, Sidebar, Tab, TabId,
    Tabs, Tile, WindowPlace,
};
use overterm_platform::is_this_machine;
use overterm_terminal::{Folders, PaneEvent, TerminalPane, TerminalSettings};

use crate::asking::{Asked, Question};
use crate::bars::Broadcast;
use crate::card::{GAP, card, keeps_keyboard};
use crate::checkout::{Checkout, Follows};
use crate::corner::Shown;
use crate::dropping::Dropping;
use crate::files::{Unsaved, note_unsaved};
use crate::groups::Under;
use crate::info::Info;
use crate::keys::{self, AskPanel, CONTEXT, ShowPanel};
use crate::laid::Over;
use crate::menu::{Entry, Menu};
use crate::pane::{Content, Host, Item, Pane, Running, SETTLED};
use crate::panel::{Front, Panel};
use crate::peek::Peeking;
use crate::session::Closed;
use crate::sheet::Sheet;
use crate::sidebar::Edge;
use crate::splits::{Area, Held};
use crate::strip::{Places, Strip};
use crate::switcher::Switcher;
use crate::theme::ChromeTheme;
use crate::title_bar;

/// What a name is typed over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Named {
    Tab(TabId),
    Group(GroupId),
    Pane(PaneId),
}

impl From<TabId> for Named {
    fn from(id: TabId) -> Self {
        Self::Tab(id)
    }
}

impl From<GroupId> for Named {
    fn from(id: GroupId) -> Self {
        Self::Group(id)
    }
}

impl From<PaneId> for Named {
    fn from(id: PaneId) -> Self {
        Self::Pane(id)
    }
}

/// A name being typed over one's own.
pub(crate) struct Renaming {
    pub what: Named,
    pub field: Entity<Field>,
    _listening: [Subscription; 2],
}

pub struct Workspace {
    /// The window's own: there is no other for as long as it lives.
    pub(crate) id: WindowId,
    pub(crate) host: Rc<dyn Host>,
    pub(crate) home: Option<PathBuf>,
    pub(crate) settings: TerminalSettings,
    pub(crate) theme: ChromeTheme,
    pub(crate) tabs: Tabs,
    pub(crate) panes: HashMap<PaneId, Pane>,
    /// Those that ended, to be opened again.
    pub(crate) recent: Recent<Closed>,
    history: History,
    /// The selected tab as the window last showed it, and the pane of it that
    /// had the keyboard.
    front: Option<Place>,
    pub(crate) panels: Vec<Rc<dyn Panel>>,
    pub(crate) sidebar: Sidebar,
    /// The page over what the tabs show.
    pub(crate) page: Option<&'static str>,
    /// What each tab has to tell the person, by all who say something of it.
    pub(crate) attention: HashMap<TabId, Attention>,
    /// While agents that give no sign are looked at.
    pub(crate) watching: Option<Task<()>>,
    /// What each panel on screen was last told is in front.
    pub(crate) told: HashMap<&'static str, Front>,
    /// What stands at the right.
    pub(crate) aside: Aside,
    /// While the sidebar's edge is held, or that of what is at the right.
    pub(crate) resizing: Option<Edge>,
    /// Where the panes of the tab in front are drawn.
    pub(crate) area: Area,
    /// The line between two of them that is held.
    pub(crate) held: Option<Held>,
    pub(crate) strip: Entity<Strip>,
    /// Where it drew the tabs.
    pub(crate) places: Places,
    /// What was last heard of each tab; none in a tab that is in no checkout.
    pub(crate) checkouts: HashMap<TabId, Option<Checkout>>,
    pub(crate) followed: Follows,
    menu: Option<(Entity<Menu>, Subscription)>,
    pub(crate) renaming: Option<Renaming>,
    /// What stands under an island's chip.
    pub(crate) under: Option<Under>,
    /// One line for every tab of an island, while it is typed.
    pub(crate) broadcast: Option<Broadcast>,
    pub(crate) switcher: Option<(Entity<Switcher>, Subscription)>,
    pub(crate) over: Option<Over>,
    /// The first of two keys was pressed, and the second is being thought of.
    leading: Option<Task<()>>,
    pub(crate) is_leading: bool,
    /// A question about closing stands: a second one isn't asked over it.
    pub(crate) asking: bool,
    /// While closed tabs run on.
    pub(crate) grace: Option<Task<()>>,
    /// A tab is dragged over a pane.
    pub(crate) dropping: Option<Dropping>,
    /// Every tab at once, in the place of the one in front.
    pub(crate) peek: Option<Peeking>,
    /// What is told of a tab, under it.
    pub(crate) info: Option<Info>,
    /// What is said in the corner.
    pub(crate) corner: Option<Shown>,
    /// What is asked there, until somebody answers.
    pub(crate) asked: Option<Asked>,
    /// What is asked over all of it.
    pub(crate) confirming: Option<crate::confirming::Stands>,
    /// What is filled in over all of it.
    pub(crate) sheet: Option<Sheet>,
    /// Where all below the strip was drawn.
    pub(crate) body: Area,
    /// Where the system last had the window.
    pub(crate) place: Option<WindowPlace>,
    /// Of an isolated run: the person's is not touched.
    pub(crate) clipboard: Option<Option<String>>,
    /// The keyboard's when nothing in the window has it, so that its keys work.
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl Focusable for Workspace {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// A place you were at, or what is left of it.
fn still_there(tabs: &Tabs, place: Place) -> Option<Place> {
    let tab = tabs.get(place.tab)?;
    let pane = if tab.panes.contains(place.pane) { place.pane } else { tab.focused };
    Some(Place { pane, ..place })
}

/// Whether the window does what a key of Ghostty's asks, itself or through its
/// host. What a pane does isn't among it.
pub fn performs(action: &Action) -> bool {
    matches!(
        action,
        Action::NewTab
            | Action::PreviousTab
            | Action::NextTab
            | Action::LastTab
            | Action::GotoTab(_)
            | Action::MoveTab(_)
            | Action::NewSplit(_)
            | Action::GotoSplit(_)
            | Action::ResizeSplit(_)
            | Action::EqualizeSplits
            | Action::ToggleSplitZoom
            | Action::PromptTabTitle
            | Action::SetTabTitle(_)
            | Action::CloseSurface
            | Action::CloseTab(_)
            | Action::CloseWindow
            | Action::NewWindow
            | Action::ToggleFullscreen
            | Action::ToggleMaximize
            | Action::Quit
            | Action::ReloadConfig
            | Action::ToggleCommandPalette
            | Action::OpenConfig(_)
    )
}

/// How long it is looked for an agent's program, before its tab is opened anyhow.
const LOOKS: Duration = Duration::from_millis(300);

impl Workspace {
    /// A window with nothing in it yet; `isolated` keeps it from the person's
    /// clipboard.
    pub fn new(
        host: Rc<dyn Host>,
        settings: TerminalSettings,
        isolated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let this = cx.entity();
        let places = Places::default();
        let strip = cx.new(|cx| Strip::new(&this, places.clone(), window, cx));
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        window.on_window_should_close(cx, |window, cx| {
            let Some(this) = window.root::<Self>().flatten() else { return true };
            this.update(cx, |this, cx| this.close_window(window, cx));
            false
        });
        let subscriptions = vec![
            // You look at the tab in front again.
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    this.see(cx);
                }
            }),
            // What had the keyboard is gone from the window.
            cx.on_focus_lost(window, |this, window, cx| this.focus_front(window, cx)),
            cx.observe_pending_input(window, Self::lead),
            cx.observe_window_bounds(window, Self::window_moved),
            // Whether all can be saved is another window's word too.
            cx.observe_global::<Unsaved>(|_, cx| cx.notify()),
            cx.on_release(|this, cx| note_unsaved(this.id, false, cx)),
        ];
        let panels = host.panels(window, cx);
        let mut this = Self {
            id: window.window_handle().window_id(),
            home: host.home(),
            sidebar: host.sidebar(cx),
            page: None,
            attention: HashMap::new(),
            watching: None,
            told: HashMap::new(),
            aside: host.aside(cx),
            resizing: None,
            area: Area::default(),
            held: None,
            panels,
            host,
            theme: ChromeTheme::of_terminal(&settings),
            settings,
            tabs: Tabs::new(),
            panes: HashMap::new(),
            recent: Recent::default(),
            history: History::default(),
            front: None,
            strip,
            places,
            checkouts: HashMap::new(),
            followed: Follows::new(),
            menu: None,
            renaming: None,
            under: None,
            broadcast: None,
            switcher: None,
            over: None,
            confirming: None,
            leading: None,
            is_leading: false,
            asking: false,
            grace: None,
            dropping: None,
            peek: None,
            info: None,
            corner: None,
            asked: None,
            sheet: None,
            body: Area::default(),
            place: None,
            clipboard: isolated.then_some(None),
            focus,
            _subscriptions: subscriptions,
        };
        for panel in &this.panels {
            panel.apply(&this.theme, cx);
        }
        this.tell_panels(window, cx);
        this.look_at_place(window, cx);
        this
    }

    /// The person's configuration is another.
    pub fn apply(
        &mut self,
        settings: &TerminalSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for pane in self.panes.values() {
            match &pane.content {
                Content::Terminal(pane) => {
                    pane.update(cx, |pane, cx| pane.apply(settings.clone(), window, cx));
                }
                Content::Item(item) => item.apply(settings, window, cx),
                Content::Failure(_) => {}
            }
        }
        self.settings = settings.clone();
        self.theme = ChromeTheme::of_terminal(settings);
        for panel in &self.panels {
            panel.apply(&self.theme, cx);
        }
        if let Some(it) = &self.confirming {
            it.view.update(cx, |it, cx| it.apply(&self.theme, cx));
        }
        cx.notify();
    }

    // What there is.

    pub fn tabs(&self) -> &Tabs {
        &self.tabs
    }

    pub fn theme(&self) -> &ChromeTheme {
        &self.theme
    }

    /// What isn't a terminal in the window's panes, the closing tabs' too.
    pub fn items(&self) -> impl Iterator<Item = (PaneId, &Rc<dyn Item>)> {
        self.panes.iter().filter_map(|(id, pane)| Some((*id, pane.item()?)))
    }

    /// The folder of the tab in front: where another window begins.
    pub fn directory(&self) -> Option<&Path> {
        self.tabs.selected()?.directory.as_deref()
    }

    pub fn link_to_front(&self) -> Option<String> {
        let tab = self.tabs.selected()?;
        self.host.link_to(tab.id, tab.title())
    }

    /// The pane with the keyboard, or that gets it back: the selected tab's.
    pub fn front(&self) -> Option<PaneId> {
        self.tabs.selected().map(|it| it.focused)
    }

    /// What it is, when that isn't a terminal.
    pub fn front_item(&self) -> Option<&Rc<dyn Item>> {
        self.panes.get(&self.front()?)?.item()
    }

    /// Whether what the pane in front printed is to be put nowhere ([`Pane::has_secrets`]).
    pub fn front_has_secrets(&self) -> bool {
        self.front().and_then(|it| self.panes.get(&it)).is_some_and(Pane::has_secrets)
    }

    pub fn front_terminal(&self) -> Option<&Entity<TerminalPane>> {
        self.panes.get(&self.front()?)?.terminal()
    }

    /// Whether the terminal in front shows, and has a screen to go over with the keyboard.
    pub(crate) fn can_copy_mode(&self, cx: &App) -> bool {
        let is_seen = !self.has_sheet() && self.page.is_none() && !self.is_front_suspended();
        is_seen && self.front_terminal().is_some_and(|it| it.read(cx).can_copy_mode())
    }

    pub(crate) fn toggle_copy_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(terminal) = self.front_terminal().cloned() {
            terminal.update(cx, |it, cx| it.toggle_copy_mode(window, cx));
            self.focus_front(window, cx);
        }
    }

    pub(crate) fn tiles(&self, tab: &Tab) -> Vec<Tile> {
        let others = tab.panes.leaves().into_iter().filter(|it| *it != tab.focused);
        let panes = std::iter::once(tab.focused).chain(others);
        Tile::stack(panes.map(|it| self.panes.get(&it).and_then(Pane::tile)))
    }

    // Opening.

    /// A tab with a terminal in it, in the folder of the one in front.
    pub fn new_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) -> TabId {
        let after = self.tabs.selected_id();
        self.new_tab_after(after, window, cx)
    }

    pub(crate) fn new_tab_after(
        &mut self,
        after: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TabId {
        let after_it = after.filter(|_| !self.host.wishes(cx).opens_at_home);
        let directory = after_it.and_then(|it| self.tabs.get(it)?.directory.clone());
        self.open_terminal(directory, Opening::Here, after, window, cx)
    }

    /// A tab with an agent in it, in the folder of the one in front. Where its program
    /// isn't found the person is asked first.
    pub fn new_agent_tab(&mut self, agent: Agent, window: &mut Window, cx: &mut Context<Self>) {
        self.agent_tab(agent, false, window, cx);
    }

    /// The same with an agent that is to be `is_isolated`.
    pub(crate) fn agent_tab(
        &mut self,
        agent: Agent,
        is_isolated: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let after = self.tabs.selected_id();
        // Also where a new tab opens at home: an agent is for what is worked on here.
        let directory = self.directory().map(Path::to_owned);
        let Some(missing) = self.host.clone().is_missing(agent, cx) else {
            return self.open_agent_tab((agent, is_isolated), directory, after, window, cx);
        };
        let opening = cx.spawn_in(window, async move |this, cx| {
            // A folder that doesn't answer holds no tab up.
            let limit = cx.background_executor().timer(LOOKS);
            let is_missing = match select(missing, limit).await {
                Either::Left((is_missing, _)) => is_missing,
                Either::Right(_) => false,
            };
            here::update(&this, cx, |this, window, cx| {
                if !is_missing {
                    return this.open_agent_tab((agent, is_isolated), directory, after, window, cx);
                }
                let question = Question {
                    title: format!("{} isn’t on your PATH.", agent.product()).into(),
                    words: "Overterm looked where a new tab’s shell looks.".into(),
                    answers: vec!["Open the Tab Anyway".into(), "Cancel".into()],
                };
                let answered = move |this: &mut Self,
                                     answer: Option<usize>,
                                     window: &mut Window,
                                     cx: &mut Context<Self>| {
                    if answer == Some(0) {
                        this.open_agent_tab((agent, is_isolated), directory, after, window, cx);
                    }
                };
                this.ask_corner(question, answered, window, cx);
            });
        });
        opening.detach();
    }

    pub(crate) fn open_agent_tab(
        &mut self,
        (agent, is_isolated): (Agent, bool),
        directory: Option<PathBuf>,
        after: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // It may have been closed since.
        let after = after.filter(|it| self.tabs.index(*it).is_some());
        let opened = self.host.clone().new_agent(agent, is_isolated, directory.clone(), window, cx);
        let pane = self.add_pane(Content::of(opened), directory.clone(), window, cx);
        let placement = self.tabs.placement(Opening::Here, after, directory.as_deref());
        self.add_tab(Tab::new(pane, directory), placement, after, window, cx);
    }

    pub fn open_terminal(
        &mut self,
        directory: Option<PathBuf>,
        opening: Opening,
        after: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TabId {
        let placement = self.tabs.placement(opening, after, directory.as_deref());
        self.place_terminal(directory, placement, after, window, cx)
    }

    /// The same where it is known which island it joins, if any.
    pub(crate) fn place_terminal(
        &mut self,
        directory: Option<PathBuf>,
        placement: Placement,
        after: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TabId {
        let pane = self.new_pane(directory.clone(), window, cx);
        self.add_tab(Tab::new(pane, directory), placement, after, window, cx)
    }

    /// A terminal of the window's making in no tab and no pane of it: one a page
    /// holds itself (a container's shell in Docker's detail), until it is
    /// handed back with [`Self::adopt_terminal`] or dropped, which ends it.
    pub fn loose_terminal(
        &mut self,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Entity<TerminalPane>, String> {
        self.host.terminal(directory, window, cx)
    }

    /// A loose terminal in a tab of its own, after the selected one, in front.
    pub fn adopt_terminal(
        &mut self,
        terminal: Entity<TerminalPane>,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TabId {
        let after = self.tabs.selected_id();
        let pane = self.add_pane(Content::Terminal(terminal), directory.clone(), window, cx);
        let placement = self.tabs.placement(Opening::Here, after, directory.as_deref());
        let id = self.add_tab(Tab::new(pane, directory), placement, after, window, cx);
        self.go_to(id, window, cx);
        id
    }

    /// A pane with a terminal in it, in no tab yet.
    pub(crate) fn new_pane(
        &mut self,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PaneId {
        let opened = self.host.terminal(directory.clone(), window, cx);
        self.add_pane(Content::of(opened), directory, window, cx)
    }

    /// The file in a tab, the one that has it already if one does.
    pub fn open_file(
        &mut self,
        file: &Path,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Rc<dyn Item> {
        if let Some((pane, item)) = self.pane_with(file, cx) {
            if let Some(tab) = self.tabs.of_pane(pane).map(|it| it.id) {
                self.tabs.bring_back(tab);
                self.go_to_pane(pane, window, cx);
            }
            return item;
        }
        let item = self.host.clone().file(file, window, cx);
        let folder = file.parent().map(Path::to_owned);
        let pane = self.add_pane(Content::Item(item.clone()), folder.clone(), window, cx);
        let mut tab = Tab::new(pane, folder);
        tab.shell_title = item.name(cx).to_string();
        let after = self.tabs.selected_id();
        let placement = self.tabs.placement(Opening::Here, after, tab.directory.as_deref());
        self.add_tab(tab, placement, after, window, cx);
        item
    }

    /// The pane that has a file, by another name too: a link, or as another
    /// program has it.
    pub(crate) fn pane_with(&self, file: &Path, cx: &App) -> Option<(PaneId, Rc<dyn Item>)> {
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let wanted = real(file);
        let open = self.items().find(|(_, item)| real(&item.file(cx)) == wanted);
        open.map(|(pane, item)| (pane, item.clone()))
    }

    pub(crate) fn add_pane(
        &mut self,
        content: Content,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> PaneId {
        let id = PaneId::new();
        let mut pane = Pane::new(content, directory, cx);
        pane._listening = self.listen(id, &pane, window, cx);
        self.panes.insert(id, pane);
        id
    }

    /// Hears of what happens in a pane, for as long as it is in this window.
    pub(crate) fn listen(
        &self,
        id: PaneId,
        pane: &Pane,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<Subscription> {
        let followed = cx.on_focus_in(&pane.focus, window, move |this, window, cx| {
            this.pane_focused(id, window, cx);
        });
        let mut all = vec![followed];
        if let Some(terminal) = pane.terminal() {
            let (this, own) = (cx.weak_entity(), cx.weak_entity());
            let strips = cx.weak_entity();
            terminal.update(cx, |terminal, _| {
                terminal.set_can(move |action, cx| {
                    this.upgrade().is_some_and(|this| this.read(cx).can(action))
                });
                terminal.set_strip(move |cx| Self::selection_strip(&strips, id, cx));
                terminal.set_folders(move |cx| {
                    let folders = own.upgrade().map(|this| this.read(cx).folders(id));
                    folders.unwrap_or_default()
                });
            });
            // Its shell may end, and the window with it.
            let listening =
                here::subscribe(terminal, window, cx, move |this, _, event, window, cx| {
                    this.said(id, event, window, cx);
                });
            all.push(listening);
        }
        all
    }

    /// Every new tab comes this way, whoever opened it.
    pub(crate) fn add_tab(
        &mut self,
        tab: Tab,
        placement: Placement,
        after: Option<TabId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> TabId {
        let id = tab.id;
        let joining = match placement {
            Placement::Join(group) => Some(group),
            Placement::Loose | Placement::Ask(..) => None,
        };
        self.tabs.insert(tab, after, joining);
        if let Placement::Ask(group) = placement {
            self.under = Some(Under::Belongs { group, tab: id });
        }
        self.settle(window, cx);
        id
    }

    // Selecting.

    /// To a tab wherever it is: its island opened, or back from the shelf.
    pub fn go_to(&mut self, id: TabId, window: &mut Window, cx: &mut Context<Self>) {
        (self.switcher, self.over) = (None, None);
        self.tabs.reveal(id);
        // Also when it was the selected one, behind a page.
        self.set_page(None, window, cx);
        self.settle(window, cx);
    }

    /// After every change to the tabs: the panes of the one selected are
    /// shown and the others not, and a tab or a pane that comes to the front
    /// gets the keyboard. Not one that was there: that ended a rename as it
    /// began.
    pub(crate) fn settle(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_groups(window, cx);
        let front = self.tabs.selected();
        let before = self.front.map(|it| it.tab);
        if front.is_some_and(|it| before != Some(it.id)) {
            self.page = None;
        }
        if self.peek.as_ref().is_some_and(|it| it.was != front.map(|it| it.id)) {
            self.peek = None;
        }
        let is_seen = self.page.is_none() && self.peek.is_none();
        let shown = front.filter(|_| is_seen).map(Tab::shown).unwrap_or_default();
        for (id, pane) in &self.panes {
            if let Some(terminal) = pane.terminal() {
                let shown = shown.contains(id);
                terminal.update(cx, |terminal, cx| terminal.set_shown(shown, window, cx));
            }
        }
        if let Some(tab) = front {
            let place = Place { tab: tab.id, pane: tab.focused };
            window.set_window_title(tab.title());
            if self.front.replace(place) != Some(place) {
                self.history.visit(place);
                self.retitle(place.pane, window, cx);
                self.see(cx);
                self.focus_front(window, cx);
            }
        }
        if let Some(Named::Pane(id)) = self.renaming.as_ref().map(|it| it.what)
            && !self.panes.contains_key(&id)
        {
            self.renaming = None;
        }
        self.tell_unsaved(window, cx);
        self.tell_panels(window, cx);
        self.follow_checkouts(cx);
        cx.notify();
    }

    /// The keyboard to what the window shows: the tab in front, or the page
    /// over it.
    pub fn focus_front(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(page) = self.shown_page() {
            return window.focus(&page.focus_handle(cx), cx);
        }
        let pane = self.front().and_then(|it| self.panes.get(&it));
        let focus = pane.map(|it| it.focus_handle(cx));
        window.focus(&focus.unwrap_or_else(|| self.focus.clone()), cx);
    }

    /// The keyboard is in a pane, by a press in it say: its tab is about it
    /// from now on.
    pub(crate) fn pane_focused(
        &mut self,
        pane: PaneId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let other = self.tabs.of_pane(pane).filter(|it| it.focused != pane).map(|it| it.id);
        let Some(tab) = other.and_then(|it| self.tabs.get_mut(it)) else { return };
        tab.go_to(pane);
        let place = Place { tab: tab.id, pane };
        if self.tabs.selected_id() == Some(place.tab) {
            // Not brought there: it may be in the pane's search bar.
            self.front = Some(place);
            self.history.visit(place);
        }
        self.retitle(pane, window, cx);
        self.settle(window, cx);
    }

    pub(crate) fn step(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let tabs = &self.tabs;
        let Some(place) = self.history.step(by, |it| still_there(tabs, it)) else { return };
        self.go_to_pane(place.pane, window, cx);
    }

    pub(crate) fn can_step(&self, by: isize) -> bool {
        self.history.can_step(by, |it| still_there(&self.tabs, it))
    }

    /// The next command below that failed, where one looks back in a pane; then
    /// the tab that has waited for you longest, or has other news; with none,
    /// the first that failed in the pane.
    pub(crate) fn next_attention(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let front = self.front_terminal().cloned();
        let fails = |around, cx: &mut Context<Self>| {
            front.as_ref().is_some_and(|it| it.update(cx, |it, cx| it.go_to_failure(around, cx)))
        };
        if fails(false, cx) {
            return;
        }
        if let Some(&id) = self.wanting().first() {
            self.tabs.reveal(id);
            self.settle(window, cx);
        } else {
            fails(true, cx);
        }
    }

    pub(crate) fn has_next(&self, cx: &App) -> bool {
        let fails = || self.front_terminal().is_some_and(|it| it.read(cx).has_failures());
        !self.wanting().is_empty() || fails()
    }

    /// The tabs that want you: what waits before what is only over, and of
    /// those that wait the first to have asked.
    pub(crate) fn wanting(&self) -> Vec<TabId> {
        let wants = |it: &&Tab| it.activity.needs_attention() && !self.tabs.is_held(it);
        let mut wants: Vec<&Tab> = self.tabs.iter().filter(wants).collect();
        let order = |it: &&Tab| (Reverse(it.activity.mark()), it.activity.waiting_since());
        wants.sort_by_key(order);
        wants.into_iter().map(|it| it.id).collect()
    }

    // What the panes say.

    fn said(&mut self, id: PaneId, event: &PaneEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PaneEvent::Title(title) => {
                if let Some(pane) = self.panes.get_mut(&id) {
                    pane.title.clone_from(title);
                    // Many shells name what they run this way only.
                    if pane.begins(title) {
                        cx.notify();
                    }
                }
                self.retitle(id, window, cx);
            }
            PaneEvent::Bell => self.hears(id, Event::Bell, window, cx),
            PaneEvent::Picture => self.paste_a_picture(id, cx),
            PaneEvent::Named(named) => self.host.clone().open_named(named, window, cx),
            // The bar says so.
            PaneEvent::Guarded | PaneEvent::CopyMode => cx.notify(),
            PaneEvent::Closed => self.pane_ended(id, window, cx),
            PaneEvent::Menu(at) => self.pane_menu(id, *at, window, cx),
            PaneEvent::Asked(action) => {
                self.pane_focused(id, window, cx);
                self.perform(action, window, cx);
            }
            PaneEvent::Said(said) => self.program_said(id, said, window, cx),
        }
    }

    fn program_said(
        &mut self,
        id: PaneId,
        said: &Said,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let event = match said {
            Said::Directory(directory) => {
                // Over ssh it is a folder of another machine's; from WSL, of
                // another system.
                let host = directory.host.as_deref().unwrap_or_default();
                let is_ours = directory.path.is_absolute() && is_this_machine(host);
                let Some(pane) = self.panes.get_mut(&id) else { return };
                pane.says_where = is_ours;
                if is_ours {
                    // Shells on Windows tell it with either separator. Explorer
                    // knows only one, and so does much a path is pasted into.
                    pane.directory = Some(directory.path.components().collect());
                    self.retitle(id, window, cx);
                }
                return;
            }
            Said::Notification { title, body } => {
                Event::Notification { title: title.clone(), body: body.clone() }
            }
            Said::Progress(progress) => match progress {
                Progress::None => Event::Stopped,
                Progress::At(percent) => Event::Working(Some(*percent)),
                Progress::Failed(_) => Event::Failed,
                Progress::Unknown => Event::Working(None),
                Progress::Paused(percent) => Event::Working(*percent),
            },
            Said::Status(status) => match status.state {
                StatusState::Idle | StatusState::Clear => Event::Stopped,
                StatusState::Working => Event::Working(status.progress),
                StatusState::Done => Event::Finished,
                StatusState::Failed => Event::Failed,
                StatusState::Blocked(_) => Event::Notification {
                    title: status.app.clone(),
                    body: match status.message.is_empty() {
                        true => status.title.clone(),
                        false => status.message.clone(),
                    },
                },
            },
            Said::Command(CommandMark { step, .. }) => {
                return self.command_stepped(id, step, window, cx);
            }
            Said::Reset => {
                if let Some(pane) = self.panes.get_mut(&id) {
                    pane.title.clear();
                }
                return self.retitle(id, window, cx);
            }
            _ => return,
        };
        self.hears(id, event, window, cx);
    }

    fn command_stepped(
        &mut self,
        id: PaneId,
        step: &CommandStep,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.panes.get_mut(&id) else { return };
        match step {
            CommandStep::Output { command: Some(line) } => {
                let since = cx.background_executor().now();
                let settling = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(SETTLED).await;
                    here::update(&this, cx, |this, window, cx| {
                        let running = this.panes.get_mut(&id).and_then(|it| it.running.as_mut());
                        if let Some(running) = running {
                            running.settled = true;
                            this.watch(window, cx);
                            cx.notify();
                        }
                    });
                });
                pane.running = Some(Running::new(line.clone(), since, settling));
                pane.gives_signs = false;
                if pane.begins(line) {
                    cx.notify();
                }
            }
            CommandStep::End { exit_code, ran } => {
                if pane.running.take().is_some_and(|it| it.settled) {
                    cx.notify();
                }
                let (exit_code, ran) = (*exit_code, ran.unwrap_or_default());
                self.hears(id, Event::CommandEnded { exit_code, ran }, window, cx);
                self.forget_looked(id, window, cx);
                if let Some(tab) = self.tabs.of_pane(id).map(|it| it.id) {
                    self.may_have_made_a_checkout(tab, cx);
                }
            }
            _ => {}
        }
    }

    /// Where a file is looked for that a pane's text names: beside its shell, then beside
    /// the tab's, then in the checkout, whose names compilers and Git print.
    fn folders(&self, id: PaneId) -> Folders {
        let tab = self.tabs.of_pane(id);
        let own = self.panes.get(&id).and_then(|it| it.directory.clone());
        let tabs = tab.and_then(|it| it.directory.clone());
        let top = tab.and_then(|it| self.checkout(it)).map(|it| it.top.clone());
        let mut beside: Vec<PathBuf> = Vec::new();
        for folder in [own, tabs, top].into_iter().flatten() {
            if !beside.contains(&folder) {
                beside.push(folder);
            }
        }
        Folders { beside, home: self.host.home() }
    }

    /// Only a picture was copied, which a terminal can't send. An agent reads it from the
    /// clipboard itself at a key of its own; to anything else that key means something
    /// else, and it isn't pressed.
    fn paste_a_picture(&mut self, id: PaneId, cx: &mut Context<Self>) {
        use overterm_layout::Agent;
        let Some(pane) = self.panes.get(&id).filter(|it| !it.is_suspended()) else { return };
        let agent = pane.command().and_then(Agent::of_the_person);
        let Some(agent) = agent.filter(|it| it.takes_a_picture()) else { return };
        // On Windows Ctrl+V is a terminal's own paste, and Claude Code took another.
        let is_alt = cfg!(windows) && agent == Agent::Claude;
        let held = if is_alt { ghostty_vt::Modifiers::ALT } else { ghostty_vt::Modifiers::CONTROL };
        if let Some(terminal) = pane.terminal().cloned() {
            terminal.update(cx, |it, cx| it.press_char('v', held, cx));
        }
    }

    /// The tab is called what the pane with its keyboard is.
    pub(crate) fn retitle(&mut self, pane: PaneId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.of_pane(pane).filter(|it| it.focused == pane) else {
            return cx.notify();
        };
        let id = tab.id;
        let (Some(pane), Some(tab)) = (self.panes.get(&pane), self.tabs.live_mut(id)) else {
            return;
        };
        let title = match pane.item() {
            Some(item) => item.name(cx).to_string(),
            None if pane.title.is_empty() => {
                Tab::new(PaneId::new(), pane.directory.clone()).shell_title
            }
            None => pane.title.clone(),
        };
        if tab.shell_title != title || tab.directory != pane.directory {
            tab.shell_title = title;
            tab.directory.clone_from(&pane.directory);
            if self.tabs.selected_id() == Some(id) {
                self.settle(window, cx);
            } else {
                // One at the back may have gone to another folder.
                self.follow_checkouts(cx);
            }
            cx.notify();
        }
    }

    /// Something of an item's is other than it was: its name, the folder it is
    /// in, or whether it has something unsaved.
    pub fn item_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let items: Vec<(PaneId, PathBuf)> =
            self.items().map(|(pane, it)| (pane, it.file(cx))).collect();
        for (id, file) in items {
            // One that was never saved is in none, and stays where it began.
            let folder = file.parent().filter(|it| !it.as_os_str().is_empty());
            if let (Some(pane), Some(folder)) = (self.panes.get_mut(&id), folder) {
                pane.directory = Some(folder.to_owned());
            }
            self.retitle(id, window, cx);
        }
        self.tell_unsaved(window, cx);
        cx.notify();
    }

    // What the keys ask.

    /// A key that begins two was pressed, or its second.
    fn lead(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // For who knows both this is over before it is seen.
        const THOUGHT: Duration = Duration::from_millis(500);
        self.leading = window.has_pending_keystrokes().then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(THOUGHT).await;
                let _ = this.update(cx, |this, cx| {
                    this.is_leading = true;
                    cx.notify();
                });
            })
        });
        if self.leading.is_none() && std::mem::take(&mut self.is_leading) {
            cx.notify();
        }
    }

    /// Whether there is anything to do an action to: a key bound with
    /// `performable` is the program's when there isn't.
    pub fn can(&self, action: &Action) -> bool {
        match action {
            Action::PreviousTab | Action::NextTab | Action::LastTab => {
                self.page.is_some() || self.tabs.can_step()
            }
            Action::GotoTab(number) => {
                let index = usize::try_from(*number).unwrap_or(usize::MAX).saturating_sub(1);
                index < self.tabs.drawn().len() && (self.page.is_some() || self.tabs.can_step())
            }
            Action::MoveTab(_) => self.tabs.len() > 1,
            Action::NewSplit(_) => self.page.is_none() && !self.tabs.is_empty(),
            Action::GotoSplit(_)
            | Action::ResizeSplit(_)
            | Action::EqualizeSplits
            | Action::ToggleSplitZoom => {
                self.page.is_none() && self.tabs.selected().is_some_and(Tab::is_split)
            }
            Action::CloseTab(CloseTab::This) | Action::CloseSurface => !self.tabs.is_empty(),
            action => performs(action),
        }
    }

    /// Does what a key asks; false for what is a pane's.
    pub fn perform(
        &mut self,
        action: &Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use Action::{GotoTab, LastTab, NextTab, PreviousTab};
        // To a tab, even to the one behind the page.
        if matches!(action, GotoTab(_) | LastTab | NextTab | PreviousTab) {
            self.set_page(None, window, cx);
        }
        match action {
            Action::NewTab => {
                self.new_tab(window, cx);
            }
            Action::PreviousTab => self.tabs.select_adjacent(-1),
            Action::NextTab => self.tabs.select_adjacent(1),
            Action::LastTab => self.tabs.select_drawn(usize::MAX),
            Action::GotoTab(number) => {
                let index = usize::try_from(*number).unwrap_or(usize::MAX).saturating_sub(1);
                self.tabs.select_drawn(index);
            }
            Action::MoveTab(by) => {
                if let Some(id) = self.tabs.selected_id() {
                    self.tabs.move_by(id, isize::try_from(*by).unwrap_or_default());
                }
            }
            Action::PromptTabTitle => {
                if let Some(id) = self.tabs.selected_id() {
                    self.begin_rename(id, window, cx);
                }
                return true;
            }
            Action::SetTabTitle(title) => {
                let id = self.tabs.selected_id();
                if let Some(tab) = id.and_then(|it| self.tabs.get_mut(it)) {
                    tab.custom_title = overterm_layout::custom_title(title, &tab.shell_title);
                }
            }
            Action::NewSplit(_)
            | Action::GotoSplit(_)
            | Action::ResizeSplit(_)
            | Action::EqualizeSplits
            | Action::ToggleSplitZoom => {
                self.split_action(action, window, cx);
                return true;
            }
            Action::CloseSurface => {
                if let Some(front) = self.front() {
                    self.close_pane(front, window, cx);
                }
                return true;
            }
            Action::CloseTab(CloseTab::This) => {
                self.close_selected(window, cx);
                return true;
            }
            Action::CloseTab(which) => {
                if let Some(id) = self.tabs.selected_id() {
                    self.close_others(id, *which == CloseTab::Right, window, cx);
                }
                return true;
            }
            Action::CloseWindow => {
                self.close_window(window, cx);
                return true;
            }
            Action::ToggleFullscreen => window.toggle_fullscreen(),
            Action::ToggleMaximize => window.zoom_window(),
            Action::NewWindow | Action::Quit | Action::ReloadConfig => {
                self.host.clone().perform(action, self, cx);
                return true;
            }
            // Ghostty's key for the settings: the page that is the app's, shown.
            Action::OpenConfig(_) => {
                let settings = self.panels.iter().map(|it| it.about());
                let mut settings = settings.filter(|it| keys::command_of(it) == "app.settings");
                if let Some(id) = settings.next().map(|it| it.id)
                    && self.page != Some(id)
                {
                    self.show_panel(id, window, cx);
                }
                return true;
            }
            // Ghostty's own key for it, where the window gives way to Ghostty.
            Action::ToggleCommandPalette => {
                if !self.has_sheet() {
                    self.host.clone().palette(self, window, cx);
                }
                return true;
            }
            _ => return false,
        }
        self.settle(window, cx);
        true
    }

    /// A key nothing in the window had a use for: a pane looks its own up, and
    /// this is for when a file or the sidebar has the keyboard.
    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keybinds = &self.settings.keybinds;
        let Some(binding) = overterm_terminal::binding(keybinds, event, window) else { return };
        let actions = binding.actions.clone();
        if !actions.iter().all(|it| performs(it) && self.can(it)) {
            return;
        }
        cx.stop_propagation();
        for action in &actions {
            self.perform(action, window, cx);
        }
    }

    // A tab's name, an island's, a pane's.

    pub(crate) fn begin_rename(
        &mut self,
        what: impl Into<Named>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let what = what.into();
        self.end_rename(true, window, cx);
        let title = match what {
            Named::Tab(id) => {
                self.go_to(id, window, cx);
                self.tabs.get(id).map(|it| it.title().to_owned())
            }
            Named::Group(id) => {
                self.show_chip(id, window, cx);
                self.tabs.group(id).map(|it| it.name.clone())
            }
            Named::Pane(id) => {
                self.go_to_pane(id, window, cx);
                self.panes.get(&id).map(|it| it.name.clone().unwrap_or_default())
            }
        };
        let Some(title) = title else { return };
        let hint = if matches!(what, Named::Pane(_)) { "Empty says what runs here" } else { "" };
        let field = cx.new(|cx| {
            let mut field = Field::new(hint, cx);
            field.set_text(&title, cx);
            field.select_all(cx);
            field
        });
        self.color_field(&field, cx);
        if let Named::Group(id) = what {
            self.color_name(id, &field, cx);
        }
        let focus = field.focus_handle(cx);
        let listening = [
            here::subscribe(&field, window, cx, |this, field, event, window, cx| match event {
                FieldEvent::Entered(_) | FieldEvent::Escaped => {
                    // With it goes what else is asked of a new island.
                    this.under = None;
                    let keep = matches!(event, FieldEvent::Entered(_));
                    this.end_rename(keep, window, cx);
                }
                event => this.field_said(field, event, cx),
            }),
            // Whatever takes the keyboard from it keeps what was typed.
            cx.on_blur(&focus, window, |this, window, cx| this.end_rename(true, window, cx)),
        ];
        window.focus(&focus, cx);
        self.renaming = Some(Renaming { what, field, _listening: listening });
        cx.notify();
    }

    /// The field over a name, while there is one.
    pub(crate) fn name_of(&self, what: impl Into<Named>) -> Option<&Entity<Field>> {
        let what = what.into();
        self.renaming.as_ref().filter(|it| it.what == what).map(|it| &it.field)
    }

    /// A tab that the app opened for something is called by its name.
    pub fn name_tab(&mut self, id: TabId, name: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.change(id, |tab| tab.custom_title = Some(name.to_owned()), window, cx);
    }

    pub fn color_field(&self, field: &Entity<Field>, cx: &mut Context<Self>) {
        let theme = self.theme;
        field.update(cx, |field, _| {
            let selection = theme.accent.opacity(0.4);
            field.colors = FieldColors { text: theme.text, dim: theme.text3, selection };
        });
    }

    pub fn copy(&mut self, text: String, cx: &mut Context<Self>) {
        match &mut self.clipboard {
            Some(own) => *own = Some(text),
            None => cx.write_to_clipboard(ClipboardItem::new_string(text)),
        }
    }

    /// What was copied last, here or in an isolated run's own clipboard.
    pub fn copied(&self, cx: &App) -> Option<String> {
        match &self.clipboard {
            Some(own) => own.clone(),
            None => cx.read_from_clipboard().and_then(|it| it.text()),
        }
    }

    /// A field's clipboard, which it leaves to whoever has it.
    pub fn field_said(
        &mut self,
        field: &Entity<Field>,
        event: &FieldEvent,
        cx: &mut Context<Self>,
    ) {
        match event {
            FieldEvent::Copied(text) => self.copy(text.clone(), cx),
            FieldEvent::Pasted => {
                if let Some(text) = self.copied(cx) {
                    field.update(cx, |field, cx| field.insert(&text, cx));
                }
            }
            _ => {}
        }
    }

    pub(crate) fn end_rename(&mut self, keep: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Renaming { what, field, .. }) = self.renaming.take() else { return };
        let typed = field.read(cx).text().trim().to_owned();
        match what {
            _ if !keep => {}
            Named::Tab(id) => {
                if let Some(tab) = self.tabs.get_mut(id) {
                    tab.custom_title = overterm_layout::custom_title(&typed, &tab.shell_title);
                }
            }
            Named::Group(id) => {
                if let Some(group) = self.tabs.group_mut(id).filter(|_| !typed.is_empty()) {
                    group.name = typed;
                }
            }
            Named::Pane(id) => {
                if let Some(pane) = self.panes.get_mut(&id) {
                    pane.name = Some(typed).filter(|it| !it.is_empty());
                }
            }
        }
        if field.focus_handle(cx).is_focused(window) {
            self.focus_front(window, cx);
        }
        self.settle(window, cx);
    }

    // Menus.

    /// What the menu that is open says, line by line.
    pub fn menu_labels(&self, cx: &App) -> Option<Vec<String>> {
        Some(self.menu.as_ref()?.0.read(cx).labels())
    }

    /// The program that a file was opened with last.
    pub fn opener(&self, cx: &App) -> Option<gpui::SharedString> {
        self.host.opener(cx)
    }

    /// Opens a file in that program, or asks in which.
    pub fn open_elsewhere(
        &mut self,
        file: &Path,
        asks: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.host.clone().open_elsewhere(file, asks, window, cx);
    }

    /// Offers what a file's checkout has to run: a Makefile's targets and the like.
    pub fn offer_runnables(&mut self, file: &Path, window: &mut Window, cx: &mut Context<Self>) {
        self.host.clone().offer_runnables(file, window, cx);
    }

    pub fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.end_rename(true, window, cx);
        self.under = None;
        let theme = self.theme;
        let before = window.focused(cx);
        let menu = cx.new(|cx| Menu::new(entries, at, theme, window, cx));
        let listening =
            here::subscribe(&menu, window, cx, move |this, menu, _: &DismissEvent, window, cx| {
                let had = menu.focus_handle(cx).is_focused(window);
                this.menu = None;
                match &before {
                    Some(before) if had => window.focus(before, cx),
                    None if had => this.focus_front(window, cx),
                    _ => {}
                }
                cx.notify();
            });
        self.menu = Some((menu, listening));
        cx.notify();
    }

    pub(crate) fn close_menu(&mut self, cx: &mut Context<Self>) {
        self.menu = None;
        cx.notify();
    }

    /// Whether something lies over what the tabs show: a menu, a question, the
    /// palette. A view of the system's lies over all that is drawn here, so
    /// whoever has one hides it for so long.
    pub fn is_covered(&self) -> bool {
        self.menu.is_some()
            || self.under.is_some()
            || self.switcher.is_some()
            || self.over.is_some()
            || self.sheet.is_some()
            || self.confirming.is_some()
            || self.asked.is_some()
    }

    pub(crate) fn menu(&self) -> Option<&Entity<Menu>> {
        self.menu.as_ref().map(|it| &it.0)
    }

    // Drawing.

    /// What may follow the key that was pressed.
    fn leads(&self, window: &Window, cx: &App) -> Option<impl IntoElement + use<>> {
        let first = window.pending_input().filter(|_| self.is_leading)?.keystrokes().first()?;
        let theme = &self.theme;
        let mut lines = keys::after(first, cx);
        // Nine that say one thing.
        let is_number = |line: &(String, &str)| line.0.parse::<usize>().is_ok();
        if lines.iter().any(is_number) {
            lines.retain(|it| !is_number(it));
            lines.push(("1 … 9".into(), "Go to Group"));
        }
        let lines = lines.into_iter().map(|(key, does)| {
            let key = div().w(gpui::px(40.0)).text_color(theme.accent_text).child(key);
            div().flex().h(gpui::px(20.0)).items_center().child(key).child(does)
        });
        let card = div()
            .debug_selector(|| "leads".into())
            .p(gpui::px(12.0))
            .rounded(gpui::px(10.0))
            .bg(theme.menu)
            .border_1()
            .border_color(theme.menu_edge)
            .text_color(theme.text)
            .children(lines);
        let place = div().absolute().right(GAP * 2.0).bottom(GAP * 2.0).child(card);
        Some(gpui::deferred(place).with_priority(2))
    }

    fn body(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let place = |card: gpui::Div| card.flex_1().min_w_0().h_full().into_any_element();
        if let Some(peek) = &self.peek {
            // Not kept as the others are: when a view that is kept is drawn anew,
            // GPUI draws all in it anew, and its cards' pictures are kept one by one.
            let view = div().size_full().child(peek.view.clone());
            return Some(place(card(&self.theme, self.theme.win, view)));
        }
        if let Some(page) = self.shown_page() {
            let whole = gpui::StyleRefinement::default().size_full();
            return Some(place(card(&self.theme, self.theme.card, page.view().cached(whole))));
        }
        let tab = self.tabs.selected()?;
        let column = div()
            .size_full()
            .flex()
            .flex_col()
            .child(div().flex_1().min_h_0().child(self.panes(tab, cx)))
            .children(self.focus_bar(cx))
            .children(self.broadcast_bar(cx));
        Some(place(card(&self.theme, self.theme.term, column)))
    }
}

impl Render for Workspace {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let column = self.column(window, cx);
        let drawn = self.body.clone();
        let whole = gpui::canvas(move |bounds, _, _| drawn.set(bounds), |_, (), _, _| ());
        let body = keeps_keyboard(div()).relative().flex().flex_1().min_h_0().p(GAP).gap(GAP);
        let body = body.child(whole.absolute().inset(GAP));
        let aside = self.aside_shown(window, cx);
        let body = body.children(column).children(self.body(cx)).children(aside);
        let strip = self
            .strip
            .clone()
            .cached(gpui::StyleRefinement::default().flex_none().w_full().h(title_bar::HEIGHT));
        let content = div()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .capture_key_down(cx.listener(Self::key_first))
            .on_key_down(cx.listener(Self::key))
            .on_action(cx.listener(|this, show: &ShowPanel, window, cx| {
                this.show_panel(show.0, window, cx);
            }))
            .on_action(cx.listener(|this, asked: &AskPanel, window, cx| {
                let does =
                    |it: &&Rc<dyn Panel>| it.about().commands.iter().any(|it| it.id == asked.0);
                if let Some(panel) = this.panels.iter().find(does).cloned() {
                    panel.run(asked.0, window, cx);
                }
            }))
            .map(|it| self.answers(it, window, cx))
            .size_full()
            .flex()
            .flex_col()
            .bg(theme.win)
            .text_size(crate::card::TEXT)
            .text_color(theme.text)
            .child(strip)
            .children(self.slot_drawn(crate::slots::Place::UnderStrip, window, cx))
            .child(body)
            .children(self.asked_shown(window, cx))
            .children(self.corner_shown(window, cx))
            .children(self.dropping_shown(cx))
            .children(self.edge_held(cx))
            .children(self.line_held(cx))
            .children(self.leads(window, cx))
            .children(self.switcher.as_ref().map(|it| it.0.clone()))
            .children(self.over.as_ref().map(|it| it.view.clone()))
            .children(self.menu.as_ref().map(|it| it.0.clone()));
        let window_is = title_bar::framed(content, &theme, window);
        // Beside it, not in it: what is pressed in a sheet or a question goes nowhere else.
        let sheet = self.sheet_shown(window, cx).map(IntoElement::into_any_element);
        let question = self.confirming.as_ref().map(|it| it.view.clone().into_any_element());
        if sheet.is_none() && question.is_none() {
            return window_is;
        }
        div().size_full().child(window_is).children(sheet).children(question).into_any_element()
    }
}
