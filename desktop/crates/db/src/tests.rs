//! The page in a test window, over SQLite files in a folder of the test's own
//! and secrets in memory: never a server, the person's keychain or their
//! connections.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    App, Context, Entity, Modifiers, TestAppContext, VisualTestContext, Window, WindowHandle, px,
    size,
};
use overterm_database::connection::{Connection, Kind};
use overterm_database::store::{SecretKind, Store};
use overterm_database::tunnel::{Ssh, Tunnels};
use overterm_database_drivers::Drivers;
use overterm_database_http::aws::AwsProfiles;
use overterm_database_mongo::dns::SystemDns;
use overterm_net::Net;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::secrets::{MemorySecrets, SecretStore};
use overterm_platform::{App as PlatformApp, Platform};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Confirmation, Host, Item, Panel, Runs, Takes, Workspace};

use crate::page::DatabasePage;
use crate::session::State;
use crate::sheet::ConnectionSheet;
use crate::tree::Node;
use crate::{DATABASE, DatabasePanel, Databases};

mod agents;
mod console;
mod described;
mod editing;
mod found;
mod grid;
mod kept;
mod observe;
mod redis;
mod server;
mod sessions;
mod storage;

struct Scripted {
    hub: Entity<Databases>,
    page: RefCell<Option<Entity<DatabasePage>>>,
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
        let page = DatabasePanel::new(self.hub.clone(), window, cx);
        self.page.replace(Some(page.0.clone()));
        vec![Rc::new(page)]
    }

    fn perform(&self, _: &ghostty_config::Action, _: &Workspace, _: &mut App) {}
}

pub struct Stage {
    pub cx: VisualTestContext,
    pub window: WindowHandle<Workspace>,
    pub hub: Entity<Databases>,
    pub secrets: Arc<MemorySecrets>,
    pub folder: tempfile::TempDir,
    host: Rc<Scripted>,
    _runtime: tokio::runtime::Runtime,
}

fn drivers(desk: &Path, runtime: &tokio::runtime::Runtime) -> Drivers {
    let platform = Platform::isolated(PlatformApp::OVERTERM).unwrap();
    Drivers {
        net: Net::new().unwrap(),
        runtime: runtime.handle().clone(),
        processes: Processes::new(Guard::Nobody).unwrap(),
        home: desk.to_owned(),
        ssh: Ssh::new(platform.environment(), desk, desk, None, "ot-run-1-a"),
        tunnels: Tunnels::default(),
        aws: Arc::new(AwsProfiles::new(desk, None)),
        gcloud: None,
        bigquery_api: "http://127.0.0.1:9".into(),
        gcs_api: "http://127.0.0.1:9".into(),
        dns: Arc::new(SystemDns),
    }
}

/// A SQLite connection to a file in the test's folder.
pub fn sqlite(id: &str, name: &str, file: &str) -> Connection {
    let mut connection = Connection::new(id, name, Kind::Sqlite);
    connection.file_path = format!("~/{file}");
    connection
}

