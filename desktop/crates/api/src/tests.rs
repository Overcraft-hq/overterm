//! The page in a test window, over a collection in a folder of the test's own
//! and secrets in memory: never a server, the person's keychain or their
//! checkouts.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, Modifiers, TestAppContext, VisualTestContext, Window, WindowHandle, px,
    size,
};
use overterm_platform::secrets::{MemorySecrets, SecretStore};
use overterm_platform::{App as PlatformApp, Platform};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Confirmation, Host, Item, Panel, Runs, Takes, Workspace};

use crate::page::ApiPage;
use crate::request::RequestView;
use crate::tree::Node;
use crate::{API, ApiPanel, Apis};

mod agents;
mod discover;
mod graphql;
mod grpc;
mod grpc_server;
mod manage;
mod mcp;
mod mcp_asks;
mod mock;
mod order;
mod request;
mod secret;
mod send;
mod server;
mod settings;
mod variable;
mod websocket;

struct Scripted {
    hub: Entity<Apis>,
    page: RefCell<Option<Entity<ApiPage>>>,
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
        let page = ApiPanel::new(self.hub.clone(), window, cx);
        self.page.replace(Some(page.0.clone()));
        vec![Rc::new(page)]
    }

    fn perform(&self, _: &ghostty_config::Action, _: &Workspace, _: &mut App) {}
}

/// A checkout with a collection: two requests in a folder, one at the top,
/// two environments.
pub const COLLECTION: &[(&str, &str)] = &[
    (".git/HEAD", "ref: refs/heads/main\n"),
    (
        "api/bruno.json",
        "{\n  \"version\": \"1\",\n  \"name\": \"Shop\",\n  \"type\": \"collection\"\n}\n",
    ),
    ("api/environments/Local.bru", "vars {\n  baseUrl: http://127.0.0.1:9\n}\n"),
    (
        "api/environments/Staging.bru",
        "vars {\n  baseUrl: http://127.0.0.1:9\n}\nvars:secret [\n  token\n]\n",
    ),
    (
        "api/users/folder.bru",
        "meta {\n  name: Users\n}\n\nheaders {\n  X-Team: shop\n}\n\ndocs {\n  The users.\n}\n",
    ),
    (
        "api/users/list.bru",
        "meta {\n  name: List users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/users\n  body: none\n  auth: none\n}\n\ndocs {\n  # Users\n}\n",
    ),
    (
        "api/users/create.bru",
        "meta {\n  name: Create user\n  type: http\n  seq: 2\n}\n\npost {\n  url: {{baseUrl}}/users\n  body: json\n  auth: none\n}\n\nbody:json {\n  {\"name\": \"Ada\"}\n}\n",
    ),
    (
        "api/health.bru",
        "meta {\n  name: Health\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/health\n  body: none\n  auth: none\n}\n",
    ),
];

pub struct Stage {
    pub cx: VisualTestContext,
    pub window: WindowHandle<Workspace>,
    pub hub: Entity<Apis>,
    pub secrets: Arc<MemorySecrets>,
    pub folder: tempfile::TempDir,
    host: Rc<Scripted>,
}

impl Stage {
    pub fn new(cx: &mut TestAppContext) -> Self {
        Self::with(COLLECTION, cx)
    }

