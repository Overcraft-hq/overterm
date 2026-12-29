//! The page over a made-up computer.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{
    AppContext as _, Entity, EntityId, Modifiers, MouseButton, Task, TestAppContext,
    VisualTestContext, WeakEntity, point, px, size,
};
use overterm_activity::context::{Context, Pane, Tab, TabId, Title};
use overterm_activity::list::{Grouping, Item, Scope};
use overterm_activity::made::{Bullets, Computer, Program};
use overterm_activity::meters::{Core, Counters};
use overterm_activity::page::{Section, Summary, thousands};
use overterm_activity::ports::{Container, PortOwner};
use overterm_activity::process::{Id, Os};
use overterm_activity::sampler::Sampler;
use overterm_activity::signals::{Signals, Started};
use overterm_info::Readings;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{App, Platform};
use overterm_terminal::TerminalPane;
use overterm_window::{ChromeTheme, Tone, Workspace};

use crate::hands::{Hands, Room};
use crate::head::{counts, why_empty};
use crate::holding::Holding;
use crate::keys::KEYS;
use crate::making::At;
use crate::page::{ActivityPage, Wishes};
use crate::reads::Reads;
use crate::side::bars;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;
mod pills;

mod asking;
mod closer;
mod earlier;
mod ended;
mod errands;
mod filters;
mod leading;
mod leaving;
mod left;
mod left_behind;
mod links;
mod switcher;
mod verbs;
mod watching;

pub fn theme(dark: bool) -> ChromeTheme {
    let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    if dark { ChromeTheme::of(ground, text) } else { ChromeTheme::of(Tone::WHITE, ground) }
}

pub fn counters() -> Counters {
    let core = |busy| Core { busy, all: 1_000 };
    Counters {
        cores: vec![core(120), core(300), core(40), core(10)],
        kinds: Some((2, 2)),
        memory: 32 << 30,
        app: 14 << 30,
        wired: Some(3 << 30),
        compressed: Some(1 << 30),
        cached: 9 << 30,
        load: Some([2.1, 1.8, 1.2]),
        up: Some(Duration::from_secs(302_400)),
        ..Counters::default()
    }
}

/// Overterm with two tabs in two checkouts, an agent in one of them, a server
/// left behind by a tab that is closed, an app, and what isn't this user's.
pub fn computer() -> (Computer, Context) {
    let computer = Computer::new(Os::Mac);
    let add = |it: Program| computer.add(it);
    add(Program::new(1, 0, "init").root());
    add(Program::new(1_000, 1, "Overterm").memory(180 << 20));
    let one = add(Program::new(1_100, 1_000, "zsh").on(3).memory(6 << 20));
    let two = add(Program::new(1_200, 1_000, "zsh").on(4).memory(6 << 20));
    let shop = "/home/ann/work/shop";
    let npm = Program::new(1_101, 1_100, "npm").on(3).words("npm run dev --token s3cret");
    add(npm.folder(shop).memory(70 << 20));
    let server = Program::new(1_102, 1_101, "node").on(3).words("node vite.js --host 127.0.0.1");
    add(server.folder(shop).memory(310 << 20).listens("127.0.0.1", 5_173));
    add(Program::new(1_201, 1_200, "claude").on(4).memory(410 << 20));
    add(Program::new(1_202, 1_201, "cargo").on(4).memory(520 << 20));
    let worker = Program::new(1_300, 1, "worker").tag("pane-b").memory(24 << 20);
    add(worker.listens("0.0.0.0", 8_080));
    add(Program::new(1_400, 1, "Notes").path("/Applications/Notes.app/Contents/MacOS/Notes"));
    add(Program::new(200, 1, "mds_stores").root().memory(90 << 20));
    computer.set_counters(counters());

    let mut context = Context::new(1_000);
    let tab = |id, title, checkout: &str, branch: &str| Tab {
        checkout: Some(format!("/home/ann/work/{checkout}")),
        branch: Some(branch.into()),
        repository: Some(checkout.into()),
        ..Tab::new(TabId(id), Title::masked(title, &Bullets))
    };
    context.tabs = vec![tab(7, "web", "shop", "main"), tab(8, "prices", "ledger", "fix/prices")];
    let pane = |tag: &str, tab, root: Id| Pane {
        tag: tag.into(),
        tab: TabId(tab),
        root: Some(root),
        terminal: None,
    };
    context.panes = vec![pane("pane-a", 7, one), pane("pane-b", 8, two)];
    (computer, context)
}

