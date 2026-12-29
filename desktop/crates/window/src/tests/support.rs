use std::any::Any;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ghostty_config::Action;
use gpui::{
    AnyView, App, AppContext as _, Bounds, Context, Entity, EntityId, FocusHandle, KeyUpEvent,
    Keystroke, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point,
    Render, SharedString, Task, TestAppContext, VisualTestContext, WeakEntity, Window, div, point,
    prelude::*, px, size,
};
use overterm_agents::card::Agent;
use overterm_layout::{Aside, PaneId, Sidebar, TabId};
use overterm_terminal::{TerminalPane, TerminalSettings};

use crate::{
    About, ChromeTheme, Entry, Front, Host, Icon, Item, MenuItem, Moment, Panel, PanelCommand, Row,
    RowKind, Runs, Says, Selected, Stands, TAB_LIST, TabList, Takes, TellCheckout, Wishes, Word,
    Workspace,
};

/// Where a file would be: it takes the keyboard, and that is all.
pub(crate) struct Page(FocusHandle);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.0)
    }
}

/// A file that isn't one.
pub(crate) struct Note {
    pub path: RefCell<PathBuf>,
    view: Entity<Page>,
    focus: FocusHandle,
    pub unsaved: Cell<bool>,
    /// Which text that is.
    pub text: Cell<u64>,
    /// What the person says to being asked about it.
    pub may_close: Cell<bool>,
    pub asked: Cell<usize>,
    pub stays: Cell<Option<&'static str>>,
    pub moves: RefCell<Vec<&'static str>>,
}

impl Item for Note {
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }

    fn name(&self, _: &App) -> SharedString {
        let path = self.path.borrow();
        path.file_name().unwrap().to_string_lossy().into_owned().into()
    }

    fn file(&self, _: &App) -> PathBuf {
        self.path.borrow().clone()
    }

    fn is_unsaved(&self, _: &App) -> bool {
        self.unsaved.get()
    }

    fn unsaved(&self, _: &App) -> Option<u64> {
        self.unsaved.get().then(|| self.text.get())
    }

    fn may_close(&self, _: &mut Window, _: &mut App) -> Task<bool> {
        self.asked.set(self.asked.get() + usize::from(self.unsaved.get()));
        Task::ready(!self.unsaved.get() || self.may_close.get())
    }

    fn save(&self, _: &mut Window, _: &mut App) {
        self.unsaved.set(false);
    }

    fn apply(&self, _: &TerminalSettings, _: &mut Window, _: &mut App) {}

    fn stays(&self, _: &App) -> Option<&'static str> {
        self.stays.get()
    }

    fn leave_window(&self, _: &mut Window, _: &mut App) {
        self.moves.borrow_mut().push("leaves");
    }

    fn enter_window(&self, _: &mut Window, _: &mut Context<Workspace>) {
        self.moves.borrow_mut().push("enters");
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// A panel, or a page, that writes down what it is told.
struct Board {
    about: &'static About,
    view: Entity<Page>,
    focus: FocusHandle,
    told: Rc<RefCell<Vec<String>>>,
}

impl Panel for Board {
    fn about(&self) -> &'static About {
        self.about
    }

    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, _: &mut App) {
        let says = if shown { "shown" } else { "gone" };
        self.told.borrow_mut().push(format!("{} {says}", self.about.id));
    }

    fn look_at(&self, front: &Front, _: &mut Window, _: &mut App) {
        let name = |path: &Option<PathBuf>| {
            let name = path.as_ref().and_then(|it| it.file_name());
            name.map_or("nothing".into(), |it| it.to_string_lossy().into_owned())
        };
        let (folder, file) = (name(&front.directory), name(&front.file));
        self.told.borrow_mut().push(format!("{} {folder} {file}", self.about.id));
    }

    fn apply(&self, _: &ChromeTheme, _: &mut App) {}

    fn rows(&self, _: &Front, _: &mut App) -> Option<Task<Vec<Row>>> {
        self.told.borrow_mut().push(format!("{} rows", self.about.id));
        Some(Task::ready(vec![Row::new(RowKind::Port, self.about.id, self.about.name, |_, _| {})]))
    }

    fn run(&self, command: &'static str, _: &mut Window, _: &mut App) {
        self.told.borrow_mut().push(format!("{} does {command}", self.about.id));
    }

    fn takes_text(&self, _: &App) -> Option<&'static str> {
        (self.about.id == "two").then_some("Keep It")
    }

    fn take_text(&self, given: Selected, _: &mut Window, _: &mut App) {
        let command = given.command.unwrap_or_default();
        self.told.borrow_mut().push(format!("{} keeps {} of {command}", self.about.id, given.text));
    }

    fn nodes(&self, _: &App) -> Vec<overterm_e2e::Node> {
        vec![overterm_e2e::Node::new("button").id(&format!("{}.knob", self.about.id))]
    }

    fn press(&self, id: &str, _: &mut Window, _: &mut App) -> Option<Result<(), String>> {
        (id == format!("{}.knob", self.about.id)).then(|| {
            self.told.borrow_mut().push(format!("{} pressed", self.about.id));
            Ok(())
        })
    }
}

