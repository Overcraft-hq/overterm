//! The page against the tests' own engine (`overterm_docker::fake`): on a unix
//! socket where the system has them, else TCP on the loopback. Never a
//! person's Docker, never the `docker` CLI: what the page would type into a
//! tab is recorded.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, AppContext as _, Context, Entity, TestAppContext, VisualTestContext, Window, WindowHandle,
    px, size,
};
use overterm_docker::endpoint::Endpoint;
use overterm_docker::fake::{FakeContainer, FakeEngine};
use overterm_docker::model::{DockerModel, Options};
use overterm_docker::usage::{Timing, UsageMonitor};
use overterm_net::Net;
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};

use crate::page::{DockerPage, Tab};
use crate::rows::{Col, Name, Row, Section, Tone};
use crate::{DOCKER, Docker, Typed};

mod agents;
#[cfg(unix)]
mod compose;
mod database;
mod dots;
mod here;
mod rail;
#[cfg(unix)]
mod registry;
#[cfg(unix)]
mod sections;
mod switcher;
mod verbs;

pub struct Fake {
    pub engine: FakeEngine,
    _folder: Option<tempfile::TempDir>,
}

#[cfg(unix)]
pub fn fake(containers: Vec<FakeContainer>) -> Fake {
    let folder = tempfile::tempdir().expect("a folder");
    let engine = FakeEngine::unix(&folder.path().join("docker.sock"), containers).expect("a fake");
    engine.hold_events();
    Fake { engine, _folder: Some(folder) }
}

#[cfg(not(unix))]
pub fn fake(containers: Vec<FakeContainer>) -> Fake {
    let engine = FakeEngine::tcp(containers).expect("a fake");
    engine.hold_events();
    Fake { engine, _folder: None }
}

fn exited(id: &str, name: &str) -> FakeContainer {
    let mut container = FakeContainer::new(id, name, "alpine:3");
    container.state = "exited".into();
    container
}

/// A shop's compose project — web running, db running, worker exited — and
/// a container of no project.
pub fn shop() -> Vec<FakeContainer> {
    let mut web =
        FakeContainer::new("w1", "shop-web-1", "nginx:1.27").service("shop", "web", "/work/shop");
    web.ports = vec![(80, Some(8080))];
    web.log = vec![(false, "listening on :80".into()), (true, "error: no favicon".into())];
    let db =
        FakeContainer::new("d1", "shop-db-1", "postgres:16").service("shop", "db", "/work/shop");
    let worker = exited("k1", "shop-worker-1").service("shop", "worker", "/work/shop");
    let redis = FakeContainer::new("r1", "cache", "redis:7");
    vec![web, db, worker, redis]
}

/// What the window asks of the app, with nothing of it but the page.
struct Scripted {
    hub: Entity<Docker>,
    page: RefCell<Option<Entity<DockerPage>>>,
    rail: RefCell<Option<Entity<crate::rail::Rail>>>,
    /// What `d` found, handed to the Database page.
    found: Rc<RefCell<Vec<overterm_docker::database::guess::Guess>>>,
    typed: Rc<RefCell<Vec<Typed>>>,
    /// What the detail's Terminal tab ran.
    shelled: Rc<RefCell<Vec<Typed>>>,
    /// What was handed to an agent.
    told: Rc<RefCell<Vec<overterm_agents::brief::Brief>>>,
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn ask_agent(
        &self,
        brief: overterm_agents::brief::Brief,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
        self.told.borrow_mut().push(brief);
    }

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
        let typed = self.typed.clone();
        let types: crate::Types = Rc::new(move |_, line, _, _| typed.borrow_mut().push(line));
        let shelled = self.shelled.clone();
        let shells: crate::Shells = Rc::new(move |workspace, line, window, cx| {
            shelled.borrow_mut().push(line);
            workspace.loose_terminal(None, window, cx)
        });
        let found = self.found.clone();
        let database: crate::OpensDatabase =
            Rc::new(move |_, guess, _, _| found.borrow_mut().push(guess));
        let (page, rail, slot) =
            crate::panels(self.hub.clone(), types, shells, Some(database), window, cx);
        self.page.replace(Some(page.0.clone()));
        self.rail.replace(Some(rail.0.clone()));
        // The sidebar's first is on screen from the start: never the rail.
        let tabs = Rc::new(overterm_window::TabList::new(cx));
        vec![tabs, Rc::new(page), Rc::new(rail), Rc::new(slot)]
    }

    fn perform(&self, _: &ghostty_config::Action, _: &Workspace, _: &mut App) {}
}