/// Each with the tab it is of.
type Addresses = Rc<RefCell<Vec<(String, Option<TabId>)>>>;

/// The app's side of a verb: a made-up computer's signals, and what was typed.
#[derive(Clone)]
pub struct Made {
    pub signals: Arc<Signals>,
    /// Of a terminal, by its entity.
    pub tags: Rc<RefCell<HashMap<EntityId, Arc<str>>>>,
    pub typed: Rc<RefCell<Vec<(String, bool)>>>,
    /// The forwards, by their processes.
    pub stopped: Rc<RefCell<Vec<u32>>>,
    pub containers: Rc<RefCell<Vec<Container>>>,
    /// Whether they are followed, and their use.
    pub follows: Rc<Cell<(bool, bool)>>,
    /// The addresses that weren't for the default browser, and those of requests.
    pub opened: Addresses,
    pub requests: Addresses,
    pub room: Rc<RefCell<Option<Room>>>,
    pub led_to_disk: Rc<Cell<usize>>,
    pub reserved: Rc<RefCell<Option<String>>>,
}

impl Made {
    pub fn of(signals: Signals) -> Self {
        Self {
            signals: Arc::new(signals),
            tags: Rc::default(),
            typed: Rc::default(),
            stopped: Rc::default(),
            containers: Rc::default(),
            follows: Rc::default(),
            opened: Rc::default(),
            requests: Rc::default(),
            room: Rc::default(),
            led_to_disk: Rc::default(),
            reserved: Rc::default(),
        }
    }

    pub fn over(computer: &Computer, context: &Context) -> Self {
        let context = context.clone();
        let started = move || Started::of(&context, HashSet::new());
        Self::of(Signals::made(computer, 1_000, started, false))
    }
}

impl Hands for Made {
    fn signals(&self, _: &gpui::App) -> Arc<Signals> {
        self.signals.clone()
    }

    fn tag(&self, terminal: &Entity<TerminalPane>, _: &gpui::App) -> Option<Arc<str>> {
        self.tags.borrow().get(&terminal.entity_id()).cloned()
    }

    fn type_in_new_tab(
        &self,
        line: String,
        is_run: bool,
        _: &mut Workspace,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Workspace>,
    ) {
        self.typed.borrow_mut().push((line, is_run));
    }

    fn stop_forward(&self, pid: u32, _: &mut gpui::App) -> bool {
        self.stopped.borrow_mut().push(pid);
        true
    }

    fn containers(&self, _: &gpui::App) -> Vec<Container> {
        self.containers.borrow().clone()
    }

    fn follow_containers(&self, _: EntityId, is_shown: bool, reads_use: bool, _: &mut gpui::App) {
        self.follows.set((is_shown, reads_use));
    }

    fn may_stop_container(&self, name: &str, _: &gpui::App) -> Result<Option<String>, String> {
        match name {
            "kept" => Err("prod is read-only".to_owned()),
            _ => Ok(Some("PRODUCTION prod".to_owned())),
        }
    }

    fn stop_container(&self, name: &str, _: &mut gpui::App) -> Task<Result<(), String>> {
        self.containers.borrow_mut().retain(|it| it.name != name);
        Task::ready(Ok(()))
    }

    fn disconnect(&self, pid: u32, _: &mut gpui::App) -> Result<(), String> {
        self.stopped.borrow_mut().push(pid);
        Ok(())
    }

    fn show_owner(&self, _: &PortOwner, _: &mut gpui::Window, _: &mut gpui::App) {}

    fn open(&self, url: &str, tab: Option<TabId>, cx: &mut gpui::App) {
        self.opened.borrow_mut().push((url.to_owned(), tab));
        cx.open_url(url);
    }

    fn has_requests(&self, _: &gpui::App) -> bool {
        true
    }

    fn request(&self, url: &str, tab: Option<TabId>, _: &mut gpui::App) {
        self.requests.borrow_mut().push((url.to_owned(), tab));
    }

