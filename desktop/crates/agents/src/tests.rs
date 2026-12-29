//! Windows whose terminals have no programs, on a made-up computer whose agents write
//! their logs into a folder of the test's own.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, EntityId, Modifiers, MouseButton, SharedString, Task, TestAppContext,
    VisualTestContext, Window, WindowHandle, px, size,
};
use jiff::Timestamp;
use overterm_activity::context::{self, Pane, Tab, Title};
use overterm_activity::made::{Bullets, Computer, Program};
use overterm_activity::process::Os;
use overterm_activity::sampler::Sampler;
use overterm_agents::card::{Agent, Card};
use overterm_agents::conversations::Listed;
use overterm_info::{Logs, Readings};
use overterm_layout::TabId;
use overterm_tasks::Task as Begun;
use overterm_tasks_view::{Does, Measured, Read, Source as TaskSource};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};
use serde_json::{Value, json};

use crate::cards::{Cards, Shows, Source};
use crate::page::{AGENTS, Agents, Page, Reads};
use crate::reader::Reader;
use crate::sessions::{self, List, Lists};
use crate::transcript::Transcript;

mod earlier;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

/// A folder that a terminal can be in: on Windows none is whole without its drive.
fn work(name: &str) -> String {
    let drive = if cfg!(windows) { "C:" } else { "" };
    format!("{drive}/work/{name}")
}

/// What a shell prints when it is in that folder.
fn goes_to(name: &str) -> String {
    format!("\x1b]7;file:///{}\x07", work(name).trim_start_matches('/'))
}

/// The tasks that were kept: two, one of them without a tab.
struct Kept;

impl TaskSource for Kept {
    fn read(&self, _: Option<PathBuf>, _: Vec<PathBuf>, _: &mut App) -> Task<Read> {
        let at = Timestamp::from_second(1_790_000_000).unwrap();
        let task = |name: &str, text: &str| {
            let (folder, branch) = (work(name), format!("feat/{name}"));
            let mut it = Begun::new(folder, work("shop"), branch, at);
            (it.text, it.agent) = (text.into(), Some(Agent::Claude));
            it
        };
        let tasks =
            vec![task("shop-cart", "Give the cart a total"), task("shop-tax", "Tax by country")];
        Task::ready(Read { tasks, ..Read::default() })
    }

    fn measure(&self, _: Vec<Begun>, _: bool, _: &mut App) -> Task<HashMap<PathBuf, Measured>> {
        Task::ready(HashMap::new())
    }

    fn does(&self, _: Does, _: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>) {}
}

/// Its terminals have the names `pane-1`, `pane-2` and so on, as they were opened.
#[derive(Default)]
struct Names {
    tags: RefCell<HashMap<EntityId, Arc<str>>>,
    left: RefCell<HashMap<TabId, usize>>,
    shown: RefCell<Vec<Shows>>,
    /// Of the earlier conversations: the tab that one has, what was asked to go on, and
    /// how often they were read.
    runs: RefCell<HashMap<String, TabId>>,
    goes: RefCell<Vec<(String, bool)>>,
    reads: Cell<usize>,
    is_off: Cell<bool>,
}

struct Told(Rc<Names>);

impl Source for Told {
    fn tag(&self, terminal: &Entity<TerminalPane>, _: &App) -> Option<Arc<str>> {
        self.0.tags.borrow().get(&terminal.entity_id()).cloned()
    }

    fn status(&self, terminal: &Entity<TerminalPane>, cx: &App) -> Option<SharedString> {
        let is_first = self.tag(terminal, cx).is_some_and(|it| &*it == "pane-1");
        is_first.then(|| "Its agent says: “Half of the tests pass” · 3 min ago".into())
    }

    fn left_behind(&self, tab: TabId, _: &App) -> usize {
        self.0.left.borrow().get(&tab).copied().unwrap_or(0)
    }

    fn has_activity(&self, _: &App) -> bool {
        true
    }

    fn has_notes(&self, _: &App) -> bool {
        true
    }

    fn shows(&self, what: Shows, _: &mut Window, _: &mut App) {
        self.0.shown.borrow_mut().push(what);
    }
}

/// Of a repository with two worktrees.
struct Kepts(Rc<Names>, Reader);

impl Lists for Kepts {
    fn is_on(&self, _: &App) -> bool {
        !self.0.is_off.get()
    }

