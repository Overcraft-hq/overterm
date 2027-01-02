//! The column in a test window. GPUI's test window has none of the system's,
//! so no page is laid: what is checked is which pages each tab has, what the
//! address says and what the keys do. The page itself is `overterm-webview`'s
//! test.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    App, Context, Entity, TestAppContext, VisualTestContext, Window, WindowHandle, px, size,
};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};

use crate::column::Column;
use crate::{BROWSER, BrowserPanel, Store, Wishes};

struct Scripted {
    column: std::cell::RefCell<Option<Entity<Column>>>,
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(TerminalSettings::default(), window, cx).map_err(|it| it.to_string())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let panel = BrowserPanel::new(|_| Wishes::default(), Store::Memory, window, cx);
        self.column.replace(Some(panel.0.clone()));
        vec![Rc::new(panel.page()), Rc::new(panel)]
    }

    fn perform(&self, _: &ghostty_config::Action, _: &Workspace, _: &mut App) {}
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    host: Rc<Scripted>,
}

/// A key as this system writes it: the browser's are Ctrl's off a Mac.
fn key(mac: &str, other: &str) -> String {
    (if cfg!(target_os = "macos") { mac } else { other }).to_owned()
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        let host = Rc::new(Scripted { column: Default::default() });
        let made = host.clone();
        let window = cx.open_window(size(px(1_400.), px(800.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&BROWSER], cx);
            crate::bind_keys(cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, host };
        stage.window.update(&mut stage.cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
        stage
            .window
            .update(&mut stage.cx, |it, window, cx| it.show_panel("browser", window, cx))
            .unwrap();
        stage.cx.run_until_parked();
        stage
    }

    fn column(&self) -> Entity<Column> {
        self.host.column.borrow().clone().unwrap()
    }

    fn in_sight(&mut self) -> (Vec<String>, usize) {
        let column = self.column();
        self.cx.update(|_, cx| column.read(cx).in_sight())
    }

    fn address(&mut self) -> String {
        let column = self.column();
        self.cx.update(|_, cx| column.read(cx).address().read(cx).text().to_owned())
    }

    fn column_held(&mut self, tab: overterm_layout::TabId) -> Vec<bool> {
        let column = self.column();
        self.cx.update(|_, cx| column.read(cx).held(tab))
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn typed_addresses_open_pages_of_the_tab_in_front(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    assert_eq!(stage.in_sight(), (vec![], 0));

    // A new page takes the address field, which opens what is typed in it.
    stage.keys(&key("cmd-t", "ctrl-t"));
    assert_eq!(stage.in_sight(), (vec![String::new()], 0));
    stage.cx.simulate_input("localhost:3000");
    stage.keys("enter");
    assert_eq!(stage.in_sight(), (vec!["http://localhost:3000".to_owned()], 0));
    assert_eq!(stage.address(), "http://localhost:3000");
    if !overterm_webview::WebView::is_supported() {
        // Where no page can be laid, the person's browser opens it.
        assert_eq!(stage.cx.opened_url().as_deref(), Some("http://localhost:3000"));
    }

    // A bare port is this machine's; anything else a search.
    stage.keys(&key("cmd-t", "ctrl-t"));
    stage.cx.simulate_input(":5173");
    stage.keys("enter");
    stage.keys(&key("cmd-l", "ctrl-l"));
    stage.cx.simulate_input("what is a port");
    stage.keys("enter");
    let (pages, active) = stage.in_sight();
    assert_eq!(pages[0], "http://localhost:3000");
    assert!(pages[1].starts_with("https://duckduckgo.com/?q=what"), "{pages:?}");
    assert_eq!(active, 1);

    // Another tab has pages of its own, and those of the first are kept.
    let first = stage.window.update(&mut stage.cx, |it, _, _| it.tabs().selected_id()).unwrap();
    stage.window.update(&mut stage.cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
    stage.cx.run_until_parked();
    assert_eq!(stage.in_sight(), (vec![], 0));
    assert_eq!(stage.address(), "");
    let first = first.unwrap();
    stage.window.update(&mut stage.cx, |it, window, cx| it.go_to(first, window, cx)).unwrap();
    stage.cx.run_until_parked();
    assert_eq!(stage.in_sight().0.len(), 2);

    // Closed, and opened again.
    let column = stage.column();
    stage.cx.update(|window, cx| window.focus(&column.read(cx).focus.clone(), cx));
    stage.keys(&key("cmd-w", "ctrl-w"));
    assert_eq!(stage.in_sight(), (vec!["http://localhost:3000".to_owned()], 0));
    stage.keys(&key("cmd-shift-t", "ctrl-shift-t"));
    assert_eq!(stage.in_sight().0.len(), 2);
}

#[gpui::test]
fn a_link_from_outside_goes_where_the_rule_says(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let column = stage.column();
    let open = |stage: &mut Stage, address: &str| {
        let column = column.clone();
        stage.cx.update(|window, cx| column.update(cx, |it, cx| it.open(address, window, cx)));
        stage.cx.run_until_parked();
    };
    open(&mut stage, "http://localhost:3000/");
    open(&mut stage, "https://docs.test/a");
    open(&mut stage, "http://localhost:3000/users");
    let (pages, active) = stage.in_sight();
    assert_eq!(pages, ["http://localhost:3000/users", "https://docs.test/a"]);
    assert_eq!(active, 0);
}

#[gpui::test]
fn an_agents_call_holds_its_pages_and_lets_go_after_the_tail(cx: &mut TestAppContext) {
    use std::sync::Arc;

    use futures::channel::oneshot;
    use overterm_browser::agent_hosts::{GUARD_TAIL, Stopped};
    use overterm_webview::Event;

    use crate::agents::{Allows, Ask, Reply};

    let mut stage = Stage::new(cx);
    let column = stage.column();
    let tab = stage.window.update(&mut stage.cx, |it, _, _| it.tabs().selected_id()).unwrap();
    let tab = tab.unwrap();
    let ask = |stage: &mut Stage, ask: Ask| {
        let (answer, answered) = oneshot::channel();
        let column = column.clone();
        stage.cx.update(|window, cx| {
            column.update(cx, |it, cx| it.agent(tab, ask, answer, window, cx))
        });
        stage.cx.run_until_parked();
        futures::executor::block_on(answered).unwrap()
    };
    assert_eq!(ask(&mut stage, Ask::Load("http://localhost:3000/".into())), Ok(Reply::Done));
    assert_eq!(stage.column_held(tab), [false], "nothing between calls");

    let allows = Allows(Arc::new(|it: &str| it.starts_with("http://localhost")));
    assert_eq!(ask(&mut stage, Ask::Hold(allows)), Ok(Reply::Done));
    assert_eq!(stage.column_held(tab), [true]);
    // A page that opens one while held: the popup is held too.
    let opens = Event::Opens("https://popup.test/".into());
    stage.cx.update(|window, cx| column.update(cx, |it, cx| it.tell(tab, 0, opens, window, cx)));
    assert_eq!(stage.column_held(tab), [true, true]);
    let stopped = Event::Stopped { address: "https://else.test/".into(), method: "GET".into() };
    stage.cx.update(|window, cx| column.update(cx, |it, cx| it.tell(tab, 1, stopped, window, cx)));
    // The popup shows: what it stopped is the call's, once.
    let Ok(Reply::Stopped(Some(Stopped { address, .. }))) = ask(&mut stage, Ask::TakeStopped)
    else {
        panic!("the stopped navigation");
    };
    assert_eq!(address, "https://else.test/");
    assert_eq!(ask(&mut stage, Ask::TakeStopped), Ok(Reply::Stopped(None)));

    // Released with its tail: held until it is over.
    assert_eq!(ask(&mut stage, Ask::Release(GUARD_TAIL)), Ok(Reply::Done));
    assert_eq!(stage.column_held(tab), [true, true]);
    stage.cx.executor().advance_clock(GUARD_TAIL);
    stage.cx.run_until_parked();
    assert_eq!(stage.column_held(tab), [false, false]);
}

#[gpui::test]
fn the_band_take_over_give_back_and_stop(cx: &mut TestAppContext) {
    use futures::channel::oneshot;
    use overterm_browser::actions::Outcome;
    use overterm_browser::driving;

    use crate::agents::{Ask, Reply};

    let mut stage = Stage::new(cx);
    let column = stage.column();
    let tab =
        stage.window.update(&mut stage.cx, |it, _, _| it.tabs().selected_id()).unwrap().unwrap();
    let ask = |stage: &mut Stage, ask: Ask| {
        let (answer, answered) = oneshot::channel();
        let column = column.clone();
        stage.cx.update(|window, cx| {
            column.update(cx, |it, cx| it.agent(tab, ask, answer, window, cx))
        });
        stage.cx.run_until_parked();
        futures::executor::block_on(answered).unwrap()
    };
    let end = |action: &str| Ask::End {
        began: true,
        asker: "Codex in the tab “api”".into(),
        tool: "browser_click".into(),
        action: action.into(),
        outcome: Outcome::Done,
    };
    let band = |stage: &mut Stage| {
        let column = stage.column();
        stage.cx.update(|_, cx| column.read(cx).band())
    };
    assert_eq!(ask(&mut stage, Ask::Load("http://localhost:3000/".into())), Ok(Reply::Done));
    assert_eq!(band(&mut stage), None);
    assert_eq!(ask(&mut stage, Ask::Begin("Codex in the tab “api”".into())), Ok(Reply::Done));
    assert_eq!(band(&mut stage).as_deref(), Some("Codex in the tab “api” is using this page."));
    assert_eq!(ask(&mut stage, end("click e3 “Save”")), Ok(Reply::Done));
    assert_eq!(
        band(&mut stage).as_deref(),
        Some("Codex in the tab “api” is using this page — click e3 “Save”.")
    );
    // It lingers, then goes.
    stage.cx.executor().advance_clock(driving::LINGER);
    stage.cx.run_until_parked();
    assert_eq!(band(&mut stage), None);

    // Take Over while a call runs: it ends at its next step, the next is held.
    assert_eq!(ask(&mut stage, Ask::Begin("Codex in the tab “api”".into())), Ok(Reply::Done));
    stage.cx.update(|_, cx| column.update(cx, |it, cx| it.take_over(cx)));
    assert_eq!(ask(&mut stage, Ask::Page), Err(driving::TAKEN_OVER_IN_FLIGHT.into()));
    assert_eq!(ask(&mut stage, end("")), Ok(Reply::Done));
    assert_eq!(
        ask(&mut stage, Ask::Begin("Codex".into())),
        Err(driving::TAKEN_OVER_REFUSAL.into())
    );
    assert!(band(&mut stage).is_some_and(|it| it.starts_with("You have taken over this page")));
    stage.cx.update(|_, cx| column.update(cx, |it, cx| it.give_back(cx)));
    assert_eq!(band(&mut stage), None);

    // Stop: the call in flight ends; the next one runs.
    assert_eq!(ask(&mut stage, Ask::Begin("Codex".into())), Ok(Reply::Done));
    stage.cx.update(|_, cx| column.update(cx, |it, cx| it.stop_agent(cx)));
    assert_eq!(ask(&mut stage, Ask::Page), Err(driving::STOPPED_BY_PERSON.into()));
    assert_eq!(ask(&mut stage, end("")), Ok(Reply::Done));
    assert!(matches!(ask(&mut stage, Ask::Page), Ok(Reply::Page(Some(_)))));
}

#[gpui::test]
fn one_browser_beside_the_terminal_or_full_size(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let column = stage.column();
    let places = |stage: &mut Stage| {
        let column = column.clone();
        stage.cx.update(|_, cx| column.read(cx).places())
    };
    assert_eq!(places(&mut stage), (true, false), "beside the terminal");
    stage
        .window
        .update(&mut stage.cx, |it, window, cx| it.show_panel(crate::BROWSER_PAGE.id, window, cx))
        .unwrap();
    stage.cx.run_until_parked();
    assert_eq!(places(&mut stage), (false, true), "full size, the column lent");
    stage
        .window
        .update(&mut stage.cx, |it, window, cx| it.show_aside(BROWSER.id, window, cx))
        .unwrap();
    stage.cx.run_until_parked();
    assert_eq!(places(&mut stage), (true, false), "back beside the terminal");
}

#[gpui::test]
fn the_drawer_says_the_console_network_and_agents(cx: &mut TestAppContext) {
    use futures::channel::oneshot;
    use overterm_browser::actions::Outcome;
    use overterm_browser::status_line::Tab;
    use overterm_webview::Event;

    use crate::agents::Ask;

    let mut stage = Stage::new(cx);
    let column = stage.column();
    let tab =
        stage.window.update(&mut stage.cx, |it, _, _| it.tabs().selected_id()).unwrap().unwrap();
    let ask = |stage: &mut Stage, ask: Ask| {
        let (answer, answered) = oneshot::channel();
        let column = column.clone();
        stage.cx.update(|window, cx| {
            column.update(cx, |it, cx| it.agent(tab, ask, answer, window, cx))
        });
        stage.cx.run_until_parked();
        futures::executor::block_on(answered).unwrap()
    };
    let _ = ask(&mut stage, Ask::Load("http://localhost:3000/".into()));
    let lines = |stage: &mut Stage, of: Tab| {
        let column = column.clone();
        stage.cx.update(|_, cx| column.read(cx).drawer_lines(of, cx))
    };
    // As the page's view would say it.
    let said = Event::Console { level: "error".into(), message: "boom".into(), uncaught: true };
    stage.cx.update(|window, cx| column.update(cx, |it, cx| it.tell(tab, 0, said, window, cx)));
    let _ = ask(&mut stage, Ask::Begin("Codex".into()));
    let end = Ask::End {
        began: true,
        asker: "Codex".into(),
        tool: "browser_click".into(),
        action: "click e1".into(),
        outcome: Outcome::Done,
    };
    let _ = ask(&mut stage, end);
    let console = lines(&mut stage, Tab::Console);
    let agent = lines(&mut stage, Tab::Agent);
    assert_eq!(console, [("[error] boom".to_owned(), true)]);
    assert!(agent[0].0.ends_with("  click e1  — done · Codex"), "{agent:?}");
    // No engine in the test window: the log says it isn't kept.
    let network = lines(&mut stage, Tab::Network);
    assert_eq!(network, [(overterm_browser::network::UNAVAILABLE.to_owned(), false)]);
    stage.cx.update(|window, cx| {
        column.update(cx, |it, cx| it.open_drawer(Some(Tab::Agent), window, cx))
    });
    stage.cx.run_until_parked();
}

#[gpui::test]
fn a_locked_page_is_no_agents(cx: &mut TestAppContext) {
    use futures::channel::oneshot;
    use overterm_browser::access;

    use crate::agents::{Ask, Reply};

    let mut stage = Stage::new(cx);
    let column = stage.column();
    let tab =
        stage.window.update(&mut stage.cx, |it, _, _| it.tabs().selected_id()).unwrap().unwrap();
    let ask = |stage: &mut Stage, ask: Ask| {
        let (answer, answered) = oneshot::channel();
        let column = column.clone();
        stage.cx.update(|window, cx| {
            column.update(cx, |it, cx| it.agent(tab, ask, answer, window, cx))
        });
        stage.cx.run_until_parked();
        futures::executor::block_on(answered).unwrap()
    };
    let _ = ask(&mut stage, Ask::Load("http://localhost:3000/".into()));
    let _ = ask(&mut stage, Ask::Open(Some("http://localhost:3000/b".into())));
    // The person locks the second, which shows.
    stage.cx.update(|_, cx| column.update(cx, |it, cx| it.toggle_lock(cx)));
    assert_eq!(ask(&mut stage, Ask::Page), Err(access::KEPT_REFUSAL.into()));
    assert_eq!(ask(&mut stage, Ask::Reload), Err(access::KEPT_REFUSAL.into()));
    let Ok(Reply::Pages(pages, active)) = ask(&mut stage, Ask::Pages) else { panic!("the pages") };
    assert_eq!(pages.len(), 1, "never the locked one");
    assert_eq!(active, None);
    // Its own page, by its index among them.
    assert_eq!(ask(&mut stage, Ask::Select(0)), Ok(Reply::Done));
    assert!(
        matches!(ask(&mut stage, Ask::Page), Ok(Reply::Page(Some(page))) if page.address == "http://localhost:3000/")
    );
    assert_eq!(ask(&mut stage, Ask::Close(1)), Err("No tab 1: browser_tabs lists them.".into()));
    assert_eq!(stage.in_sight().0.len(), 2, "the locked one stays");
}

#[gpui::test]
fn a_new_page_lists_the_tabs_servers_while_it_shows(cx: &mut TestAppContext) {
    use std::cell::RefCell;
    use std::time::Duration;

    use crate::Server;

    let mut stage = Stage::new(cx);
    let column = stage.column();
    let asked: Rc<RefCell<Vec<bool>>> = Rc::default();
    let seen = asked.clone();
    let servers: crate::Servers = Rc::new(move |tab, _| {
        seen.borrow_mut().push(tab.is_some());
        let vite = Server {
            name: "vite".into(),
            place: ":5173".into(),
            port: 5173,
            url: "http://localhost:5173".into(),
        };
        if tab.is_some() { vec![vite] } else { Vec::new() }
    });
    stage.cx.update(|_, cx| column.update(cx, |it, _| it.servers = Some(servers)));
    stage.cx.executor().advance_clock(Duration::from_millis(500));
    stage.cx.run_until_parked();
    let listed = stage.cx.update(|_, cx| column.read(cx).listed().to_vec());
    assert_eq!(listed.len(), 1);
    assert!(asked.borrow().iter().all(|it| *it), "asked only for the tab in front");

    // `:51` is the one server it begins.
    stage.keys(&key("cmd-t", "ctrl-t"));
    stage.cx.simulate_input(":51");
    stage.keys("enter");
    assert_eq!(stage.in_sight().0, ["http://localhost:5173"]);

    // A page shows: nothing more is read for the servers.
    stage.cx.executor().advance_clock(Duration::from_millis(500));
    stage.cx.run_until_parked();
    assert_eq!(asked.borrow().last(), Some(&false));
}

#[gpui::test]
fn a_device_is_asked_once_a_site_and_never_granted_under_an_agent(cx: &mut TestAppContext) {
    use futures::channel::oneshot;
    use overterm_browser::permissions::Kind;
    use overterm_browser::status_line::Tab;
    use overterm_webview::{Event, Permission};

    use crate::agents::Ask;

    let mut stage = Stage::new(cx);
    let column = stage.column();
    let tab =
        stage.window.update(&mut stage.cx, |it, _, _| it.tabs().selected_id()).unwrap().unwrap();
    let ask = |stage: &mut Stage, ask: Ask| {
        let (answer, answered) = oneshot::channel();
        let column = column.clone();
        stage.cx.update(|window, cx| {
            column.update(cx, |it, cx| it.agent(tab, ask, answer, window, cx))
        });
        stage.cx.run_until_parked();
        futures::executor::block_on(answered).unwrap()
    };
    let _ = ask(&mut stage, Ask::Load("https://meet.test/".into()));
    let request = |id| Permission {
        id,
        kinds: vec![Kind::Camera, Kind::Microphone],
        site: "https://meet.test".into(),
        host: "meet.test".into(),
    };
    let tell = |stage: &mut Stage, event: Event| {
        let column = column.clone();
        stage
            .cx
            .update(|window, cx| column.update(cx, |it, cx| it.tell(tab, 0, event, window, cx)));
    };
    let asking = |stage: &mut Stage| {
        let column = column.clone();
        stage.cx.update(|_, cx| column.read(cx).asking())
    };
    tell(&mut stage, Event::Permission(request(1)));
    assert_eq!(asking(&mut stage), 1, "the person is asked");
    stage.cx.update(|_, cx| column.update(cx, |it, cx| it.answer_permission(true, cx)));
    assert_eq!(asking(&mut stage), 0);
    tell(&mut stage, Event::Permission(request(2)));
    assert_eq!(asking(&mut stage), 0, "allowed for the site this run");

    // An agent drives the page: refused, said in its console.
    let _ = ask(&mut stage, Ask::Begin("Codex".into()));
    tell(&mut stage, Event::Permission(request(3)));
    assert_eq!(asking(&mut stage), 0);
    let console = stage.cx.update(|_, cx| column.read(cx).drawer_lines(Tab::Console, cx));
    assert!(
        console.last().is_some_and(|it| it.0.contains("agents can never grant a permission")),
        "{console:?}"
    );
}

/// Waits on the history's own thread: what it answers comes back to the column.
fn settle(stage: &mut Stage, done: impl Fn(&Column) -> bool) {
    let column = stage.column();
    for _ in 0..200 {
        stage.cx.run_until_parked();
        if stage.cx.update(|_, cx| done(column.read(cx))) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("the history never answered");
}

#[gpui::test]
fn visits_are_kept_and_history_finds_them(cx: &mut TestAppContext) {
    // The history answers from a thread of its own, which the test's clock doesn't know.
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().expect("a folder");
    let mut stage = Stage::new(cx);
    let column = stage.column();
    let history = crate::History::open(folder.path().join("BrowserHistory.sqlite"), 90);
    stage.cx.update(|_, cx| column.update(cx, |it, _| it.history = Some(history)));
    stage.keys(&key("cmd-t", "ctrl-t"));
    stage.cx.simulate_input("a.test");
    stage.keys("enter");
    stage.cx.update(|_, cx| {
        column.update(cx, |it, cx| {
            let id = it.active_page().expect("a page");
            it.record_visit(id, "https://user:pw@a.test/docs", "A page", cx);
            // The same again is no second visit; a page that isn't the web's is none.
            it.record_visit(id, "https://user:pw@a.test/docs", "A page", cx);
            it.record_visit(id, "about:blank", "", cx);
        });
    });
    stage.keys(&key("cmd-y", "ctrl-shift-x y"));
    settle(&mut stage, |it| !it.history_listed().is_empty());
    let listed = stage.cx.update(|_, cx| column.read(cx).history_listed());
    assert_eq!(listed, ["https://a.test/docs"]);
    // Search, by a word of its title.
    stage.cx.simulate_input("zzz");
    settle(&mut stage, |it| it.history_listed().is_empty());
    stage.keys("escape");
    assert!(stage.cx.update(|_, cx| !column.read(cx).shows_history()));
}

#[gpui::test]
fn a_download_goes_to_the_downloads_folder(cx: &mut TestAppContext) {
    use overterm_browser::downloads::State;
    use overterm_webview::Download;
    let folder = tempfile::tempdir().expect("a folder");
    std::fs::write(folder.path().join("report.pdf"), "there before").unwrap();
    let mut stage = Stage::new(cx);
    let column = stage.column();
    let app = overterm_platform::App {
        id: "overterm.test.browser",
        name: "Test",
        folder: "test-browser",
    };
    let platform = overterm_platform::Platform::isolated(app).expect("an isolated run");
    let files = crate::Files {
        history: folder.path().join("history.sqlite"),
        permissions: folder.path().join("permissions.json"),
        content_rules: folder.path().join("rules"),
        downloads: folder.path().to_owned(),
        openers: platform.openers().clone(),
    };
    stage.keys(&key("cmd-t", "ctrl-t"));
    stage.cx.update(|window, cx| {
        column.update(cx, |it, cx| {
            it.files = Some(files);
            let page = it.active_page().expect("a page");
            let source = Some("https://a.test/files/report.pdf".to_owned());
            it.downloaded(page, Download::Began { id: 7, source }, window, cx);
            assert_eq!(it.downloads()[0].status(), "Starting");
            let named = Download::Named { id: 7, suggested: "../report.pdf".into(), address: None };
            it.downloaded(page, named, window, cx);
            let item = &it.downloads()[0];
            assert_eq!(item.state, State::Going);
            assert_eq!(
                item.destination.as_deref(),
                Some(folder.path().join("report 2.pdf").as_path())
            );
            it.downloaded(page, Download::Finished { id: 7 }, window, cx);
            assert_eq!(it.downloads()[0].status(), "Downloaded");
            // A second, which the page's close ends.
            it.downloaded(page, Download::Began { id: 8, source: None }, window, cx);
        });
    });
    stage.keys(&key("cmd-w", "ctrl-w"));
    let states: Vec<State> = stage
        .cx
        .update(|_, cx| column.read(cx).downloads().iter().map(|it| it.state.clone()).collect());
    assert_eq!(states, [State::Done, State::Cancelled]);
}

#[gpui::test]
fn device_mode_and_profiles_are_each_pages_own(cx: &mut TestAppContext) {
    use overterm_browser::profiles::{Color, Profile};
    let mut stage = Stage::new(cx);
    let column = stage.column();
    let work = Profile {
        id: "5F0C9B0E-2D3A-4B1C-9E8F-0A1B2C3D4E5F".into(),
        name: "Work".into(),
        color: Color::Green,
    };
    let listed = vec![Profile::default_profile(), work.clone()];
    stage.cx.update(|_, cx| {
        column.update(cx, |it, _| it.profiles = Some(Rc::new(move |_| listed.clone())))
    });
    stage.keys(&key("cmd-t", "ctrl-t"));
    let profile_of_page = |stage: &mut Stage| {
        stage.cx.update(|_, cx| {
            column.read(cx).pages().and_then(|it| it.active()).map(|it| it.profile.clone())
        })
    };
    assert_eq!(profile_of_page(&mut stage).as_deref(), Some("default"));
    stage.cx.update(|window, cx| {
        column.update(cx, |it, cx| {
            it.new_page_profile = work.id.clone();
            it.new_page(&crate::keys::NewPage, window, cx);
        });
    });
    assert_eq!(profile_of_page(&mut stage), Some(work.id.clone()));
    // A profile that went: Default.
    stage.cx.update(|_, cx| column.update(cx, |it, _| it.profiles = None));
    stage.keys(&key("cmd-t", "ctrl-t"));
    assert_eq!(profile_of_page(&mut stage).as_deref(), Some("default"));

    // Device Mode: on with its defaults, turned, off — the page's alone.
    stage.cx.update(|_, cx| column.update(cx, |it, cx| it.toggle_device(cx)));
    let device = stage.cx.update(|_, cx| column.read(cx).device()).expect("on");
    assert_eq!(device.title(), "iPhone — 393 × 852");
    stage.cx.update(|_, cx| {
        column.update(cx, |it, cx| {
            let id = it.active_page().unwrap();
            let mut turned = device.clone();
            turned.rotate();
            it.set_device(id, Some(turned), cx);
        });
    });
    let device = stage.cx.update(|_, cx| column.read(cx).device()).expect("still on");
    assert_eq!(device.viewport(), (852, 393));
    stage.keys(&key("cmd-t", "ctrl-t"));
    assert_eq!(stage.cx.update(|_, cx| column.read(cx).device()), None, "a new page has none");
    stage.keys(&key("cmd-w", "ctrl-w"));
    stage.cx.update(|_, cx| column.update(cx, |it, cx| it.toggle_device(cx)));
    assert_eq!(stage.cx.update(|_, cx| column.read(cx).device()), None);
}

#[gpui::test]
fn what_sites_may_use_is_kept_for_every_window(cx: &mut TestAppContext) {
    use overterm_browser::permissions::{Book, Decision, Kind};
    let folder = tempfile::tempdir().expect("a folder");
    let file = folder.path().join("support").join("browser-site-permissions.json");
    // Swift's file, as its encoder writes it.
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let swift = r#"{
  "profiles" : {
    "default" : [
      {
        "decision" : "allow",
        "kind" : "camera",
        "site" : "https://meet.test"
      }
    ]
  }
}"#;
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        let mut options = std::fs::File::options();
        options.write(true).create(true).mode(0o600);
        std::io::Write::write_all(&mut options.open(&file).unwrap(), swift.as_bytes()).unwrap();
    }
    #[cfg(not(unix))]
    std::fs::write(&file, swift).unwrap();
    let mut stage = Stage::new(cx);
    stage.cx.update(|_, cx| crate::permissions::open(file.clone(), cx));
    let column = stage.column();
    for _ in 0..100 {
        stage.cx.run_until_parked();
        let read = stage.cx.update(|_, cx| {
            crate::permissions::decision(Kind::Camera, "https://meet.test", "default", cx)
        });
        if read == Decision::Allow {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let read = stage.cx.update(|_, cx| {
        crate::permissions::decision(Kind::Camera, "https://meet.test", "default", cx)
    });
    assert_eq!(read, Decision::Allow, "Swift's file read");
    stage.cx.update(|_, cx| {
        crate::permissions::set(
            Decision::Block,
            Kind::Microphone,
            "https://meet.test",
            "default",
            cx,
        );
        // The settings' list draws it.
        let _ = column.read(cx).profile_list(cx);
        let view = crate::SitePermissions::view(None, cx);
        drop(view);
    });
    let mut written = None;
    for _ in 0..100 {
        stage.cx.run_until_parked();
        written = std::fs::read_to_string(&file).ok().and_then(|it| Book::from_json(&it));
        if written.as_ref().is_some_and(|it| it.entries("default").len() == 2) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let written = written.expect("written");
    assert_eq!(written.decision(Kind::Microphone, "https://meet.test", "default"), Decision::Block);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        assert_eq!(std::fs::metadata(&file).unwrap().permissions().mode() & 0o777, 0o600);
    }
    stage.cx.update(|_, cx| crate::permissions::forget("https://meet.test", "default", cx));
    let left = stage.cx.update(|_, cx| crate::permissions::book(cx));
    assert!(left.entries("default").is_empty());
}

/// A file made in the way that a person's own is: nobody else may read it.
fn kept_file(text: &str) -> (tempfile::TempDir, PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("browser-site-permissions.json");
    overterm_platform::kept::write(&file, text.as_bytes()).unwrap();
    (folder, file)
}

fn until(stage: &mut Stage, mut is_so: impl FnMut(&mut Stage) -> bool) {
    for _ in 0..500 {
        stage.cx.run_until_parked();
        if is_so(stage) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("it never came");
}

/// A Block that is still in it must not go with the next answer.
#[gpui::test]
fn decisions_that_cant_be_read_are_kept_beside_the_new_ones(cx: &mut TestAppContext) {
    use overterm_browser::permissions::{Book, Decision, Kind};
    let broken = r#"{"profiles": {"default": [{"decision": "block", "kind": "camera", "site": "https://a.te"#;
    let newer = r#"{"profiles": {"default": [
        {"decision": "block", "kind": "camera", "site": "https://a.test"},
        {"decision": "block", "kind": "midi", "site": "https://a.test"}]}}"#;
    let mut stage = Stage::new(cx);
    for (text, known) in [(broken, Decision::Ask), (newer, Decision::Block)] {
        let (folder, file) = kept_file(text);
        stage.cx.update(|_, cx| {
            crate::permissions::start_again(cx);
            crate::permissions::open(file.clone(), cx);
        });
        until(&mut stage, |it| it.cx.update(|_, cx| crate::permissions::note(cx)).is_some());
        let camera = |stage: &mut Stage| {
            let site = "https://a.test";
            stage.cx.update(|_, cx| crate::permissions::decision(Kind::Camera, site, "default", cx))
        };
        assert_eq!(camera(&mut stage), known);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), text, "only looked at");
        for kind in [Kind::Microphone, Kind::Location] {
            stage.cx.update(|_, cx| {
                crate::permissions::set(Decision::Block, kind, "https://b.test", "default", cx);
            });
        }
        until(&mut stage, |_| {
            let now = std::fs::read_to_string(&file).ok().and_then(|it| Book::from_json(&it));
            now.is_some_and(|it| {
                it.decision(Kind::Location, "https://b.test", "default") == Decision::Block
            })
        });
        let names = std::fs::read_dir(folder.path()).unwrap().map(|it| it.unwrap().path());
        let aside: Vec<_> = names.filter(|it| *it != file).collect();
        assert_eq!(aside.len(), 1, "{aside:?}");
        assert_eq!(std::fs::read_to_string(&aside[0]).unwrap(), text);
    }
}

/// An answer given before the file was read: what is in the file stays, and the answer holds.
#[gpui::test]
fn an_answer_before_the_file_was_read_loses_nothing(cx: &mut TestAppContext) {
    use overterm_browser::permissions::{Book, Decision, Kind};
    let site = "https://a.test";
    let (_folder, file) = kept_file(
        r#"{"profiles": {"default": [
            {"decision": "block", "kind": "camera", "site": "https://a.test"},
            {"decision": "allow", "kind": "location", "site": "https://a.test"}]}}"#,
    );
    let mut stage = Stage::new(cx);
    stage.cx.update(|_, cx| {
        crate::permissions::start_again(cx);
        crate::permissions::open(file.clone(), cx);
        crate::permissions::set(Decision::Block, Kind::Microphone, site, "default", cx);
        crate::permissions::set(Decision::Ask, Kind::Location, site, "default", cx);
    });
    until(&mut stage, |_| {
        let now = std::fs::read_to_string(&file).ok().and_then(|it| Book::from_json(&it));
        now.is_some_and(|it| it.decision(Kind::Microphone, site, "default") == Decision::Block)
    });
    let now = Book::from_json(&std::fs::read_to_string(&file).unwrap()).unwrap();
    assert_eq!(now.decision(Kind::Camera, site, "default"), Decision::Block);
    assert_eq!(now.decision(Kind::Location, site, "default"), Decision::Ask);
    assert_eq!(stage.cx.update(|_, cx| crate::permissions::book(cx)), now);
    assert!(stage.cx.update(|_, cx| crate::permissions::note(cx)).is_none());
}