pub struct Stage {
    pub cx: VisualTestContext,
    pub window: WindowHandle<Workspace>,
    pub fake: Fake,
    pub hub: Entity<Docker>,
    host: Rc<Scripted>,
}

impl Stage {
    /// The page isn't on screen yet.
    pub fn new(cx: &mut TestAppContext) -> Self {
        Self::with(shop(), cx)
    }

    pub fn with(containers: Vec<FakeContainer>, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let fake = fake(containers);
        fake.engine.set_usage("w1", 12.5, 96 << 20);
        let host = fake.engine.host();
        let endpoint =
            Endpoint { address: Endpoint::address_of(&host), context: None, source: "test".into() };
        let resolve = Arc::new(move || Some(endpoint.clone()));
        let mut options = Options::new(Net::new().unwrap(), resolve);
        options.retries = vec![Duration::from_millis(50)];
        options.burst = Duration::from_millis(20);
        options.poll = Duration::from_secs(60);
        let model = DockerModel::new(options);
        let timing = Timing {
            interval: Duration::from_millis(100),
            first: Duration::from_millis(50),
            timeout: Duration::from_secs(5),
        };
        let usage = UsageMonitor::with(model.clone(), timing);
        let hub = cx.update(|cx| cx.new(|cx| Docker::over(model, usage, cx)));
        let host = Rc::new(Scripted {
            hub: hub.clone(),
            page: RefCell::default(),
            rail: RefCell::default(),
            found: Rc::default(),
            typed: Rc::default(),
            shelled: Rc::default(),
            told: Rc::default(),
        });
        let made = host.clone();
        let window = cx.open_window(size(px(1_300.), px(800.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            let panels = [&DOCKER, &crate::RAIL, &crate::SLOT];
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &panels, cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, fake, hub, host };
        stage.window.update(&mut stage.cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
        stage.cx.run_until_parked();
        stage
    }

    /// With the containers listed.
    pub fn shown(cx: &mut TestAppContext) -> Self {
        let mut stage = Self::new(cx);
        stage.toggle();
        stage.until("the containers are there", |it| it.containers().len() == 4);
        stage
    }

    pub fn toggle(&mut self) {
        let window = self.window;
        window.update(&mut self.cx, |it, window, cx| it.show_panel("docker", window, cx)).unwrap();
        self.cx.run_until_parked();
    }

    pub fn page(&self) -> Entity<DockerPage> {
        self.host.page.borrow().clone().unwrap()
    }

    pub fn rail(&self) -> Entity<crate::rail::Rail> {
        self.host.rail.borrow().clone().unwrap()
    }

    pub fn update<R>(
        &mut self,
        update: impl FnOnce(&mut DockerPage, &mut Window, &mut Context<DockerPage>) -> R,
    ) -> R {
        let page = self.page();
        self.cx.update(|window, cx| page.update(cx, |it, cx| update(it, window, cx)))
    }

    /// Waits for what comes by the engine's threads, which are real ones.
    pub fn until(&mut self, what: &str, mut is_so: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        loop {
            self.cx.executor().advance_clock(Duration::from_millis(150));
            self.cx.run_until_parked();
            if is_so(self) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "never so: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// The rows' names as the first column says them, headings too.
    pub fn names(&mut self) -> Vec<String> {
        self.update(|it, _, cx| {
            let made = it.made(cx);
            it.rows().iter().map(|row| row.text(Col::Name, &made)).collect()
        })
    }

    pub fn containers(&mut self) -> Vec<String> {
        self.update(|it, _, _| {
            let rows = it.rows().iter();
            rows.filter_map(|row| match row {
                Row::Container { container, .. } => Some(container.name()),
                _ => None,
            })
            .collect()
        })
    }

    pub fn cell(&mut self, name: &str, column: Col) -> String {
        self.update(|it, _, cx| {
            let made = it.made(cx);
            let row = it.rows().iter().find(|row| row.text(Col::Name, &made) == name);
            row.map(|row| row.text(column, &made)).unwrap_or_default()
        })
    }

    pub fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    pub fn types(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    pub fn asked(&self, what: &str) -> usize {
        self.fake.engine.requests().iter().filter(|it| it.path.contains(what)).count()
    }

    pub fn typed(&self) -> Vec<Typed> {
        self.host.typed.borrow().clone()
    }

    pub fn found(&self) -> Vec<overterm_docker::database::guess::Guess> {
        self.host.found.borrow().clone()
    }

    pub fn told(&self) -> Vec<overterm_agents::brief::Brief> {
        self.host.told.borrow().clone()
    }

    pub fn shelled(&self) -> Vec<Typed> {
        self.host.shelled.borrow().clone()
    }

    /// Chooses the row of that name, the keyboard on the list.
    pub fn choose(&mut self, name: &str) {
        self.update(|it, window, cx| {
            let made = it.made(cx);
            let at = it.rows().iter().position(|row| row.text(Col::Name, &made) == name);
            let name = it.rows()[at.expect("a row of that name")].name();
            it.part_mut().listing.chosen.one(name);
            window.focus(&it.focus, cx);
            cx.notify();
        });
        self.cx.run_until_parked();
    }

    /// The keyboard on the list.
    pub fn focus(&mut self) {
        self.update(|it, window, cx| window.focus(&it.focus, cx));
    }

    pub fn said(&mut self) -> Option<String> {
        self.update(|it, _, _| it.said.clone())
    }

    pub fn opened(&mut self) -> Option<Name> {
        self.update(|it, _, _| it.opened.clone())
    }
}

#[gpui::test]
fn nothing_is_read_before_it_is_shown(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.executor().advance_clock(Duration::from_secs(60));
    stage.cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(100));
    assert!(stage.fake.engine.requests().is_empty(), "{:?}", stage.fake.engine.requests());
    stage.toggle();
    stage.until("listed", |it| it.containers().len() == 4);
    assert_eq!(stage.hub.read_with(&stage.cx, |it, _| it.model().unwrap().viewer_count()), 1);
    // Images and volumes aren't asked for before their section shows.
    assert_eq!(stage.asked("/images/json"), 0);
    assert_eq!(stage.asked("/volumes"), 0);
}

#[gpui::test]
fn containers_are_grouped_by_project_and_fold(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    assert_eq!(
        stage.names(),
        ["shop", "shop-db-1", "shop-web-1", "shop-worker-1", "Other containers", "cache"]
    );
    let said = stage.update(|it, _, _| match &it.rows()[0] {
        Row::Group(group) => group.said.clone(),
        _ => String::new(),
    });
    assert_eq!(said, "2 of 3 running · /work/shop");
    assert_eq!(stage.cell("shop-web-1", Col::Ports), "8080→80");
    assert!(stage.cell("shop-worker-1", Col::State).starts_with("Exited"));
    // ← on a project folds it.
    stage.choose("shop");
    stage.keys("left");
    assert_eq!(stage.names(), ["shop", "Other containers", "cache"]);
    stage.keys("right");
    assert_eq!(stage.containers().len(), 4);
}

#[gpui::test]
fn the_filter_is_each_sections_own(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.focus();
    stage.keys("/");
    stage.types("status:running");
    assert_eq!(stage.containers(), ["shop-db-1", "shop-web-1", "cache"]);
    stage.keys("enter");
    stage.update(|it, _, cx| it.set_filter("project:shop -web", cx));
    assert_eq!(stage.containers(), ["shop-db-1", "shop-worker-1"]);
    assert!(stage.update(|it, _, cx| it.counted(cx)).starts_with("2 of 4 containers"));
    // Another section has a filter of its own, and lists only once shown.
    stage.keys("2");
    stage.until("images listed", |it| it.names() == ["fake:latest"]);
    assert_eq!(stage.update(|it, _, cx| it.filter.read(cx).text().to_owned()), "");
    stage.keys("1");
    let filter = stage.update(|it, _, cx| it.filter.read(cx).text().to_owned());
    assert_eq!(filter, "project:shop -web");
    assert_eq!(stage.containers(), ["shop-db-1", "shop-worker-1"]);
}

#[gpui::test]
fn the_command_bar_goes_to_a_section_and_filters(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.focus();
    stage.keys(":");
    stage.types("volumes data");
    stage.keys("enter");
    stage.until("volumes listed", |it| it.names() == ["data"]);
    assert_eq!(stage.update(|it, _, _| it.section), Section::Volumes);
    stage.keys("?");
    assert!(stage.update(|it, _, _| it.shows_keys));
    stage.keys("escape");
    assert!(!stage.update(|it, _, _| it.shows_keys));
}

#[gpui::test]
fn the_use_is_read_only_while_containers_shows(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.until("web's CPU", |it| it.cell("shop-web-1", Col::Cpu) == "12.5%");
    assert_eq!(stage.cell("shop-worker-1", Col::Cpu), "", "a stopped one has none");
    assert!(stage.hub.read_with(&stage.cx, |it, _| it.reads_use()));
    stage.update(|it, window, cx| it.go(Section::Networks, window, cx));
    assert!(!stage.hub.read_with(&stage.cx, |it, _| it.reads_use()), "another section stops it");
    std::thread::sleep(Duration::from_millis(200));
    let asked = stage.asked("/stats");
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(stage.asked("/stats"), asked);
    stage.update(|it, window, cx| it.go(Section::Containers, window, cx));
    stage.until("read again", |it| it.asked("/stats") > asked);
    // Hidden, the page lets everything go.
    stage.toggle();
    let hub = stage.hub.read_with(&stage.cx, |it, _| {
        (it.reads_use(), it.is_shown(), it.model().unwrap().viewer_count())
    });
    assert_eq!(hub, (false, false, 0));
    std::thread::sleep(Duration::from_millis(200));
    let asked = stage.asked("/stats");
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(stage.asked("/stats"), asked, "nothing is read while it is hidden");
}

#[gpui::test]
fn the_detail_follows_the_selection(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("shop-db-1");
    stage.keys("enter");
    assert_eq!(stage.opened(), Some(Name::Container("d1".into())));
    // Once open, a press elsewhere is the detail of what it chose.
    stage.update(|it, window, cx| {
        use overterm_resource_list::Lists as _;
        it.pressed(2, window, cx);
    });
    assert_eq!(stage.opened(), Some(Name::Container("w1".into())));
    stage.keys("escape");
    assert_eq!(stage.opened(), None);
    stage.choose("cache");
    stage.keys("space");
    assert_eq!(stage.opened(), Some(Name::Container("r1".into())));
    stage.keys("space");
    assert_eq!(stage.opened(), None);
}

#[gpui::test]
fn a_containers_events_are_kept(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("cache");
    stage.keys("enter");
    stage.update(|it, _, cx| it.set_tab(Tab::Events, cx));
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Events);
    stage.fake.engine.set_state("r1", "exited");
    stage.until("its death kept", |it| {
        it.hub.read_with(&it.cx, |hub, _| hub.events.of_container("r1").len()) == 1
    });
    let said =
        stage.hub.read_with(&stage.cx, |it, _| it.events.of_container("r1")[0].summary.clone());
    assert_eq!(said, "Died");
    // A project's row has no image to scan.
    stage.choose("shop");
    stage.keys("v");
    assert_eq!(stage.said().as_deref(), Some("v is an image's or a container's: select one"));
}

#[gpui::test]
fn a_log_is_followed_only_while_its_tab_shows(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    assert_eq!(stage.asked("/logs"), 0);
    stage.choose("shop-web-1");
    stage.keys("l");
    let count = |it: &DockerPage, cx: &gpui::App| it.logs.pane.read(cx).feed().lines().len();
    stage.until("its lines", |it| it.update(|it, _, cx| count(it, cx)) == 2);
    let lines = stage.update(|it, _, cx| {
        let pane = it.logs.pane.read(cx);
        pane.feed().lines().iter().map(|it| it.message.clone()).collect::<Vec<_>>()
    });
    assert_eq!(lines, ["listening on :80", "error: no favicon"]);
    assert_eq!(stage.asked("/containers/w1/logs"), 1);
    stage.update(|it, _, cx| it.set_tab(Tab::Overview, cx));
    assert!(!stage.update(|it, _, _| it.logs.is_following()), "another tab lets it go");
    stage.update(|it, _, cx| it.set_tab(Tab::Logs, cx));
    assert!(stage.update(|it, _, _| it.logs.is_following()), "followed again");
    stage.toggle();
    assert!(!stage.update(|it, _, _| it.logs.is_following()), "a hidden page follows nothing");
}

#[gpui::test]
fn a_shell_and_a_log_are_typed_into_a_tab(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("shop-web-1");
    stage.update(|it, window, cx| {
        it.run(crate::verbs::Does::Type(crate::verbs::Line::Shell), window, cx);
    });
    stage.keys("t");
    let typed: Vec<String> = stage.typed().into_iter().map(|it| it.line).collect();
    assert_eq!(
        typed,
        [
            "docker exec -it shop-web-1 sh -c 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'",
            "docker logs -f --tail 200 shop-web-1",
        ]
    );
    assert_eq!(stage.typed()[0].folder.as_deref(), Some(Path::new("/work/shop")));
    stage.choose("shop-worker-1");
    stage.keys("e");
    assert_eq!(stage.typed().len(), 2, "a stopped one has no shell");
    assert!(stage.shelled().is_empty());
    let said = stage.said();
    assert_eq!(said.as_deref(), Some("shop-worker-1 isn't running: a shell needs it running"));
    let requests = stage.fake.engine.requests();
    assert!(requests.iter().all(|it| !it.path.contains("/exec")), "nothing run here");
}

#[gpui::test]
fn a_shell_in_the_detail_stays_and_moves_to_a_tab(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.choose("shop-web-1");
    stage.keys("e");
    let shelled = stage.shelled();
    assert_eq!(
        shelled.iter().map(|it| it.line.as_str()).collect::<Vec<_>>(),
        [
            "exec docker exec -it shop-web-1 sh -c 'command -v bash >/dev/null 2>&1 && exec bash || exec sh'"
        ]
    );
    assert_eq!(shelled[0].folder.as_deref(), Some(Path::new("/work/shop")));
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Terminal);
    assert!(stage.update(|it, _, _| it.shells.contains_key("w1")));
    // Another container, another tab: the shell stays, and `e` shows it again.
    stage.choose("cache");
    stage.update(|it, _, cx| it.open_detail(Name::Container("r1".into()), cx));
    stage.choose("shop-web-1");
    stage.keys("e");
    assert_eq!(stage.shelled().len(), 1, "the live one shown, none opened");
    // Its shell ends: it says so, and goes with its container.
    let pane = stage.update(|it, _, _| it.shells["w1"].pane.clone());
    stage.cx.update(|_, cx| pane.update(cx, |_, cx| cx.emit(overterm_terminal::PaneEvent::Closed)));
    assert!(stage.update(|it, _, _| it.shells["w1"].ended));
    // Opened again, then moved into the strip.
    stage.update(|it, window, cx| {
        it.shells.remove("w1");
        let container = it.opened_container(cx).unwrap();
        it.open_shell_here(&container, window, cx);
    });
    let tabs = |stage: &mut Stage| {
        let window = stage.window;
        window.read_with(&stage.cx, |it, _| it.tabs().len()).unwrap()
    };
    let before = tabs(&mut stage);
    stage.update(|it, window, cx| it.move_shell_to_tab("w1", window, cx));
    stage.cx.run_until_parked();
    assert_eq!(tabs(&mut stage), before + 1);
    assert!(stage.update(|it, _, _| it.shells.is_empty() && it.tab == Tab::Overview));
}

#[gpui::test]
fn an_engine_that_goes_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let (words, _) = stage.update(|it, _, cx| it.engine_words(cx));
    assert!(words.contains("API 1.44"), "{words}");
    stage.fake.engine.end_events();
    let gone = std::mem::replace(&mut stage.fake, fake(Vec::new()));
    drop(gone);
    stage.until("it is down", |it| it.update(|it, _, cx| it.engine_words(cx)).1 == Tone::Failed);
}

#[gpui::test]
fn inspect_shows_the_json_with_its_secrets_hidden(cx: &mut TestAppContext) {
    let mut containers = shop();
    containers[0].env = vec!["POSTGRES_PASSWORD=hunter22".into(), "PATH=/bin".into()];
    let mut stage = Stage::with(containers, cx);
    stage.toggle();
    stage.until("the containers are there", |it| it.containers().len() == 4);
    stage.choose("shop-web-1");
    stage.keys("y");
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Inspect);
    stage.until("its JSON", |it| it.update(|it, _, _| it.inspect.outline().is_some()));
    let text = stage.update(|it, _, _| it.inspect.outline().unwrap().lines.join("\n"));
    assert!(text.contains("\"POSTGRES_PASSWORD=••••••\""), "{text}");
    assert!(!text.contains("hunter22") && text.contains("PATH=/bin"));
    // Folded to its top-level keys, a search opens what holds it.
    let shown = |stage: &mut Stage| stage.update(|it, _, cx| it.inspect.visible(cx).len());
    let all = shown(&mut stage);
    stage.update(|it, _, _| it.inspect.fold(Some(1)));
    let folded = shown(&mut stage);
    assert!(folded < all, "{folded} of {all}");
    stage.update(|it, _, cx| it.inspect.find.update(cx, |it, cx| it.set_text("PATH=", cx)));
    assert!(shown(&mut stage) > folded);
    let lines = stage.update(|it, _, cx| it.inspect.visible(cx));
    assert!(lines.iter().any(|it| it.text.contains("PATH=/bin")));
    // A project's row has no JSON of its own.
    stage.choose("shop");
    stage.keys("y");
    assert_eq!(stage.said().as_deref(), Some("y is a container's: select one"));
}

#[gpui::test]
fn files_are_listed_and_copied_in_when_asked(cx: &mut TestAppContext) {
    let mut containers = shop();
    containers[0] = containers[0].clone().file("/etc/nginx/nginx.conf", "worker_processes 1;\n");
    containers[0].changes = vec![("/etc/nginx".into(), 0)];
    let mut stage = Stage::with(containers, cx);
    stage.toggle();
    stage.until("the containers are there", |it| it.containers().len() == 4);
    stage.choose("shop-web-1");
    stage.keys("f");
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Files);
    let names = |stage: &mut Stage| {
        stage.update(|it, _, _| match &it.files.entries {
            Some(Ok(entries)) => entries.iter().map(|it| it.name.clone()).collect::<Vec<_>>(),
            _ => Vec::new(),
        })
    };
    stage.until("the root", |it| names(it) == ["etc"]);
    stage.update(|it, window, cx| it.entry_pressed(0, true, window, cx));
    stage.until("into etc", |it| names(it) == ["nginx"]);
    assert_eq!(stage.update(|it, _, _| it.files.folder.clone()), "/etc");
    // Copied in, asked first: nothing is sent before the yes.
    let here = tempfile::tempdir().unwrap();
    std::fs::write(here.path().join("extra.conf"), "x").unwrap();
    let plan = overterm_docker::copy_in::plan(&[here.path().join("extra.conf")]).unwrap();
    stage.update(|it, window, cx| it.ask_copy_in(plan, window, cx));
    let puts =
        |stage: &Stage| stage.fake.engine.requests().iter().filter(|it| it.method == "PUT").count();
    assert_eq!(puts(&stage), 0);
    stage.answer("say yes");
    stage.until("copied", |it| names(it) == ["nginx", "extra.conf"]);
    assert_eq!(puts(&stage), 1);
    assert_eq!(stage.said().as_deref(), Some("Copied extra.conf."));
    // What changed since it started.
    stage.update(|it, _, cx| {
        it.files.showing_changes = true;
        it.read_files(cx);
    });
    stage.until("its changes", |it| {
        it.update(|it, _, _| matches!(&it.files.changes, Some(Ok(changes)) if changes.len() == 1))
    });
}