    fn read(
        &self,
        _: PathBuf,
        most: usize,
        stop: Arc<AtomicBool>,
        cx: &mut App,
    ) -> Task<sessions::Read> {
        self.0.reads.set(self.0.reads.get() + 1);
        let (reader, runs) = (self.1.clone(), self.0.runs.borrow().clone());
        cx.background_executor().spawn(async move {
            let places = ["/work/shop", "/work/shop-cart"];
            let listing = reader.list(&places.map(str::to_owned), most, &stop);
            let of = listing.conversations.iter().map(|it| runs.get(&it.id).copied());
            let tabs = of.collect();
            let places = places.map(PathBuf::from).to_vec();
            sessions::Read { name: "shop".into(), places, listing, tabs }
        })
    }

    fn goes_on(&self, it: Listed, in_new_tab: bool, _: &mut Window, _: &mut App) {
        self.0.goes.borrow_mut().push((it.id, in_new_tab));
    }
}

/// What the window asks of the app, with nothing of it but the page.
struct Scripted {
    settings: TerminalSettings,
    names: Rc<Names>,
    readings: Entity<Readings>,
    logs: Logs,
    page: RefCell<Option<Entity<Page>>>,
    reader: Reader,
    earlier: RefCell<Option<(Entity<List>, Entity<Transcript>)>>,
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        let settings = self.settings.clone();
        let made = TerminalPane::scripted(settings, window, cx).map_err(|it| it.to_string())?;
        let mut tags = self.names.tags.borrow_mut();
        let name = format!("pane-{}", tags.len() + 1).into();
        tags.insert(made.entity_id(), name);
        Ok(made)
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let (board, _) = overterm_tasks_view::panels(Rc::new(Kept), cx);
        let reads = Reads {
            readings: self.readings.clone(),
            logs: self.logs.clone(),
            source: Rc::new(Told(self.names.clone())),
        };
        let page = Agents::new(reads, board, cx);
        self.page.replace(Some(page.0.clone()));
        let lists = Rc::new(Kepts(self.names.clone(), self.reader.clone()));
        let (list, session) = sessions::earlier(lists, window, cx);
        self.earlier.replace(Some((list.0.clone(), session.0.clone())));
        vec![Rc::new(page), Rc::new(list), Rc::new(session)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

/// A folder in place of the person's: nothing of theirs is read.
struct Home(tempfile::TempDir);

impl Home {
    fn write(&self, path: &str, lines: &[Value]) {
        let path = self.0.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        let lines: String = lines.iter().map(|it| format!("{it}\n")).collect();
        std::fs::write(path, lines).unwrap();
    }

    /// The Claude Code that is this process has this conversation.
    fn claude(&self, pid: u32, session: &str, folder: &str, lines: &[Value]) {
        let runs = json!({"pid": pid, "sessionId": session, "cwd": folder});
        self.write(&format!(".claude/sessions/{pid}.json"), &[runs]);
        let project = folder.replace(['/', '.'], "-");
        self.write(&format!(".claude/projects/{project}/{session}.jsonl"), lines);
    }

    fn codex(&self, name: &str, folder: &str, request: &str) {
        let at = "2026-12-28T09:00:00.000Z";
        let meta = json!({"id": name, "timestamp": at, "cwd": folder});
        let asked = json!({"type": "user_message", "message": request});
        let lines = [
            json!({"timestamp": at, "type": "session_meta", "payload": meta}),
            json!({"timestamp": at, "type": "event_msg", "payload": asked}),
        ];
        let rollout = format!("rollout-2026-12-28T09-00-00-{name}.jsonl");
        self.write(&format!(".codex/sessions/2026/12/28/{rollout}"), &lines);
    }
}

fn typed(text: &str) -> Value {
    json!({"parentUuid": null, "isSidechain": false, "type": "user",
        "message": {"role": "user", "content": text}, "timestamp": "2026-12-28T09:00:00.000Z"})
}

fn answer(part: Value) -> Value {
    json!({"parentUuid": "a", "isSidechain": false, "type": "assistant",
        "message": {"model": "claude-opus-5-6", "content": [part]},
        "timestamp": "2026-12-28T09:01:00.000Z"})
}

/// Four agents and a shell, each in its tab: two Claude Codes, of which the first works
/// and the second asks; two Codexes in one folder.
fn computer(home: &Home) -> (Computer, context::Context) {
    let computer = Computer::new(Os::Mac);
    computer.add(Program::new(1, 0, "init").root());
    computer.add(Program::new(1_000, 1, "Overterm"));
    let mut context = context::Context::new(1_000);
    let agents = [
        Some(("claude", "/work/shop-cart")),
        Some(("claude", "/work/api")),
        Some(("codex", "/work/site")),
        Some(("codex", "/work/site")),
        None,
    ];
    for (at, runs) in (1..).zip(agents) {
        let shell = 1_000 + at * 100;
        let root = computer.add(Program::new(shell, 1_000, "zsh").on(at.into()));
        if let Some((name, folder)) = runs {
            let agent = Program::new(shell + 1, shell, name).on(at.into()).memory(300 << 20);
            computer.add(agent.folder(folder));
        }
        let id = context::TabId(at.into());
        context.tabs.push(Tab::new(id, Title::masked("a tab", &Bullets)));
        let tag = format!("pane-{at}").into();
        context.panes.push(Pane { tag, tab: id, root: Some(root), terminal: None });
    }
    let server = Program::new(1_102, 1_101, "node").on(1).memory(80 << 20);
    computer.add(server.listens("127.0.0.1", 5_173));
    let title = json!({"type": "ai-title", "aiTitle": "A total for the cart"});
    let tool =
        json!({"type": "tool_use", "id": "1", "name": "Bash", "input": {"command": "make test"}});
    let said = answer(json!({"type": "text", "text": "The **total** is there.\nNow the tests."}));
    let lines = [title, typed("add the total, and test it"), said, answer(tool)];
    home.claude(1_101, "0b1c-1", "/work/shop-cart", &lines);
    let lines = [typed("clean the build"), answer(json!({"type": "text", "text": "On it."}))];
    home.claude(1_201, "0b1c-2", "/work/api", &lines);
    home.codex("one", "/work/site", "write the page about prices");
    (computer, context)
}

fn claude_asks(about: &[&str], columns: usize) -> String {
    let about: String = about.iter().map(|it| format!("   {it}\r\n")).collect();
    let across = "─".repeat(columns);
    format!(
        "\x1b[2J\x1b[H{across}\r\n Bash command\r\n\r\n{about}\r\n Do you want to proceed?\r\n \
         ❯ 1. Yes\r\n   2. Yes, and don't ask again for this\r\n   3. No, tell Claude what to \
         do instead\r\n\r\n Esc to cancel"
    )
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    host: Rc<Scripted>,
    _home: Home,
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        // A reading is a thread's, which a test's clock doesn't know.
        cx.executor().allow_parking();
        let home = Home(tempfile::tempdir().unwrap());
        let (computer, context) = computer(&home);
        let readings = cx.update(|cx| Readings::made(cx, |wake| Sampler::made(&computer, wake)));
        readings.read_with(cx, |it, _| it.sampler().set_context(context));
        let host = Rc::new(Scripted {
            settings: TerminalSettings::default(),
            names: Rc::default(),
            readings,
            logs: Logs::new(home.0.path().to_owned(), |_| None),
            page: RefCell::default(),
            reader: Reader::new(home.0.path().to_owned(), |_| None),
            earlier: RefCell::default(),
        });
        let made = host.clone();
        let window = cx.open_window(size(px(1_300.), px(900.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&AGENTS], cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, host, _home: home };
        for name in ["cart", "api", "page", "prices", "shell"] {
            let id = stage.update(|it, window, cx| it.new_tab(window, cx));
            stage.feed(id, &format!("\x1b]0;{name}\x07"));
        }
        stage.cx.run_until_parked();
        stage
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        self.window.update(&mut self.cx, update).unwrap()
    }

    fn ids(&mut self) -> Vec<TabId> {
        self.update(|it, _, _| it.tabs().iter().map(|it| it.id).collect())
    }

    fn page(&self) -> Entity<Page> {
        self.host.page.borrow().clone().unwrap()
    }

    fn cards(&self) -> Entity<Cards> {
        self.cx.read(|cx| self.page().read(cx).cards.clone())
    }

    fn terminal(&mut self, tab: TabId) -> Entity<TerminalPane> {
        self.update(|it, _, _| {
            it.terminals().find(|it| it.0 == tab).map(|it| it.1.clone()).unwrap()
        })
    }

    fn feed(&mut self, tab: TabId, bytes: &str) {
        let terminal = self.terminal(tab);
        self.update(|_, window, cx| {
            terminal.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx));
        });
        self.cx.run_until_parked();
    }