#[gpui::test]
fn the_shield_turns_a_sites_lists_off_and_on(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let column = stage.column();
    let off = Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let (read, written) = (off.clone(), off.clone());
    stage.cx.update(|_, cx| {
        column.update(cx, |it, _| {
            it.wishes = Rc::new(move |_| Wishes {
                shields: true,
                shields_off: read.borrow().clone(),
                agent_hosts: vec!["docs.rs".into()],
                ..Wishes::default()
            });
            it.writes = Some(Rc::new(move |key, value, _| {
                assert_eq!(key, "browser.shieldsOff");
                let list =
                    value.as_array().unwrap().iter().map(|it| it.as_str().unwrap().to_owned());
                *written.borrow_mut() = list.collect();
            }));
        });
    });
    stage.keys(&key("cmd-t", "ctrl-t"));
    stage.cx.simulate_input("https://ads.example.com/a");
    stage.keys("enter");
    stage.cx.update(|_, cx| column.update(cx, |it, cx| it.lay_shields(false, cx)));
    let shows = |stage: &mut Stage| stage.cx.update(|_, cx| column.read(cx).shields_wanted.clone());
    assert!(shows(&mut stage).enabled);
    stage.cx.update(|window, cx| {
        column.update(cx, |it, cx| {
            assert!(it.shield_button(cx).is_some(), "a site the lists are for");
            it.toggle_site_shields(cx);
            let _ = window;
        });
    });
    assert_eq!(*off.borrow(), ["ads.example.com"]);
    assert_eq!(shows(&mut stage).off, ["ads.example.com"]);
    stage.cx.update(|_, cx| column.update(cx, |it, cx| it.toggle_site_shields(cx)));
    assert!(off.borrow().is_empty(), "on again");
    // An agents' host is never shielded: no shield to press.
    stage.keys(&key("cmd-l", "ctrl-l"));
    stage.cx.simulate_input("https://docs.rs/");
    stage.keys("enter");
    assert!(stage.cx.update(|_, cx| column.update(cx, |it, cx| it.shield_button(cx).is_none())));
}