const LOOKS: PanelCommand =
    PanelCommand { id: "page.look", title: "Look", key: Some(("alt-cmd-4", "ctrl-shift-4")) };

const fn about(
    id: &'static str,
    name: &'static str,
    key: Option<(&'static str, &'static str)>,
    stands: Stands,
) -> About {
    About { id, name, icon: Icon::FILES, key, stands, commands: &[] }
}

pub(crate) const BOARDS: [About; 3] = [
    about("one", "One", None, Stands::Beside),
    about("two", "Two", Some(("alt-cmd-2", "ctrl-shift-2")), Stands::Beside),
    About {
        commands: &[LOOKS],
        ..about("page", "Page", Some(("alt-cmd-3", "ctrl-shift-3")), Stands::Over)
    },
];

/// With two views for the place at the right.
pub(crate) const RIGHT: [About; 3] = [
    about("one", "One", None, Stands::Beside),
    about("inbox", "Inbox", Some(("alt-cmd-2", "ctrl-shift-2")), Stands::Right),
    about("changes", "Changes", Some(("alt-cmd-3", "ctrl-shift-3")), Stands::Right),
];

/// The colours the pictures are taken in.
pub(crate) fn settings(dark: bool) -> TerminalSettings {
    let rgb = |r, g, b| ghostty_vt::Rgb { r, g, b };
    let (ground, text) = match dark {
        true => (rgb(0x28, 0x2c, 0x34), rgb(0xff, 0xff, 0xff)),
        false => (rgb(0xff, 0xff, 0xff), rgb(0x1d, 0x1d, 0x1f)),
    };
    let mut settings = TerminalSettings::default();
    settings.colors.background = ground;
    settings.colors.foreground = text;
    settings
}

/// An app whose terminals have no programs.
pub(crate) struct Scripted {
    settings: TerminalSettings,
    pub performed: RefCell<Vec<Action>>,
    /// The terminals something runs in.
    pub busy: RefCell<Vec<EntityId>>,
    /// The folders terminals were asked for in.
    pub opened: RefCell<Vec<Option<PathBuf>>>,
    /// The agents that were asked for, and where.
    pub agents: RefCell<Vec<(Agent, Option<PathBuf>)>>,
    /// Which of those were to be isolated.
    pub isolated: RefCell<Vec<bool>>,
    /// The words in panes' bars that were pressed.
    pub pressed: RefCell<Vec<(EntityId, Word)>>,
    /// The moments of the agents, and where they were.
    pub moments: RefCell<Vec<(Moment, Agent, PathBuf)>>,
    pub fails: Cell<bool>,
    pub boards: Cell<&'static [About]>,
    /// What the panels were told, one after another.
    pub told: Rc<RefCell<Vec<String>>>,
    pub sidebar: RefCell<Sidebar>,
    pub aside: RefCell<Aside>,
    pub revealed: RefCell<Vec<PathBuf>>,
    /// The folders whose checkouts were asked for, and who hears of them.
    pub asked: RefCell<Vec<(PathBuf, TellCheckout)>>,
    /// How many tabs the windows had that went.
    pub gone: RefCell<Vec<usize>>,
    /// What the app has where the system has no bar for it.
    pub menus: Cell<fn() -> Vec<gpui::Menu>>,
    /// What is said of every terminal.
    pub says: RefCell<Says>,
    /// What was asked to be stopped and to go on, and why it wasn't stopped.
    pub suspended: RefCell<Vec<(bool, usize)>>,
    pub stays_up: RefCell<Option<String>>,
    /// What is told of a tab, while it is.
    pub info: RefCell<Option<WeakEntity<Page>>>,
    /// What wants a window of its own.
    pub takes: RefCell<Vec<Takes>>,
    pub wishes: Cell<Wishes>,
    /// How often a bell was heard.
    pub rung: Cell<usize>,
    /// What was to go to an agent.
    pub briefs: RefCell<Vec<overterm_agents::brief::Brief>>,
    /// Where the terminals go that go to a cluster.
    pub pins: RefCell<Vec<(EntityId, overterm_layout::SavedPin)>>,
}