    fn keys(&mut self, tab: TabId) -> String {
        let terminal = self.terminal(tab);
        self.update(|_, _, cx| String::from_utf8(terminal.read(cx).written()).unwrap())
    }

    fn pass(&mut self, milliseconds: u64) {
        for _ in 0..milliseconds.div_ceil(250) {
            self.cx.executor().advance_clock(Duration::from_millis(250));
            self.cx.run_until_parked();
        }
    }

    /// The Claude Code in this tab asks about these lines.
    fn asks(&mut self, tab: TabId, about: &[&str]) {
        self.feed(tab, "\x1b]133;C;cmdline_url=claude\x07");
        self.pass(1_000);
        let terminal = self.terminal(tab);
        let columns = self.update(|_, _, cx| terminal.read(cx).grid().cols);
        let asks = claude_asks(about, columns.into());
        self.feed(tab, &(asks + "\x1b]9;Claude needs your permission\x07"));
        self.pass(500);
    }

    fn press(&mut self) {
        let mac = cfg!(target_os = "macos");
        self.cx.simulate_keystrokes(if mac { "shift-cmd-a" } else { "ctrl-shift-x shift-a" });
        self.pass(500);
    }

    /// The page, once all that it reads was read.
    fn show(&mut self) {
        self.press();
        self.until(|cards| {
            let of = |it: &Card| it.doing.is_some() && it.uses.is_some();
            cards.iter().filter(|it| of(it)).count() == 2
        });
    }

