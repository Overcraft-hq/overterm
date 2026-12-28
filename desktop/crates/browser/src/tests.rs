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
        vec![Rc::new(panel)]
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