impl Stage {
    pub fn new(connections: Vec<Connection>, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let folder = tempfile::tempdir().unwrap();
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let secrets = Arc::new(MemorySecrets::new());
        let shared: Arc<dyn SecretStore> = secrets.clone();
        let mut store = Store::open(folder.path().join("connections.json"), shared, "test.app");
        for connection in connections {
            store.save(connection, &[]).unwrap();
        }
        let drivers = drivers(folder.path(), &runtime);
        let hub = cx.update(|cx| Databases::over(store, drivers, cx));
        let consoles = folder.path().join("Consoles");
        cx.update(|cx| hub.update(cx, |it, _| it.consoles = Some(consoles)));
        let host = Rc::new(Scripted { hub: hub.clone(), page: RefCell::default() });
        let made = host.clone();
        let window = cx.open_window(size(px(1_200.), px(800.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_editor::init(cx);
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&DATABASE], cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, hub, secrets, folder, host, _runtime: runtime };
        stage.window.update(&mut stage.cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
        stage.cx.run_until_parked();
        stage
    }

    pub fn toggle(&mut self) {
        let window = self.window;
        window
            .update(&mut self.cx, |it, window, cx| it.show_panel("database", window, cx))
            .unwrap();
        self.cx.run_until_parked();
    }

    pub fn page(&self) -> Entity<DatabasePage> {
        self.host.page.borrow().clone().unwrap()
    }

    pub fn update<R>(
        &mut self,
        update: impl FnOnce(&mut DatabasePage, &mut Window, &mut Context<DatabasePage>) -> R,
    ) -> R {
        let page = self.page();
        self.cx.update(|window, cx| page.update(cx, |it, cx| update(it, window, cx)))
    }

    /// Waits for what comes back from the drivers' threads.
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

    pub fn state(&mut self, id: &str) -> Option<State> {
        self.hub.read_with(&self.cx, |it, cx| it.session_of(id).map(|it| it.read(cx).state.clone()))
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

    pub fn sheet(&mut self) -> Option<Entity<ConnectionSheet>> {
        self.update(|it, _, _| it.sheet.as_ref().map(|(sheet, _)| sheet.clone()))
    }

    pub fn file_text(&self) -> String {
        std::fs::read_to_string(self.folder.path().join("connections.json")).unwrap_or_default()
    }
}

#[gpui::test]
fn nothing_is_opened_while_it_is_hidden(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    stage.update(|it, _, cx| {
        let connection = it.connection("1", cx).unwrap();
        it.connect(&connection, cx);
    });
    assert_eq!(stage.state("1"), None, "hidden: no session");
    assert!(!stage.folder.path().join("shop.db").exists());
    stage.toggle();
    assert_eq!(stage.words(), ["Shop"]);
    stage.choose(Node::Connection("1".into()));
    stage.keys("enter");
    stage.until("open", |it| it.state("1") == Some(State::Open));
    stage.until("its schema listed", |it| it.words() == ["Shop", "main"]);
    assert!(stage.folder.path().join("shop.db").exists());
}

#[gpui::test]
fn a_schema_opens_to_its_tables(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    stage.toggle();
    stage.update(|it, _, cx| it.toggle(&Node::Connection("1".into()), cx));
    stage.until("open", |it| it.state("1") == Some(State::Open));
    stage.until("its schema listed", |it| it.words() == ["Shop", "main"]);
    // The table made through the session itself, so no tool is needed.
    let session = stage.hub.read_with(&stage.cx, |it, _| it.session_of("1").cloned()).unwrap();
    let made = Rc::new(RefCell::new(false));
    let done = made.clone();
    stage.cx.update(|_, cx| {
        session.update(cx, |it, cx| {
            it.run(
                "CREATE TABLE IF NOT EXISTS orders (id INTEGER PRIMARY KEY, total INTEGER)".into(),
                10,
                cx,
                move |_, _| *done.borrow_mut() = true,
            );
        });
    });
    stage.until("made", |_| *made.borrow());
    stage.update(|it, _, cx| it.toggle(&Node::Schema("1".into(), "main".into()), cx));
    stage.until("its tables", |it| it.words() == ["Shop", "main", "orders"]);
    stage.update(|it, _, cx| {
        it.filter.update(cx, |field, cx| field.set_text("nothing", cx));
        it.make(cx);
    });
    assert_eq!(stage.words(), Vec::<String>::new());
}

#[gpui::test]
fn a_new_connection_keeps_its_password_out_of_the_file(cx: &mut TestAppContext) {
    let mut stage = Stage::new(Vec::new(), cx);
    stage.toggle();
    stage.press("new connection");
    let sheet = stage.sheet().expect("the form");
    stage.cx.update(|window, cx| {
        sheet.update(cx, |it, cx| {
            let name = it.fields[&crate::form::Text::Name].clone();
            name.update(cx, |field, cx| field.insert("Orders", cx));
            let user = it.fields[&crate::form::Text::User].clone();
            user.update(cx, |field, cx| field.insert("app", cx));
            let password = it.secrets[&SecretKind::Password].clone();
            window.focus(&gpui::Focusable::focus_handle(password.read(cx), cx), cx);
        });
    });
    stage.cx.run_until_parked();
    stage.types("made-up-pw");
    stage.cx.update(|_, cx| sheet.update(cx, |it, cx| it.save(cx)));
    stage.cx.run_until_parked();
    assert!(stage.sheet().is_none(), "saved and closed");
    let file = stage.file_text();
    assert!(file.contains("\"Orders\""), "{file}");
    assert!(!file.contains("made-up-pw"), "the password isn't in the file");
    let connections = stage.hub.read_with(&stage.cx, |it, _| it.connections());
    let id = connections[0].id.clone();
    let kept = stage.hub.read_with(&stage.cx, |it, _| {
        it.store().secret(SecretKind::Password, &id).unwrap().map(|it| it.expose().to_vec())
    });
    assert_eq!(kept.as_deref(), Some(b"made-up-pw".as_slice()), "in the secret store");
    assert_eq!(stage.words(), ["Orders"]);
}

#[gpui::test]
fn a_connection_found_elsewhere_opens_the_form_filled_in(cx: &mut TestAppContext) {
    let mut stage = Stage::new(Vec::new(), cx);
    let mut connection = Connection::new("unsaved", "shop db", Kind::Postgres);
    (connection.host, connection.user) = ("localhost".into(), "app".into());
    connection.port = Some(5433);
    let found = overterm_database::guess::Guess {
        connection,
        password: Some("made-up-pw".into()),
        note: None,
    };
    stage.cx.update(|window, cx| crate::open_found(found, window, cx));
    stage.cx.run_until_parked();
    let sheet = stage.sheet().expect("the form");
    stage.cx.update(|_, cx| sheet.update(cx, |it, cx| it.save(cx)));
    stage.cx.run_until_parked();
    assert!(stage.sheet().is_none(), "saved and closed");
    let connections = stage.hub.read_with(&stage.cx, |it, _| it.connections());
    assert_eq!(connections.len(), 1);
    assert_ne!(connections[0].id, "unsaved", "an id of its own");
    let id = connections[0].id.clone();
    let kept = stage.hub.read_with(&stage.cx, |it, _| {
        it.store().secret(SecretKind::Password, &id).unwrap().map(|it| it.expose().to_vec())
    });
    assert_eq!(kept.as_deref(), Some(b"made-up-pw".as_slice()), "its password in the store");
    assert!(!stage.file_text().contains("made-up-pw"));
}

#[gpui::test]
fn what_is_missing_is_said_before_saving(cx: &mut TestAppContext) {
    let mut stage = Stage::new(Vec::new(), cx);
    stage.toggle();
    stage.update(|it, window, cx| it.edit(None, window, cx));
    let sheet = stage.sheet().unwrap();
    stage.cx.update(|_, cx| sheet.update(cx, |it, cx| it.save(cx)));
    let problem = stage.cx.update(|_, cx| sheet.read(cx).problem.clone());
    assert_eq!(problem.as_deref(), Some("A name, please."));
    assert!(stage.file_text().is_empty() || !stage.file_text().contains("id"));
    // Another kind takes its own rows.
    stage.cx.update(|_, cx| sheet.update(cx, |it, cx| it.kind(Kind::Sqlite, cx)));
    let has_file =
        stage.cx.update(|_, cx| sheet.read(cx).fields.contains_key(&crate::form::Text::File));
    assert!(has_file);
}

#[gpui::test]
fn a_test_connection_opens_and_closes(cx: &mut TestAppContext) {
    let mut stage = Stage::new(Vec::new(), cx);
    stage.toggle();
    stage.update(|it, window, cx| it.edit(None, window, cx));
    let sheet = stage.sheet().unwrap();
    stage.cx.update(|_, cx| {
        sheet.update(cx, |it, cx| {
            it.kind(Kind::Sqlite, cx);
            it.fields[&crate::form::Text::Name].update(cx, |f, cx| f.insert("Local", cx));
            it.fields[&crate::form::Text::File].update(cx, |f, cx| f.insert("~/tried.db", cx));
        });
    });
    stage.cx.run_until_parked();
    stage.cx.update(|_, cx| sheet.update(cx, |it, cx| it.test(cx)));
    stage.until("tested", |it| it.cx.update(|_, cx| !sheet.read(cx).is_testing()));
    let tested = stage.cx.update(|_, cx| sheet.read(cx).tested.clone()).unwrap();
    assert!(tested.1 && tested.0.starts_with("Connected in"), "{tested:?}");
    assert!(stage.hub.read_with(&stage.cx, |it, _| it.connections().is_empty()), "not saved");
}

#[gpui::test]
fn a_delete_is_asked_first(cx: &mut TestAppContext) {
    let mut stage = Stage::new(vec![sqlite("1", "Shop", "shop.db")], cx);
    stage
        .secrets
        .write(
            &overterm_platform::secrets::SecretName::new("test.app.database", "1|password"),
            "label",
            &overterm_platform::secrets::Secret::from("made-up-pw".to_owned()),
        )
        .unwrap();
    stage.toggle();
    stage.choose(Node::Connection("1".into()));
    stage.keys("backspace");
    let asked = stage.confirming().expect("asked");
    assert_eq!(asked.title.as_ref(), "Delete “Shop”?");
    assert!(asked.is_destructive);
    stage.press("say no");
    assert_eq!(stage.words(), ["Shop"], "Cancel keeps it");
    stage.keys("backspace");
    stage.press("say yes");
    assert!(stage.words().is_empty());
    assert!(!stage.file_text().contains("Shop"));
    let left = stage
        .hub
        .read_with(&stage.cx, |it, _| it.store().secret(SecretKind::Password, "1").unwrap());
    assert!(left.is_none(), "its secret went with it");
}