#[gpui::test]
fn a_projects_detail_merges_its_services_logs(cx: &mut TestAppContext) {
    let mut containers = shop();
    containers[1].log = vec![(false, "database system is ready".into())];
    let mut stage = Stage::with(containers, cx);
    stage.toggle();
    stage.until("the containers are there", |it| it.containers().len() == 4);
    stage.choose("shop");
    stage.keys("enter");
    assert_eq!(stage.opened(), Some(Name::Group("project:shop".into())));
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Logs, "a project opens on its logs");
    let lines = |it: &mut Stage| {
        it.update(|it, _, cx| {
            let pane = it.logs.pane.read(cx);
            let lines = pane.feed().lines().iter();
            let mut said: Vec<String> = lines
                .map(|it| format!("{}: {}", it.source.clone().unwrap_or_default(), it.message))
                .collect();
            said.sort();
            said
        })
    };
    // Each line with its service; only what runs is followed: the exited
    // worker isn't.
    stage.until("every running service's lines", |it| {
        let lines = lines(it);
        ["db: database system is ready", "web: error: no favicon", "web: listening on :80"]
            .iter()
            .all(|line| lines.iter().any(|it| it == line))
    });
    assert!(stage.asked("/containers/d1/logs") >= 1 && stage.asked("/containers/w1/logs") >= 1);
    assert_eq!(stage.asked("/containers/k1/logs"), 0);
    // A service that starts is followed too.
    stage.fake.engine.set_state("k1", "running");
    stage.fake.engine.emit("container", "start", "k1");
    stage.until("the worker followed", |it| it.asked("/containers/k1/logs") >= 1);
    // Another tab lets them all go.
    stage.update(|it, _, cx| it.set_tab(Tab::Services, cx));
    assert!(!stage.update(|it, _, _| it.logs.is_following()));
    let titles = stage.update(|it, _, cx| {
        let project = it.opened_project(cx).unwrap();
        let web = project.services.iter().find(|it| it.name == "web").unwrap();
        it.service_verbs(&project, web, cx).into_iter().map(|it| it.title).collect::<Vec<_>>()
    });
    assert_eq!(
        titles,
        [
            "Rebuild and Start in a Tab",
            "Restart",
            "Show Its Logs",
            "Follow Logs in a Tab",
            "Pull in a Tab",
            "Run a One-Off in a Tab",
            "Copy Name"
        ]
    );
    // A service's pull is typed in the project's folder, for that service.
    stage.update(|it, window, cx| {
        let project = it.opened_project(cx).unwrap();
        it.run(crate::verbs::Does::Service(project, "web".into(), "pull"), window, cx);
    });
    let typed = stage.typed();
    let last = typed.last().expect("a line typed");
    assert!(last.line.ends_with("pull web"), "{}", last.line);
    assert_eq!(last.folder.as_deref(), Some(Path::new("/work/shop")));
    // Show Its Logs: the Logs tab, narrowed to the service.
    stage.update(|it, window, cx| {
        it.run(crate::verbs::Does::ShowLogs("shop".into(), "db".into()), window, cx);
    });
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Logs);
    let source = stage.update(|it, _, cx| it.logs.pane.read(cx).source().map(str::to_owned));
    assert_eq!(source.as_deref(), Some("db"));
    // Its events are the project's.
    stage.update(|it, _, cx| it.set_tab(Tab::Events, cx));
    stage.fake.engine.set_state("d1", "exited");
    stage.fake.engine.emit("container", "die", "d1");
    stage.until("its death kept", |it| {
        it.hub.read_with(&it.cx, |hub, _| {
            hub.events.of_project("shop").iter().any(|it| it.container == "d1" && it.verb == "die")
        })
    });
    // A container of it pressed is its detail.
    stage.update(|it, _, cx| it.open_detail(Name::Container("w1".into()), cx));
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Events, "a container has Events too");
}