impl Scripted {
    pub fn colored(dark: bool) -> Self {
        Self {
            settings: settings(dark),
            performed: RefCell::default(),
            busy: RefCell::default(),
            opened: RefCell::default(),
            agents: RefCell::default(),
            isolated: RefCell::default(),
            pressed: RefCell::default(),
            moments: RefCell::default(),
            fails: Cell::new(false),
            boards: Cell::new(&[]),
            told: Rc::default(),
            sidebar: RefCell::default(),
            aside: RefCell::default(),
            revealed: RefCell::default(),
            asked: RefCell::default(),
            gone: RefCell::default(),
            menus: Cell::new(Vec::new),
            says: RefCell::default(),
            suspended: RefCell::default(),
            stays_up: RefCell::default(),
            info: RefCell::default(),
            takes: RefCell::default(),
            wishes: Cell::default(),
            rung: Cell::default(),
            briefs: RefCell::default(),
            pins: RefCell::default(),
        }
    }
}

impl Host for Scripted {
    fn agent_is_at(&self, moment: Moment, agent: Agent, folder: &Path, _: &mut Context<Workspace>) {
        self.moments.borrow_mut().push((moment, agent, folder.to_owned()));
    }

    fn terminal(
        &self,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        self.opened.borrow_mut().push(directory);
        if self.fails.get() {
            return Err("There is no shell.".into());
        }
        TerminalPane::scripted(self.settings.clone(), window, cx).map_err(|it| it.to_string())
    }

    fn pinned_terminal(
        &self,
        directory: Option<PathBuf>,
        pin: overterm_layout::SavedPin,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        let pane = self.terminal(directory, window, cx)?;
        self.pins.borrow_mut().push((pane.entity_id(), pin));
        Ok(pane)
    }

    fn pin_of(&self, pane: &Entity<TerminalPane>, _: &App) -> Option<overterm_layout::SavedPin> {
        let pins = self.pins.borrow();
        pins.iter().find(|it| it.0 == pane.entity_id()).map(|it| it.1.clone())
    }

    fn new_agent(
        &self,
        agent: Agent,
        is_isolated: bool,
        directory: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        self.agents.borrow_mut().push((agent, directory.clone()));
        self.isolated.borrow_mut().push(is_isolated);
        self.terminal(directory, window, cx)
    }

    fn ask_agent(
        &self,
        brief: overterm_agents::brief::Brief,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
        self.briefs.borrow_mut().push(brief);
    }

    fn runs(&self, terminal: &Entity<TerminalPane>, _: &App) -> Runs {
        let busy = self.busy.borrow().contains(&terminal.entity_id());
        Box::new(move || busy)
    }

    fn file(&self, file: &Path, _: &mut Window, cx: &mut Context<Workspace>) -> Rc<dyn Item> {
        let focus = cx.focus_handle();
        Rc::new(Note {
            path: RefCell::new(file.to_owned()),
            view: cx.new(|_| Page(focus.clone())),
            focus,
            unsaved: Cell::new(false),
            text: Cell::new(0),
            may_close: Cell::new(false),
            asked: Cell::new(0),
            stays: Cell::new(None),
            moves: RefCell::default(),
        })
    }

    fn wishes(&self, _: &App) -> Wishes {
        self.wishes.get()
    }

    fn rings(&self, _: &Window) {
        self.rung.set(self.rung.get() + 1);
    }

    fn tell_checkout(&self, directory: PathBuf, tell: TellCheckout, _: &App) -> Task<()> {
        self.asked.borrow_mut().push((directory, tell));
        Task::ready(())
    }