#[gpui::test]
fn notifications_location_and_screen_sharing_are_asked_and_kept(cx: &mut TestAppContext) {
    use futures::channel::oneshot;
    use overterm_browser::permissions::{Decision, Kind, PageNotice};
    use overterm_browser::status_line::Tab;
    use overterm_webview::{Event, Permission};

    use crate::agents::Ask;

    let mut stage = Stage::new(cx);
    let column = stage.column();
    let tab =
        stage.window.update(&mut stage.cx, |it, _, _| it.tabs().selected_id()).unwrap().unwrap();
    let ask = |stage: &mut Stage, ask: Ask| {
        let (answer, answered) = oneshot::channel();
        let column = column.clone();
        stage.cx.update(|window, cx| {
            column.update(cx, |it, cx| it.agent(tab, ask, answer, window, cx))
        });
        stage.cx.run_until_parked();
        futures::executor::block_on(answered).unwrap()
    };
    let _ = ask(&mut stage, Ask::Load("https://ci.example/".into()));
    let site = "https://ci.example";
    let request = |id, kind| Permission {
        id,
        kinds: vec![kind],
        site: site.into(),
        host: "ci.example".into(),
    };
    let tell = |stage: &mut Stage, event: Event| {
        let column = column.clone();
        stage
            .cx
            .update(|window, cx| column.update(cx, |it, cx| it.tell(tab, 0, event, window, cx)));
    };
    let asking = |stage: &mut Stage| {
        let column = column.clone();
        stage.cx.update(|_, cx| column.read(cx).asking())
    };
    let decision = |stage: &mut Stage, kind| {
        stage.cx.update(|_, cx| crate::permissions::decision(kind, site, "default", cx))
    };
    let answer = |stage: &mut Stage, grant| {
        let column = column.clone();
        stage.cx.update(|_, cx| column.update(cx, |it, cx| it.answer_permission(grant, cx)));
    };
    let recorded = |stage: &mut Stage| {
        let column = column.clone();
        stage.cx.update(|_, cx| {
            column.read(cx).recorded.iter().map(|it| it.title.clone()).collect::<Vec<_>>()
        })
    };
    let notice = |id, title: &str| Event::Notification {
        id,
        notice: PageNotice::new(site, title, "all green", ""),
    };

    // Notifications: asked once, the question named; the page asking again meanwhile
    // gets the same answer.
    tell(&mut stage, Event::Permission(request(1, Kind::Notifications)));
    tell(&mut stage, Event::Permission(request(2, Kind::Notifications)));
    let question = stage.cx.update(|_, cx| column.read(cx).question());
    assert_eq!(question.as_deref(), Some("Allow “ci.example” to send notifications?"));
    answer(&mut stage, true);
    assert_eq!(asking(&mut stage), 0, "both answered at once");
    assert_eq!(decision(&mut stage, Kind::Notifications), Decision::Allow);
    // Posted while allowed: recorded, as nothing may be shown here.
    tell(&mut stage, notice(3, "Build finished"));
    assert_eq!(recorded(&mut stage), ["Build finished"]);
    // Blocked from Settings: nothing more, whatever the page's script says.
    stage.cx.update(|_, cx| {
        crate::permissions::set(Decision::Block, Kind::Notifications, site, "default", cx);
    });
    tell(&mut stage, notice(4, "sneaky"));
    assert_eq!(recorded(&mut stage), ["Build finished"]);
    tell(&mut stage, Event::Permission(request(5, Kind::Notifications)));
    assert_eq!(asking(&mut stage), 0, "a denied one stays denied");

    // Screen sharing: asked every time, an Allow never kept; a Don't Allow is.
    tell(&mut stage, Event::Permission(request(6, Kind::Screen)));
    assert_eq!(asking(&mut stage), 1);
    answer(&mut stage, true);
    assert_eq!(decision(&mut stage, Kind::Screen), Decision::Ask, "never granted silently");
    tell(&mut stage, Event::Permission(request(7, Kind::Screen)));
    assert_eq!(asking(&mut stage), 1, "asked again");
    answer(&mut stage, false);
    assert_eq!(decision(&mut stage, Kind::Screen), Decision::Block);
    tell(&mut stage, Event::Permission(request(8, Kind::Screen)));
    assert_eq!(asking(&mut stage), 0);

    // The location: asked and kept, but this run never shares it — said in the console.
    tell(&mut stage, Event::Permission(request(9, Kind::Location)));
    assert_eq!(asking(&mut stage), 1);
    answer(&mut stage, true);
    assert_eq!(decision(&mut stage, Kind::Location), Decision::Allow);
    let console = stage.cx.update(|_, cx| column.read(cx).drawer_lines(Tab::Console, cx));
    assert!(
        console.last().is_some_and(|it| it.0.contains("never shares the computer’s location")),
        "{console:?}"
    );

    // An agent drives the page: refused without a question, nothing posted.
    stage.cx.update(|_, cx| {
        crate::permissions::set(Decision::Allow, Kind::Notifications, site, "default", cx);
        crate::permissions::forget(site, "default", cx);
    });
    let _ = ask(&mut stage, Ask::Begin("Codex".into()));
    tell(&mut stage, Event::Permission(request(10, Kind::Notifications)));
    assert_eq!(asking(&mut stage), 0);
    assert_eq!(decision(&mut stage, Kind::Notifications), Decision::Ask, "nothing kept");
    stage.cx.update(|_, cx| {
        crate::permissions::set(Decision::Allow, Kind::Notifications, site, "default", cx);
    });
    tell(&mut stage, notice(11, "from an agent's page"));
    assert_eq!(recorded(&mut stage), ["Build finished"]);
}

