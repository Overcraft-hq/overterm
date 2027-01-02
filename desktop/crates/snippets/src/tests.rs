//! A window whose terminals have no programs, the snippets in a folder of the test's own.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, TestAppContext, VisualTestContext, Window, WindowHandle, px, size,
};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};

use crate::list::Line;
use crate::{Form, Kept, List, SNIPPETS, Snippets};

struct Scripted {
    file: PathBuf,
    list: Rc<RefCell<Option<Entity<List>>>>,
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
        let panel = Snippets::new(self.file.clone(), window, cx);
        *self.list.borrow_mut() = Some(panel.list().clone());
        vec![Rc::new(panel)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    list: Entity<List>,
    terminal: Entity<TerminalPane>,
    folder: tempfile::TempDir,
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("support/snippets.json");
        let list = Rc::new(RefCell::new(None));
        let host = Rc::new(Scripted { file, list: list.clone() });
        let window = cx.open_window(size(px(1_200.), px(700.)), |window, cx| {
            Workspace::new(host, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[], cx);
            window.activate_window();
        });
        let id = window.update(&mut cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
        let terminal = window
            .update(&mut cx, |it, _, _| it.terminals().find(|it| it.0 == id).map(|it| it.1.clone()))
            .unwrap()
            .unwrap();
        let list = list.borrow().clone().expect("the panel");
        cx.run_until_parked();
        Self { cx, window, list, terminal, folder }
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        self.window.update(&mut self.cx, update).unwrap()
    }

    fn kept(&mut self) -> Entity<Kept> {
        let list = self.list.clone();
        self.cx.update(|_, cx| list.read(cx).kept.clone())
    }

    fn show(&mut self) {
        self.update(|it, window, cx| it.show_panel(SNIPPETS.id, window, cx));
        self.cx.run_until_parked();
    }

    fn lines(&mut self) -> Vec<Line> {
        let list = self.list.clone();
        self.cx.update(|_, cx| list.read(cx).lines(cx))
    }

    fn form(&mut self) -> Option<Entity<Form>> {
        self.update(|it, _, _| it.laid_over().and_then(|it| it.clone().downcast::<Form>().ok()))
    }

    fn written(&mut self) -> String {
        let terminal = self.terminal.clone();
        let written = self.cx.update(|_, cx| terminal.read(cx).written());
        String::from_utf8_lossy(&written).into_owned()
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    fn typed(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    /// The tab in front in `folder`, below the test's own: said by an OSC 7 URL of a Unix
    /// path.
    #[cfg(unix)]
    fn cd(&mut self, folder: &str) {
        let path = self.folder.path().join(folder);
        let bytes = format!("\x1b]7;file://localhost{}\x07", path.display());
        let terminal = self.terminal.clone();
        self.update(|_, window, cx| {
            terminal.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx))
        });
        self.cx.run_until_parked();
    }
}

fn note(lines: &[Line]) -> Option<&str> {
    lines.iter().find_map(|it| match it {
        Line::Note { text, .. } => Some(text.as_str()),
        _ => None,
    })
}

#[gpui::test]
fn a_first_run_has_none_and_writes_nothing(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    let lines = stage.lines();
    assert!(note(&lines).is_some_and(|it| it.starts_with("No snippets yet")), "{lines:?}");
    assert!(!stage.folder.path().join("support/snippets.json").exists(), "nothing written");
}

#[gpui::test]
fn a_new_one_is_saved_and_runs(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    let kept = stage.kept();
    stage.update(|it, window, cx| crate::edit(&kept, None, it, window, cx));
    stage.cx.run_until_parked();
    assert!(stage.form().is_some(), "asked");
    stage.typed("deploy");
    stage.keys("tab");
    stage.typed("make deploy");
    stage.keys("enter");
    assert!(stage.form().is_none(), "done");
    let lines = stage.lines();
    let Some(Line::Mine(saved)) = lines.first() else { panic!("{lines:?}") };
    assert_eq!((saved.name.as_str(), saved.command.as_str()), ("deploy", "make deploy"));
    let file = std::fs::read_to_string(stage.folder.path().join("support/snippets.json")).unwrap();
    assert!(file.contains("make deploy"), "{file}");
    let line = lines[0].clone();
    let list = stage.list.clone();
    stage.update(|_, window, cx| list.update(cx, |it, cx| it.run(&line, window, cx)));
    stage.cx.run_until_parked();
    let written = stage.written();
    assert!(written.contains("make deploy"), "typed: {written:?}");
    assert!(written.ends_with('\r'), "and run: {written:?}");
}

#[gpui::test]
fn a_placeholder_is_asked_first(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.update(|_, window, cx| {
        let workspace = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            crate::run(&workspace, "echo {{who}} {{who}}", window, cx)
        });
    });
    stage.cx.run_until_parked();
    let form = stage.form().expect("asked first");
    assert_eq!(stage.cx.update(|_, cx| form.read(cx).texts(cx)), [""]);
    assert!(stage.written().is_empty(), "nothing typed yet");
    stage.typed("you");
    stage.keys("enter");
    let written = stage.written();
    assert!(written.contains("echo you you"), "{written:?}");
}