    fn panels(&self, _: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let board = |about: &'static About, cx: &mut Context<Workspace>| {
            let focus = cx.focus_handle();
            let view = cx.new(|_| Page(focus.clone()));
            Rc::new(Board { about, view, focus, told: self.told.clone() }) as Rc<dyn Panel>
        };
        let panel = |about: &'static About| match about.id == TAB_LIST.id {
            true => Rc::new(TabList::new(cx)) as Rc<dyn Panel>,
            false => board(about, cx),
        };
        self.boards.get().iter().map(panel).collect()
    }

    fn says_of(&self, _: &Entity<TerminalPane>, _: &App) -> Says {
        self.says.borrow().clone()
    }

    fn word_pressed(&self, terminal: &Entity<TerminalPane>, word: &Word, _: &mut App) {
        self.pressed.borrow_mut().push((terminal.entity_id(), word.clone()));
    }

    fn word_lines(&self, _: &Entity<TerminalPane>, word: &Word, _: &App) -> Vec<Entry> {
        vec![MenuItem::new(format!("Of {}", word.word), |_, _| {}).into()]
    }

    fn can_suspend(&self) -> bool {
        true
    }

    fn suspend(&self, panes: Vec<Entity<TerminalPane>>, _: &mut App) -> Task<Result<(), String>> {
        self.suspended.borrow_mut().push((true, panes.len()));
        Task::ready(self.stays_up.borrow().clone().map_or(Ok(()), Err))
    }

    fn resume(&self, panes: Vec<Entity<TerminalPane>>, _: &mut App) {
        self.suspended.borrow_mut().push((false, panes.len()));
    }

    fn tab_info(&self, _: TabId, cx: &mut Context<Workspace>) -> Option<AnyView> {
        let focus = cx.focus_handle();
        let view = cx.new(|_| Page(focus));
        self.info.replace(Some(view.downgrade()));
        Some(view.into())
    }

    fn menus(&self) -> Vec<gpui::Menu> {
        (self.menus.get())()
    }

    fn sidebar(&self, _: &App) -> Sidebar {
        self.sidebar.borrow().clone()
    }

    fn aside(&self, _: &App) -> Aside {
        self.aside.borrow().clone()
    }

    fn keep_aside(&self, aside: &Aside, _: &mut App) {
        self.aside.replace(aside.clone());
    }

    fn keep_sidebar(&self, sidebar: &Sidebar, _: &mut App) {
        *self.sidebar.borrow_mut() = sidebar.clone();
    }

    fn window_goes(&self, window: &Workspace, _: &mut Context<Workspace>) {
        self.gone.borrow_mut().push(window.tabs().iter().count());
    }

    fn open_with(&self, takes: Takes, _: &Workspace, _: &mut App) {
        self.takes.borrow_mut().push(takes);
    }

    fn reveal(&self, path: &Path, _: &mut App) {
        self.revealed.borrow_mut().push(path.to_owned());
    }

    fn perform(&self, action: &Action, _: &Workspace, _: &mut App) {
        self.performed.borrow_mut().push(action.clone());
    }
}

pub(crate) struct Stage {
    pub cx: VisualTestContext,
    pub window: Entity<Workspace>,
    pub host: Rc<Scripted>,
}

impl Stage {
    /// A window with this many terminals, the last of them selected.
    pub fn new(cx: &mut TestAppContext, tabs: usize) -> Self {
        Self::with(Scripted::colored(true), cx, tabs)
    }

    pub fn with(host: Scripted, cx: &mut TestAppContext, tabs: usize) -> Self {
        let host = Rc::new(host);
        let panels: Vec<&'static About> = host.boards.get().iter().collect();
        cx.update(|cx| crate::bind_keys(&TerminalSettings::default().keybinds, &panels, cx));
        let window = cx.open_window(size(px(1000.), px(600.)), {
            let host = host.clone();
            move |window, cx| Workspace::new(host, TerminalSettings::default(), true, window, cx)
        });
        let root = window.root(cx).unwrap();
        let mut stage =
            Self { cx: VisualTestContext::from_window(*window, cx), window: root, host };
        stage.cx.update(|window, _| window.activate_window());
        for number in 1..=tabs {
            let id = stage.update(|it, window, cx| it.new_tab(window, cx));
            stage.title(id, &format!("tab {number}"));
        }
        stage.cx.run_until_parked();
        stage
    }