    fn all(&mut self) -> Vec<Card> {
        self.cx.run_until_parked();
        let cards = self.cards();
        self.cx.read(|cx| cards.read(cx).cards.iter().flatten().map(|it| it.card.clone()).collect())
    }

    fn until(&mut self, is_so: impl Fn(&[Card]) -> bool) {
        let begun = std::time::Instant::now();
        loop {
            let all = self.all();
            if is_so(&all) {
                return;
            }
            assert!(begun.elapsed().as_secs() < 20, "in vain: {all:#?}");
            std::thread::sleep(Duration::from_millis(5));
            self.pass(250);
        }
    }

    fn titles(&mut self) -> Vec<String> {
        self.all().into_iter().map(|it| it.title).collect()
    }

    fn highlighted(&mut self) -> Option<TabId> {
        let cards = self.cards();
        self.cx.read(|cx| cards.read(cx).highlighted)
    }

    fn is_shown(&mut self) -> bool {
        self.update(|it, _, _| it.shown_page().is_some())
    }

    fn front(&mut self) -> Option<TabId> {
        self.update(|it, _, _| it.tabs().selected_id())
    }

    fn click(&mut self, name: String) {
        // GPUI knows an element by a word that stays.
        let name: &'static str = name.leak();
        let at = self.cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}")).center();
        self.cx.simulate_mouse_move(at, None::<MouseButton>, Modifiers::none());
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn who_waits_first_and_what_each_does(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let ids = stage.ids();
    stage.asks(ids[1], &["rm -r build"]);
    // Nobody looks: nothing is read.
    let sampler = stage.cx.read(|cx| stage.host.readings.read(cx).sampler().clone());
    assert!(stage.all().is_empty() && sampler.latest().is_none());
    stage.show();
    let all = stage.all();
    let titles: Vec<&str> = all.iter().map(|it| it.title.as_str()).collect();
    assert_eq!(titles, ["api", "cart", "page", "prices", "shell"]);
    assert_eq!(stage.highlighted(), Some(ids[1]));
    let (api, cart) = (&all[0], &all[1]);
    assert_eq!(api.question.as_ref().map(|it| it.about.len()), Some(1));
    assert_eq!((api.agent, api.folder.as_deref()), (Some(Agent::Claude), Some("/work/api")));
    assert!(api.screen.is_empty());
    let doing = cart.doing.as_ref().unwrap();
    assert_eq!(doing.title.as_deref(), Some("A total for the cart"));
    assert_eq!(doing.request.as_deref(), Some("add the total, and test it"));
    assert_eq!(doing.tool.as_ref().map(|it| it.words.as_str()), Some("Bash: make test"));
    assert!(cart.status.as_ref().is_some_and(|it| it.starts_with("Its agent says")));
    // It and its server.
    assert!(cart.uses.as_ref().is_some_and(|it| it.ends_with("memory 380 MB")), "{cart:?}");
    assert!(stage.cx.debug_bounds("port 5173").is_some());
    // Which of the two Codexes the one log is of nobody can say: neither has it.
    for it in &all[2..4] {
        assert_eq!((it.agent, it.doing.as_ref()), (Some(Agent::Codex), None));
        assert!(it.note().is_some_and(|it| it.starts_with("Which Codex session")), "{it:?}");
    }
    assert_eq!((all[4].agent, all[4].uses.as_ref()), (None, None));
    // Put away, it keeps nothing and reads nothing.
    stage.cx.simulate_keystrokes("escape");
    stage.pass(500);
    assert!(!stage.is_shown() && stage.all().is_empty());
    let number = sampler.latest().unwrap().number;
    std::thread::sleep(Duration::from_millis(2_300));
    stage.pass(5_000);
    assert!(sampler.latest().unwrap().number <= number + 1, "it is read on and on");
}

/// By the Inbox's rules: nobody allows what he wasn't shown, and it is typed once.
#[gpui::test]
fn a_question_is_answered_on_its_card(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let ids = stage.ids();
    let lines: Vec<String> = (1..=9).map(|it| format!("rm -r build/{it}")).collect();
    let lines: Vec<&str> = lines.iter().map(String::as_str).collect();
    stage.asks(ids[1], &lines);
    stage.show();
    let tab = ids[1].number();
    stage.click(format!("choice {tab} 1"));
    stage.pass(500);
    assert_eq!(stage.keys(ids[1]), "");
    // The press was the choice's, and not the card's.
    assert!(stage.is_shown());
    // That opened the rest of it, which is before him now.
    stage.click(format!("choice {tab} 1"));
    stage.pass(500);
    // Its mark was on that one.
    assert_eq!(stage.keys(ids[1]), "\r");
    stage.feed(ids[1], "\x1b[2J\x1b[H\x1b]9;4;3;0\x07");
    stage.pass(500);
    stage.until(|all| all.iter().all(|it| it.question.is_none()));
    assert!(stage.is_shown() && stage.cards().read_with(&stage.cx.cx, |it, _| it.asked.is_empty()));
}

#[gpui::test]
fn the_keys_go_over_the_cards_and_to_their_tabs(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let ids = stage.ids();
    stage.show();
    assert_eq!(stage.titles(), ["cart", "api", "page", "prices", "shell"]);
    // Three beside each other.
    let at = |stage: &mut Stage, keys: &str| {
        stage.cx.simulate_keystrokes(keys);
        let highlighted = stage.highlighted();
        ids.iter().position(|it| Some(*it) == highlighted).unwrap()
    };
    assert_eq!(["l", "j", "j", "left", "up"].map(|it| at(&mut stage, it)), [1, 4, 4, 3, 0]);
    stage.cx.simulate_keystrokes("l enter");
    stage.cx.run_until_parked();
    assert_eq!((stage.is_shown(), stage.front()), (false, Some(ids[1])));
    stage.show();
    // It opens at the first again.
    assert_eq!(stage.highlighted(), Some(ids[0]));
    stage.cx.simulate_keystrokes("3");
    stage.cx.run_until_parked();
    assert_eq!((stage.is_shown(), stage.front()), (false, Some(ids[2])));
    stage.show();
    stage.click(format!("card {}", ids[3].number()));
    assert_eq!((stage.is_shown(), stage.front()), (false, Some(ids[3])));
}

#[gpui::test]
fn the_tasks_are_a_key_away(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let ids = stage.ids();
    stage.host.names.left.borrow_mut().insert(ids[0], 2);
    stage.feed(ids[0], &goes_to("shop-cart"));
    stage.show();
    stage.pass(6_000);
    stage.until(|all| all[0].task.is_some());
    let all = stage.all();
    assert_eq!(all[0].task.as_deref(), Some("Give the cart a total"));
    assert_eq!(all[0].left_behind, 2);
    stage.click(format!("left behind {}", ids[0].number()));
    stage.click(format!("activity {}", ids[1].number()));
    let shown = stage.host.names.shown.borrow().clone();
    assert_eq!(shown, [Shows::LeftBehind(ids[0]), Shows::Activity(ids[1])]);
    // The other task has no tab.
    stage.click("show the tasks".into());
    let shows_tasks = |stage: &Stage| {
        let page = stage.page();
        stage.cx.read(|cx| page.read(cx).shows_tasks)
    };
    assert!(shows_tasks(&stage) && stage.cx.debug_bounds("the board").is_some());
    // The cards aren't read under it.
    assert!(stage.all().is_empty());
    stage.cx.simulate_keystrokes("t");
    stage.pass(500);
    assert!(!shows_tasks(&stage) && stage.cx.debug_bounds("the cards").is_some());
    stage.cx.simulate_keystrokes("t");
    // As it was left.
    stage.cx.simulate_keystrokes("escape");
    stage.pass(500);
    assert!(!stage.is_shown());
    stage.press();
    assert!(shows_tasks(&stage) && stage.is_shown());
}