#[gpui::test]
fn the_site_menu_says_and_changes_a_sites_decisions(cx: &mut TestAppContext) {
    use overterm_browser::permissions::{Decision, Kind};

    let mut stage = Stage::new(cx);
    let column = stage.column();
    stage.cx.update(|_, cx| {
        crate::permissions::set(
            Decision::Allow,
            Kind::Notifications,
            "https://maps.example",
            "default",
            cx,
        );
    });
    let press = |stage: &mut Stage, id: &str| {
        let column = column.clone();
        let id = id.to_owned();
        stage.cx.update(move |window, cx| column.update(cx, |it, cx| it.press(&id, window, cx)))
    };
    assert!(press(&mut stage, "browser.site").is_none(), "no page, no site");
    let _ = press(&mut stage, "browser.newPage");
    stage.cx.update(|window, cx| {
        column.update(cx, |it, cx| it.open("https://maps.example/", window, cx));
    });
    assert_eq!(press(&mut stage, "browser.site"), Some(Ok(())));
    let text = |stage: &mut Stage, id: &str| {
        let nodes = stage.cx.update(|_, cx| column.read(cx).nodes(cx));
        let mut all = Vec::new();
        for node in nodes {
            all.extend(node.children.clone());
            all.push(node);
        }
        all.into_iter().find(|it| it.id == id).map(|it| it.text.clone())
    };
    assert_eq!(
        text(&mut stage, "browser.site.notifications").as_deref(),
        Some("Notifications: Allow")
    );
    assert_eq!(text(&mut stage, "browser.site.screen").as_deref(), Some("Screen Sharing: Ask"));
    assert_eq!(press(&mut stage, "browser.site.location.block"), Some(Ok(())));
    assert_eq!(text(&mut stage, "browser.site.location").as_deref(), Some("Location: Block"));
    assert!(
        matches!(press(&mut stage, "browser.site.screen.allow"), Some(Err(_))),
        "screen sharing is never allowed ahead"
    );
    let kept = stage.cx.update(|_, cx| {
        crate::permissions::decision(Kind::Location, "https://maps.example", "default", cx)
    });
    assert_eq!(kept, Decision::Block);
}