    fn room(&self, _: &gpui::App) -> Option<Room> {
        self.room.borrow().clone()
    }

    fn reserved_ports(&self, _: &gpui::App) -> Option<String> {
        self.reserved.borrow().clone()
    }

    fn show_disk(&self, _: &mut gpui::Window, _: &mut gpui::App) {
        self.led_to_disk.set(self.led_to_disk.get() + 1);
    }
}

/// With nothing of the person's: no other program is asked.
pub fn reads(readings: Entity<Readings>, hands: Made, cx: &mut gpui::App) -> Reads {
    let platform = Platform::isolated(App::PREVIEW).unwrap();
    let holding = cx.new(|_| Holding::default());
    let processes = Processes::new(Guard::Nobody).unwrap();
    Reads::new(readings, hands, holding, &platform, &processes, cx)
}

struct Stage<'a> {
    page: Entity<ActivityPage>,
    readings: Entity<Readings>,
    computer: Computer,
    cx: &'a mut VisualTestContext,
}

fn open(cx: &mut TestAppContext) -> Stage<'_> {
    let (computer, context) = computer();
    // A reading is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
    let hands = Made::over(&computer, &context);
    readings.read_with(cx, |it, _| it.sampler().set_context(context));
    let reads = cx.update(|cx| reads(readings.clone(), hands, cx));
    let (page, cx) = cx.add_window_view(|window, cx| {
        let wishes =
            |_: &gpui::App| Wishes { every: Duration::from_millis(250), ..Wishes::default() };
        let nowhere = WeakEntity::new_invalid();
        let mut page = ActivityPage::new(reads, nowhere, Rc::new(wishes), window, cx);
        page.apply(&theme(true), cx);
        page
    });
    cx.simulate_resize(size(px(1_200.0), px(760.0)));
    let mut stage = Stage { page, readings, computer, cx };
    stage.page.update_in(stage.cx, |it, window, cx| {
        window.focus(&it.focus, cx);
        it.set_shown(true, cx);
    });
    stage.until(|it| !it.names().is_empty());
    stage
}

impl Stage<'_> {
    fn until(&mut self, mut is_so: impl FnMut(&mut Self) -> bool) {
        let begun = std::time::Instant::now();
        while !is_so(self) {
            assert!(begun.elapsed().as_secs() < 20, "in vain");
            std::thread::sleep(Duration::from_millis(5));
            self.cx.run_until_parked();
        }
    }

    fn read<R>(&mut self, read: impl FnOnce(&ActivityPage) -> R) -> R {
        self.page.read_with(self.cx, |it, _| read(it))
    }

    /// The rows as they stand, headings with their signs.
    fn names(&mut self) -> Vec<String> {
        self.read(|it| it.items().iter().map(name).collect())
    }

    fn press(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn said(&mut self) -> Option<String> {
        self.read(|it| it.said.clone())
    }

    fn chosen(&mut self) -> Vec<u32> {
        self.read(|it| it.chosen().into_iter().map(|it| it.pid).collect())
    }

    fn choose(&mut self, name: &str) {
        self.page.update(self.cx, |it, cx| {
            let at = it.items().iter().find(|it| self::name(it) == name).expect(name);
            let name = At::Item(at.name());
            it.part_mut().listing.chosen.one(name);
            it.chose_another(cx);
        });
    }

    fn number(&mut self) -> u64 {
        self.readings.read_with(self.cx, |it, _| it.sampler().latest().map_or(0, |it| it.number))
    }
}

fn name(item: &Item) -> String {
    match item {
        Item::Group(it) => format!("{} {}", if it.is_folded { "+" } else { "-" }, it.title),
        Item::Process(it) => format!("{}{}", "  ".repeat(it.depth), it.row.name()),
        Item::Container(it) => it.name.clone(),
        Item::More { count, .. } => format!("{count} more"),
    }
}