#[gpui::test]
fn a_projects_graph_lays_its_services_out_by_what_they_wait_for(cx: &mut TestAppContext) {
    let mut containers = shop();
    containers[0]
        .labels
        .insert("com.docker.compose.depends_on".into(), "db:service_started:false".into());
    let mut stage = Stage::with(containers, cx);
    stage.toggle();
    stage.until("the containers are there", |it| it.containers().len() == 4);
    stage.choose("shop");
    stage.keys("enter");
    stage.update(|it, window, cx| it.press_node("docker.tab.graph", window, cx).unwrap().unwrap());
    assert_eq!(stage.update(|it, _, _| it.tab), Tab::Graph);
    let nodes = stage.update(|it, _, cx| it.nodes(cx));
    let said = |id: &str| nodes.iter().find(|it| it.id == id).map(|it| it.text.clone());
    assert_eq!(said("docker.graph").as_deref(), Some("web → db"));
    assert_eq!(said("docker.graph.db").as_deref(), Some("db, Running, column 0"));
    assert_eq!(said("docker.graph.web").as_deref(), Some("web, Running, column 1, 8080→80"));
    assert_eq!(said("docker.graph.worker").as_deref(), Some("worker, Stopped, column 0"));
    // A node pressed opens its service's container.
    stage.update(|it, window, cx| it.press_node("docker.graph.db", window, cx).unwrap().unwrap());
    assert_eq!(stage.opened(), Some(Name::Container("d1".into())));
}

#[test]
fn a_projects_subtitle_says_where_and_how_much() {
    let mut project = overterm_docker::compose::ComposeProject {
        name: "shop".into(),
        working_dir: Some("/Users/me/work/shop".into()),
        config_files: Vec::new(),
        services: Vec::new(),
        planned: false,
    };
    assert_eq!(
        crate::project::subtitle(&project, Some("/Users/me")),
        "~/work/shop  —  0 of 0 running"
    );
    project.planned = true;
    project.working_dir = None;
    assert_eq!(crate::project::subtitle(&project, None), "not created: 0 services");
}