    pub fn with(files: &[(&str, &str)], cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let folder = tempfile::tempdir().unwrap();
        for (path, text) in files {
            let path = folder.path().join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let secrets = Arc::new(MemorySecrets::new());
        let shared: Arc<dyn SecretStore> = secrets.clone();
        let platform = Platform::isolated(PlatformApp::OVERTERM).unwrap();
        let hub = cx.update(|cx| Apis::over(platform, shared, cx));
        let host = Rc::new(Scripted { hub: hub.clone(), page: RefCell::default() });
        let made = host.clone();
        let window = cx.open_window(size(px(1_200.), px(800.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_editor::init(cx);
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&API], cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, hub, secrets, folder, host };
        stage.window.update(&mut stage.cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
        stage.cx.run_until_parked();
        stage
    }

    pub fn path(&self, path: &str) -> PathBuf {
        self.folder.path().join(path)
    }

    pub fn toggle(&mut self) {
        let window = self.window;
        window.update(&mut self.cx, |it, window, cx| it.show_panel("api", window, cx)).unwrap();
        self.cx.run_until_parked();
    }

    /// Shown, over the test's checkout, read.
    pub fn shown(&mut self) {
        self.toggle();
        let top = self.folder.path().to_owned();
        self.update(|it, _, cx| it.set_top(Some(top), cx));
        self.until("read", |it| it.update(|page, _, _| !page.collections.is_empty()));
    }

    pub fn page(&self) -> Entity<ApiPage> {
        self.host.page.borrow().clone().unwrap()
    }

    pub fn update<R>(
        &mut self,
        update: impl FnOnce(&mut ApiPage, &mut Window, &mut Context<ApiPage>) -> R,
    ) -> R {
        let page = self.page();
        self.cx.update(|window, cx| page.update(cx, |it, cx| update(it, window, cx)))
    }

    pub fn request<R>(
        &mut self,
        request: &Entity<RequestView>,
        update: impl FnOnce(&mut RequestView, &mut Window, &mut Context<RequestView>) -> R,
    ) -> R {
        self.cx.update(|window, cx| request.update(cx, |it, cx| update(it, window, cx)))
    }

    /// Waits for what comes back from other threads.
    pub fn until(&mut self, what: &str, mut is_so: impl FnMut(&mut Self) -> bool) {
        let start = Instant::now();
        loop {
            self.cx.executor().advance_clock(Duration::from_millis(100));
            self.cx.run_until_parked();
            if is_so(self) {
                return;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "never so: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn words(&mut self) -> Vec<String> {
        self.update(|it, _, _| it.lines.iter().map(|line| line.words.clone()).collect())
    }

    pub fn choose(&mut self, node: Node) {
        self.update(|it, window, cx| {
            it.listing.chosen.one(node);
            window.focus(&it.focus, cx);
            cx.notify();
        });
        self.cx.run_until_parked();
    }

    pub fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    /// ⌘ and a key on a Mac, Ctrl elsewhere, as the app binds them.
    pub fn secondary(&mut self, key: &str) {
        let keys =
            if cfg!(target_os = "macos") { format!("cmd-{key}") } else { format!("ctrl-{key}") };
        self.keys(&keys);
    }

    pub fn types(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    pub fn confirming(&mut self) -> Option<Confirmation> {
        self.window.update(&mut self.cx, |it, _, cx| it.confirmation(cx).cloned()).unwrap()
    }

    pub fn press(&mut self, selector: &'static str) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let at = self.cx.debug_bounds(selector).unwrap_or_else(|| panic!("no {selector}")).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }

    /// The request at `path` opened, and read.
    pub fn open(&mut self, path: &str) -> Entity<RequestView> {
        let path = self.path(path);
        let request = self.update(|it, window, cx| it.open(&path, window, cx));
        let seen = request.clone();
        self.until("the file read", |it| it.cx.update(|_, cx| seen.read(cx).is_read(cx)));
        request
    }

    pub fn text(&mut self, request: &Entity<RequestView>) -> String {
        self.cx.update(|_, cx| request.read(cx).editor.read(cx).text().to_string())
    }

    pub fn file_text(&self, path: &str) -> String {
        std::fs::read_to_string(self.path(path)).unwrap_or_default()
    }
}

#[gpui::test]
fn nothing_is_read_while_it_is_hidden(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let top = stage.folder.path().to_owned();
    stage.update(|it, _, cx| it.set_top(Some(top), cx));
    stage.cx.run_until_parked();
    assert!(stage.words().is_empty(), "hidden: nothing read");
    stage.toggle();
    stage.update(|it, _, cx| it.read(cx));
    stage.until("read", |it| !it.words().is_empty());
    assert_eq!(stage.words(), ["Shop", "Users", "List users", "Create user", "Health"]);
}

#[gpui::test]
fn the_tree_folds_and_filters(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let users = stage.path("api/users");
    stage.choose(Node::Folder(users.clone()));
    stage.keys("left");
    assert_eq!(stage.words(), ["Shop", "Users", "Health"], "← folds the folder");
    stage.keys("right");
    assert_eq!(stage.words(), ["Shop", "Users", "List users", "Create user", "Health"]);
    stage.update(|it, _, cx| {
        it.filter.update(cx, |field, cx| field.set_text("health", cx));
        it.make(cx);
    });
    assert_eq!(stage.words(), ["Shop", "Health"]);
}

#[gpui::test]
fn a_request_opens_from_the_tree(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    stage.choose(Node::Request(stage.path("api/health.bru")));
    stage.keys("enter");
    let request = stage.update(|it, _, _| it.request.and_then(|at| it.requests.get(at).cloned()));
    let request = request.expect("opened");
    stage.until("read", |it| it.cx.update(|_, cx| request.read(cx).is_read(cx)));
    let (name, url) = stage.cx.update(|_, cx| {
        let it = request.read(cx);
        (it.name(), it.url.read(cx).text().to_owned())
    });
    assert_eq!(name, "Health");
    assert_eq!(url, "{{baseUrl}}/health");
}

#[gpui::test]
fn an_environment_is_picked_for_the_session_only(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.shown();
    let collection = stage.update(|it, _, _| it.collections[0].clone());
    assert_eq!(stage.hub.read_with(&stage.cx, |it, _| it.environment(&collection)), None);
    stage.press("environment");
    let root = collection.root.clone();
    stage.cx.update(|_, cx| {
        stage.hub.update(cx, |it, cx| it.pick(&root, Some("Staging".into()), cx));
    });
    assert_eq!(
        stage.hub.read_with(&stage.cx, |it, _| it.environment(&collection)).as_deref(),
        Some("Staging")
    );
    // Nothing of it goes into the collection.
    assert!(!stage.file_text("api/bruno.json").contains("Staging"));
    // A name the collection doesn't have is no pick.
    stage.cx.update(|_, cx| stage.hub.update(cx, |it, cx| it.pick(&root, Some("Gone".into()), cx)));
    assert_eq!(stage.hub.read_with(&stage.cx, |it, _| it.environment(&collection)), None);
}