#[gpui::test]
fn it_reads_only_while_it_shows(cx: &mut TestAppContext) {
    let mut it = open(cx);
    let names = it.names();
    assert_eq!(names[0], "- shop · main");
    for name in ["    zsh", "      npm", "        node", "      claude", "        cargo"] {
        assert!(names.iter().any(|it| it == name), "{name} in {names:#?}");
    }
    let before = it.number();
    it.until(|it| it.number() > before + 1);
    // Off screen: nothing is read, and nothing of it is kept.
    it.page.update(it.cx, |it, cx| it.set_shown(false, cx));
    it.cx.run_until_parked();
    assert!(it.read(|it| it.shown.is_none() && it.made().is_none()));
    let last = it.number();
    std::thread::sleep(Duration::from_millis(900));
    it.cx.run_until_parked();
    assert!(it.number() <= last + 1, "it is read on and on");
    // Paused neither, but what was read stays.
    it.page.update(it.cx, |it, cx| it.set_shown(true, cx));
    it.until(|it| !it.names().is_empty());
    it.press("shift-z");
    let last = it.number();
    std::thread::sleep(Duration::from_millis(900));
    it.cx.run_until_parked();
    assert!(it.number() <= last + 1 && !it.names().is_empty());
}

#[gpui::test]
fn it_is_arranged_by_keys(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.press("t");
    it.until(|it| it.names().iter().any(|it| it == "    node"));
    it.press("t");
    it.until(|it| it.names().iter().any(|it| it == "        node"));
    it.press("shift-g");
    assert_eq!(it.read(|it| it.grouping), Grouping::Tab);
    it.until(|it| it.names()[0] == "- “web”");
    for _ in 0..4 {
        it.press("shift-g");
    }
    // No heading at all.
    it.until(|it| it.names().iter().all(|it| !it.starts_with(['+', '-'])));
    it.press("shift-n");
    it.until(|it| it.names()[0].trim() == "init");
    it.press("shift-g u");
    it.until(|it| it.names().iter().all(|it| !it.contains("mds_stores")));
    assert!(!it.read(|it| it.everyone));
}

/// A heading is reached by the keys and folds as a process does.
#[gpui::test]
fn it_folds_and_stays_folded(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.choose("- shop · main");
    it.press("left");
    it.until(|it| it.names()[0] == "+ shop · main" && it.names()[1].starts_with("- ledger"));
    let before = it.number();
    it.until(|it| it.number() > before + 1);
    assert_eq!(it.names()[0], "+ shop · main");
    it.press("right");
    it.until(|it| it.names()[0] == "- shop · main");
    it.choose("      npm");
    it.press("left");
    it.until(|it| !it.names().iter().any(|it| it.trim() == "node"));
    assert_eq!(it.chosen(), [1_101]);
}

#[gpui::test]
fn a_filter_shows_what_a_match_runs_under(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.press("/");
    it.cx.simulate_input("name:node");
    it.until(|it| it.names().len() == 5);
    let names = it.names();
    assert_eq!(names[2..], ["    zsh", "      npm", "        node"]);
    // Its letters are the filter's, and no key's.
    assert!(it.read(|it| it.is_tree && it.said.is_none()));
    it.press("enter t");
    it.until(|it| it.names().len() == 3);
    it.press("/ escape");
    it.until(|it| it.names().len() > 5);
    assert!(it.read(|it| it.part().filter.is_empty()));
}

#[gpui::test]
fn a_colon_names_a_section_and_its_filter(cx: &mut TestAppContext) {
    let mut it = open(cx);
    let section = |it: &mut Stage<'_>| it.read(|it| it.section);
    let filter = |it: &mut Stage<'_>| it.read(|it| it.part().filter.clone());
    it.press(":");
    it.cx.simulate_input("li port:3000");
    // A word that isn't whole, with something after it, is no section's.
    it.press("enter");
    assert_eq!(section(&mut it), Section::Processes);
    let problem = it.read(|it| it.bar.as_ref().unwrap().0.clone());
    let problem = problem.read_with(it.cx, |it, _| it.problem().map(str::to_owned));
    let names = "processes, listening, leftbehind";
    assert_eq!(problem.unwrap(), format!("No section called li — {names}"));
    it.press("escape :");
    it.cx.simulate_input("li");
    it.press("tab");
    it.cx.simulate_input("port:3000");
    it.press("enter");
    assert_eq!((section(&mut it), &*filter(&mut it)), (Section::Listening, "port:3000"));
    assert!(it.read(|it| it.bar.is_none()));
    // Return completes it, the arrows walk among those it may be.
    it.press(": down down enter");
    assert!(it.read(|it| it.bar.is_some()), "nothing was typed");
    it.press("tab enter");
    assert_eq!(section(&mut it), Section::LeftBehind);
    it.press(":");
    it.cx.simulate_input("/name:x");
    it.press("enter");
    assert_eq!((section(&mut it), &*filter(&mut it)), (Section::LeftBehind, "name:x"));
    // The keyboard is the page's again.
    it.press("1");
    assert_eq!((section(&mut it), &*filter(&mut it)), (Section::Processes, ""));
    it.press(": escape 2");
    assert_eq!(section(&mut it), Section::Listening);
}