#[cfg(unix)]
#[gpui::test]
fn the_repositorys_own_come_first(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let shop = stage.folder.path().join("shop");
    std::fs::create_dir_all(shop.join(".git")).unwrap();
    std::fs::create_dir_all(shop.join(".overterm")).unwrap();
    let file = r#"{"snippets": [
        {"name": "test", "command": "make test", "group": "Checks"},
        {"name": "serve", "command": "make serve", "description": "the site"}
    ]}"#;
    std::fs::write(shop.join(".overterm/snippets.json"), file).unwrap();
    stage.cd("shop/src");
    stage.show();
    let lines = stage.lines();
    assert_eq!(lines[0], Line::Heading("shop".into()), "{lines:?}");
    // The group of none first, in the file's order.
    let Line::Theirs(first) = &lines[1] else { panic!("{lines:?}") };
    assert_eq!(first.name, "serve");
    assert_eq!(lines[2], Line::Group("Checks".into()));
    assert!(lines.contains(&Line::Heading("My Snippets".into())), "{lines:?}");
    let front = overterm_window::Front { directory: Some(shop.join("src")), file: None };
    let list = stage.list.clone();
    let rows = stage.cx.update(|_, cx| {
        let panel = Snippets(list.clone());
        panel.rows(&front, cx).unwrap()
    });
    stage.cx.run_until_parked();
    let rows = stage.cx.foreground_executor().block_test(rows);
    let titles: Vec<String> = rows.iter().map(|it| it.title.to_string()).collect();
    assert_eq!(titles, ["test", "serve"]);
}

#[cfg(unix)]
#[gpui::test]
fn a_broken_file_is_said_and_never_listed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let shop = stage.folder.path().join("shop");
    std::fs::create_dir_all(shop.join(".git")).unwrap();
    std::fs::create_dir_all(shop.join(".overterm")).unwrap();
    std::fs::write(shop.join(".overterm/snippets.json"), "{\"snippets\": [").unwrap();
    stage.cd("shop");
    stage.show();
    let lines = stage.lines();
    let warned = lines.iter().any(|it| matches!(it, Line::Note { text, warning: true } if text.contains("doesn't read as JSON")));
    assert!(warned, "{lines:?}");
}

#[gpui::test]
fn yours_are_put_in_order_one_onto_another(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let file = stage.folder.path().join("support/snippets.json");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let saved = r#"[{"id": "0B5C4D2E-6F7A-4B8C-9D0E-1F2A3B4C5D6E", "name": "first", "command": "a"},
                    {"id": "1B5C4D2E-6F7A-4B8C-9D0E-1F2A3B4C5D6E", "name": "second", "command": "b"}]"#;
    std::fs::write(&file, saved).unwrap();
    let kept = stage.kept();
    stage.cx.update(|_, cx| kept.update(cx, |it, cx| it.reload(cx)));
    stage.show();
    let names = |stage: &mut Stage| -> Vec<String> {
        stage
            .lines()
            .into_iter()
            .filter_map(|it| match it {
                Line::Mine(it) => Some(it.name),
                _ => None,
            })
            .collect()
    };
    assert_eq!(names(&mut stage), ["first", "second"]);
    // The keyboard in the list, at the first: ⌥↓ moves it below the second.
    let list = stage.list.clone();
    stage.update(|_, window, cx| {
        let focus = list.read(cx).focus.clone();
        window.focus(&focus, cx);
    });
    stage.keys("down");
    stage.keys("alt-down");
    assert_eq!(names(&mut stage), ["second", "first"]);
    let written = std::fs::read_to_string(&file).unwrap();
    assert!(written.find("second") < written.find("first"), "the saved order: {written}");
    stage.keys("alt-up");
    assert_eq!(names(&mut stage), ["first", "second"]);
}