    pub fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let root = self.window.clone();
        let done = self.cx.update(|window, cx| root.update(cx, |it, cx| update(it, window, cx)));
        self.cx.run_until_parked();
        done
    }

    pub fn read<R>(&mut self, read: impl FnOnce(&Workspace, &App) -> R) -> R {
        let root = self.window.clone();
        self.cx.update(|_, cx| read(root.read(cx), cx))
    }

    /// The tabs in their order, by what they are called.
    pub fn titles(&mut self) -> Vec<String> {
        self.read(|it, _| it.tabs.iter().map(|it| it.title().to_owned()).collect())
    }

    pub fn ids(&mut self) -> Vec<TabId> {
        self.read(|it, _| it.tabs.iter().map(|it| it.id).collect())
    }

    pub fn selected(&mut self) -> String {
        self.read(|it, _| it.tabs.selected().map(|it| it.title().to_owned())).unwrap_or_default()
    }

    pub fn pane(&mut self, tab: TabId) -> Entity<TerminalPane> {
        self.read(|it, _| {
            let id = it.tabs.get(tab).unwrap().focused;
            it.panes[&id].terminal().unwrap().clone()
        })
    }

    pub fn pane_id(&mut self, tab: TabId) -> PaneId {
        self.read(|it, _| it.tabs.get(tab).unwrap().focused)
    }

    /// As a program in the tab writes it.
    pub fn feed(&mut self, tab: TabId, bytes: &str) {
        let pane = self.pane(tab);
        self.cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.feed(bytes.as_bytes(), window, cx));
        });
        self.cx.run_until_parked();
    }

    pub fn title(&mut self, tab: TabId, title: &str) {
        self.feed(tab, &format!("\x1b]2;{title}\x07"));
    }

    /// Something runs in the tab from now on.
    pub fn runs(&mut self, tab: TabId) {
        let pane = self.pane(tab).entity_id();
        self.host.busy.borrow_mut().push(pane);
    }

    pub fn place(&mut self, tab: TabId) -> Bounds<Pixels> {
        self.read(|it, _| it.places.get(tab)).expect("a tab that is drawn")
    }

    pub fn press(&mut self, at: Point<Pixels>, clicks: usize) {
        self.cx.simulate_event(MouseDownEvent {
            position: at,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: clicks,
            first_mouse: false,
        });
    }

    pub fn release(&mut self, at: Point<Pixels>, clicks: usize) {
        self.cx.simulate_event(MouseUpEvent {
            position: at,
            button: MouseButton::Left,
            modifiers: Modifiers::default(),
            click_count: clicks,
        });
    }

    pub fn move_to(&mut self, at: Point<Pixels>) {
        self.cx.simulate_event(MouseMoveEvent {
            position: at,
            pressed_button: Some(MouseButton::Left),
            modifiers: Modifiers::default(),
        });
    }

    pub fn click(&mut self, at: Point<Pixels>) {
        self.press(at, 1);
        self.release(at, 1);
    }

    /// The middle of a tab's name: away from its icon and its ×.
    pub fn name_of(&mut self, tab: TabId) -> Point<Pixels> {
        let place = self.place(tab);
        point(place.left() + px(12.0), place.center().y)
    }

    pub fn close(&mut self, tab: TabId) {
        self.update(|it, window, cx| it.close_tabs(vec![tab], window, cx));
    }

    /// The question that stands: what it asks, and what it says below.
    pub fn question(&mut self) -> Option<(String, String)> {
        self.cx.pending_prompt()
    }

    /// Keys let go of too: a button is pushed by that.
    pub fn push(&mut self, keys: &'static str) {
        for key in keys.split(' ') {
            self.cx.simulate_keystrokes(key);
            let keystroke = Keystroke::parse(key).unwrap();
            self.cx.simulate_event(KeyUpEvent { keystroke });
        }
    }

    pub fn answer(&mut self, answer: &str) {
        self.cx.simulate_prompt_answer(answer);
        self.cx.run_until_parked();
    }

    pub fn note(&mut self, path: &str) -> Rc<dyn Item> {
        let path = Path::new(path).to_owned();
        self.update(|it, window, cx| it.open_file(&path, window, cx))
    }

    pub fn is_closed(&mut self) -> bool {
        self.cx.windows().is_empty()
    }

    /// What the open menu offers.
    pub fn menu(&mut self) -> Vec<String> {
        self.read(|it, cx| it.menu().map(|it| it.read(cx).labels()).unwrap_or_default())
    }

    /// Chooses a line of the open menu.
    pub fn choose(&mut self, label: &str) {
        let menu = self.read(|it, _| it.menu().cloned()).expect("a menu that is open");
        self.cx.update(|window, cx| menu.update(cx, |menu, cx| menu.press(label, window, cx)));
        self.cx.run_until_parked();
    }
}

pub(crate) fn note(item: &Rc<dyn Item>) -> &Note {
    item.as_any().downcast_ref().unwrap()
}