/// Sorted by what each uses, the rows would move from under the pointer.
#[gpui::test]
fn the_order_is_held_while_it_is_worked(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.press("shift-g shift-g shift-g shift-g shift-g t shift-m");
    let largest = |it: &mut Stage<'_>| it.names()[0].clone();
    it.until(|it| largest(it) == "cargo");
    let on = point(px(500.0), px(200.0));
    it.cx.simulate_mouse_down(on, MouseButton::Left, Modifiers::none());
    it.computer.update(1_201, |it| it.usage.as_mut().unwrap().memory = 900 << 20);
    it.until(|it| it.read(|it| it.is_held()));
    let says = |it: &ActivityPage| {
        let rows = &it.page().unwrap().rows;
        rows.iter().find(|it| it.id().pid == 1_201).unwrap().memory()
    };
    // What it says is new, where it stands is not.
    it.until(|it| it.read(says) == Some(900 << 20));
    assert_eq!(largest(&mut it), "cargo");
    // What the person asks for is done all the same.
    it.press("shift-i shift-i");
    it.until(|it| largest(it) == "claude");
    it.cx.simulate_mouse_up(on, MouseButton::Left, Modifiers::none());
}

#[gpui::test]
fn a_process_is_found_wherever_it_is(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.choose("      npm");
    it.press("left");
    it.choose("- shop · main");
    it.press("left");
    it.until(|it| it.names()[0].starts_with('+'));
    it.press("/");
    it.cx.simulate_input("nothing at all");
    it.until(|it| it.names().is_empty());
    let node = it.read(|it| it.census_id(1_102));
    it.page.update(it.cx, |it, cx| it.reveal(node, cx));
    it.until(|it| it.chosen() == [1_102]);
    // It stays there with the next reading.
    let before = it.number();
    it.until(|it| it.number() > before + 1);
    assert_eq!(it.chosen(), [1_102]);
    assert!(it.names().iter().any(|it| it.trim() == "node"));
}

#[gpui::test]
fn a_scope_is_narrowed_and_widened(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.choose("        node");
    it.press("[");
    it.until(|it| it.names().iter().all(|it| !it.contains("Your apps")));
    it.press("[ [");
    assert_eq!(it.read(|it| it.part().scope.clone()), Scope::Tab(TabId(7)));
    assert_eq!(it.read(|it| it.scope_title()).as_deref(), Some("“web”"));
    it.until(|it| it.names().iter().all(|it| !it.contains("claude")));
    it.press("[");
    assert_eq!(it.said().as_deref(), Some("There is nothing narrower"));
    it.press("]");
    assert_eq!(it.read(|it| it.scope_title()).as_deref(), Some("shop"));
    it.press("] ]");
    assert_eq!(it.read(|it| it.scope_title()), None);
}

/// Never silence: a key that can't do its work now says why.
#[gpui::test]
fn a_key_that_cant_says_why(cx: &mut TestAppContext) {
    let mut it = open(cx);
    let mut after = |keys: &str| {
        it.press(keys);
        it.said().unwrap_or_default()
    };
    assert_eq!(after("g"), "Select a row first");
    assert_eq!(after("c"), "c shows connections in Listening (2)");
    assert_eq!(after("2 t"), "t arranges Processes (1): Listening lists ports");
    assert!(after("shift-p").starts_with("Listening sorts by its column headers"));
    assert_eq!(after("3 shift-g"), "G arranges Processes (1): Left Behind is grouped by checkout");
    // Until the next key.
    assert_eq!(after("1"), "");
    let is_one = |sign: &str| KEYS.iter().filter(|it| it.sign == sign).count() == 1;
    assert!(KEYS.iter().all(|it| is_one(it.sign)), "a sign is two keys");
}

#[gpui::test]
fn the_other_lists(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.press("2");
    it.until(|it| it.read(|it| it.made().is_some()));
    let ports = |it: &ActivityPage| -> Vec<u16> {
        it.page().unwrap().ports.iter().map(|it| it.port).collect()
    };
    assert_eq!(it.read(ports), [5_173, 8_080]);
    it.press("down");
    assert_eq!(it.chosen(), [1_102]);
    // From a port to its process.
    it.press("g");
    it.until(|it| it.read(|it| it.section == Section::Processes) && it.chosen() == [1_102]);
    // Each has a filter of its own.
    it.press("/");
    it.cx.simulate_input("node");
    it.press("enter 3");
    assert!(it.read(|it| it.part().filter.is_empty()));
    it.press("1");
    assert_eq!(it.read(|it| it.part().filter.clone()), "node");
}

#[gpui::test]
fn the_keys_are_shown_and_put_away(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.press("?");
    assert!(it.read(|it| it.shows_keys));
    it.press("escape");
    assert!(!it.read(|it| it.shows_keys));
}

/// The rows are copied as they are shown, secrets hidden.
#[gpui::test]
fn rows_are_text_without_a_secret(cx: &mut TestAppContext) {
    let mut it = open(cx);
    it.choose("      npm");
    let text = it.read(|it| it.text_of_chosen());
    assert!(text.starts_with("npm\t1101\t") && !text.contains("s3cret"), "{text}");
}

/// Turned off, the page reads nothing and says so.
#[gpui::test]
fn it_is_off(cx: &mut TestAppContext) {
    let (computer, context) = computer();
    cx.executor().allow_parking();
    let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
    let hands = Made::over(&computer, &context);
    let reads = cx.update(|cx| reads(readings.clone(), hands, cx));
    let (page, cx) = cx.add_window_view(|window, cx| {
        let off = |_: &gpui::App| Wishes { is_on: false, ..Wishes::default() };
        ActivityPage::new(reads, WeakEntity::new_invalid(), Rc::new(off), window, cx)
    });
    page.update(cx, |it, cx| it.set_shown(true, cx));
    std::thread::sleep(Duration::from_millis(200));
    cx.run_until_parked();
    assert!(readings.read_with(cx, |it, _| it.sampler().latest().is_none()));
}

#[test]
fn what_is_counted() {
    assert_eq!(
        [7, 999, 1_000, 10_666, 1_234_567].map(thousands).join(" "),
        "7 999 1,000 10,666 1,234,567"
    );
    let summary = Summary { processes: 1_297, own: 864, listening: 23, ..Summary::default() };
    assert_eq!(counts(&summary, 0), "1,297 processes · 864 yours · 23 listening");
    let summary = Summary { zombies: 2, ..summary };
    let said = "1,297 processes · 864 yours · 23 listening · 2 zombies · 3 ended in 15 min";
    assert_eq!(counts(&summary, 3), said);
    // Of a computer with more cores than there is room for, the busiest of each few.
    assert_eq!(bars(&[0.1, 0.9, 0.2, 0.3, 0.4], 3), [0.9, 0.3, 0.4]);
    assert_eq!(bars(&[], 3), Vec::<f64>::new());
}

#[test]
fn an_empty_list_says_why() {
    let say = |section, filter, scope, everyone| why_empty(section, filter, &scope, everyone);
    let all = Scope::Computer;
    assert_eq!(say(Section::Listening, " x ", all.clone(), true), "Nothing matches “x”.");
    assert_eq!(
        say(Section::Processes, "", Scope::AllTabs, false),
        "No process of yours runs here."
    );
    assert!(say(Section::LeftBehind, "", all, true).starts_with("Nothing was left behind"));
}

/// A shell is of its tab, as what runs in it.
#[gpui::test]
fn a_shell_says_its_tab(cx: &mut TestAppContext) {
    let mut it = open(cx);
    let place = |it: &ActivityPage| {
        let rows = &it.page().unwrap().rows;
        rows.iter().find(|it| it.id().pid == 1_100).unwrap().place.clone()
    };
    assert_eq!(it.read(place), "“web” · shop");
}
