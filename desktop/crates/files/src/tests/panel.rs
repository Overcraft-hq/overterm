use std::any::Any;
use std::cell::{Cell, RefCell};
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::Duration;

use ghostty_config::Action;
use gpui::{
    AnyView, App, Context, Entity, FocusHandle, MouseButton, MouseDownEvent, MouseUpEvent, Pixels,
    Point, Render, SharedString, Task, TestAppContext, VisualTestContext, Window, div, point,
    prelude::*, px, size,
};
use overterm_platform::Platform;
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, OpenFile, Panel, Runs, Takes, Workspace};

use crate::marks::Mark;
use crate::panel::{Files, FilesPanel};
use crate::tree::Row;
use crate::verbs::What;

pub const APP: overterm_platform::App = overterm_platform::App {
    id: "io.github.overcraft-hq.overterm.files-test",
    name: "Overterm Files Test",
    folder: "overterm-files-test",
};

struct Page(FocusHandle);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.0)
    }
}

/// A file in a tab that shows nothing of it.
struct Note {
    path: PathBuf,
    view: Entity<Page>,
    focus: FocusHandle,
    unsaved: Cell<bool>,
}

impl Item for Note {
    fn view(&self) -> AnyView {
        self.view.clone().into()
    }

    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }

    fn name(&self, _: &App) -> SharedString {
        self.path.file_name().unwrap().to_string_lossy().into_owned().into()
    }

    fn file(&self, _: &App) -> PathBuf {
        self.path.clone()
    }

    fn is_unsaved(&self, _: &App) -> bool {
        self.unsaved.get()
    }

    fn may_close(&self, _: &mut Window, _: &mut App) -> Task<bool> {
        Task::ready(true)
    }

    fn save(&self, _: &mut Window, _: &mut App) {}

    fn apply(&self, _: &TerminalSettings, _: &mut Window, _: &mut App) {}

    fn stays(&self, _: &App) -> Option<&'static str> {
        None
    }

    fn leave_window(&self, _: &mut Window, _: &mut App) {}

    fn enter_window(&self, _: &mut Window, _: &mut Context<Workspace>) {}

    fn as_any(&self) -> &dyn Any {
        self
    }
}

/// What the window asks of the app, with nothing of it but the panel.
pub struct Scripted {
    pub platform: Platform,
    pub settings: TerminalSettings,
    /// The program that files were opened with last, and which were asked to be.
    pub opener: Cell<Option<&'static str>>,
    pub elsewhere: RefCell<Vec<(PathBuf, bool)>>,
}

impl Scripted {
    pub fn new(platform: Platform, settings: TerminalSettings) -> Self {
        let (opener, elsewhere) = Default::default();
        Self { platform, settings, opener, elsewhere }
    }
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(self.settings.clone(), window, cx).map_err(|it| it.to_string())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, file: &Path, _: &mut Window, cx: &mut Context<Workspace>) -> Rc<dyn Item> {
        let focus = cx.focus_handle();
        let view = cx.new(|_| Page(focus.clone()));
        Rc::new(Note { path: file.to_owned(), view, focus, unsaved: Cell::new(false) })
    }

    fn panels(&self, _: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        vec![Rc::new(Files::new(self.platform.clone(), cx))]
    }

    fn opener(&self, _: &App) -> Option<SharedString> {
        self.opener.get().map(Into::into)
    }

    fn open_elsewhere(&self, file: &Path, asks: bool, _: &mut Window, _: &mut Context<Workspace>) {
        self.elsewhere.borrow_mut().push((file.to_owned(), asks));
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

/// A window with a terminal in a folder with these files in it.
pub struct Stage {
    pub cx: VisualTestContext,
    window: Entity<Workspace>,
    files: Entity<FilesPanel>,
    host: Rc<Scripted>,
    pub folder: tempfile::TempDir,
}

pub fn stage(cx: &mut TestAppContext, names: &[&str]) -> Stage {
    // The disk and its watcher answer when they do.
    cx.executor().allow_parking();
    cx.update(gpui_base::init);
    let folder = tempfile::tempdir().unwrap();
    for name in names {
        put(folder.path(), name);
    }
    let platform = Platform::isolated(APP).unwrap();
    let mut files = None;
    let settings = TerminalSettings::default();
    let host = Rc::new(Scripted::new(platform, settings.clone()));
    let window = cx.open_window(size(px(900.), px(500.)), |window, cx| {
        let workspace = Workspace::new(host.clone(), settings, true, window, cx);
        let panel = workspace.shown_panel().unwrap().view().downcast::<FilesPanel>();
        files = panel.ok();
        workspace
    });
    let root = window.root(cx).unwrap();
    let cx = VisualTestContext::from_window(*window, cx);
    let mut stage = Stage { cx, window: root, files: files.unwrap(), host, folder };
    stage.cx.update(|window, _| window.activate_window());
    let top = stage.folder.path().to_owned();
    stage.window(|it, window, cx| {
        it.open_terminal(Some(top), overterm_layout::Opening::Here, None, window, cx);
    });
    stage
}

pub fn put(top: &Path, name: &str) {
    let path = top.join(name);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    if name.ends_with('/') {
        fs::create_dir_all(path).unwrap();
    } else {
        fs::write(path, "").unwrap();
    }
}

/// The file in front has something in it that isn't on the disk.
pub fn leave_unsaved(window: &Workspace) {
    let item = window.front_item().unwrap();
    item.as_any().downcast_ref::<Note>().unwrap().unsaved.set(true);
}

impl Stage {
    pub fn window<R>(
        &mut self,
        does: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let window = self.window.clone();
        let done = self.cx.update(|w, cx| window.update(cx, |it, cx| does(it, w, cx)));
        self.cx.run_until_parked();
        done
    }

    pub fn files<R>(
        &mut self,
        does: impl FnOnce(&mut FilesPanel, &mut Window, &mut Context<FilesPanel>) -> R,
    ) -> R {
        let files = self.files.clone();
        let done = self.cx.update(|w, cx| files.update(cx, |it, cx| does(it, w, cx)));
        self.cx.run_until_parked();
        done
    }

    pub fn rows(&mut self) -> Vec<String> {
        self.files(|it, _, _| {
            let rows = it.tree.rows().iter();
            rows.map(|it| format!("{}{}", " ".repeat(it.depth), it.entry().name)).collect()
        })
    }

    #[track_caller]
    pub fn until(&mut self, what: &str, mut is_so: impl FnMut(&mut Self) -> bool) {
        for _ in 0..2000 {
            self.cx.run_until_parked();
            if is_so(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
            self.cx.executor().advance_clock(Duration::from_millis(50));
        }
        let rows = self.rows();
        let failed = self.files(|it, _, _| (it.failed.clone(), it.deaf.clone()));
        panic!("never: {what}; {rows:?} {failed:?}");
    }

    #[track_caller]
    pub fn until_rows(&mut self, rows: &[&str]) {
        self.until(&format!("{rows:?}"), |it| it.rows() == rows);
    }

    pub fn select(&mut self, name: &str) {
        let path = self.folder.path().join(name);
        self.files(|it, window, cx| {
            it.tree.select(path);
            window.focus(&it.focus, cx);
        });
    }

    /// The middle of a row.
    pub fn place_of(&mut self, row: usize) -> Point<Pixels> {
        let list = self.files(|it, _, _| it.scroll.0.borrow().base_handle.bounds());
        list.origin + point(px(60.), px(26. * row as f32 + 13.))
    }

    /// One press of several: the count is the system's.
    pub fn click(&mut self, row: usize, count: usize) {
        let (position, button) = (self.place_of(row), MouseButton::Left);
        self.cx.simulate_event(MouseDownEvent {
            position,
            button,
            click_count: count,
            ..Default::default()
        });
        self.cx.simulate_event(MouseUpEvent {
            position,
            button,
            click_count: count,
            ..Default::default()
        });
        self.cx.run_until_parked();
    }

    pub fn tabs(&mut self) -> Vec<String> {
        self.window(|it, _, _| it.tabs().iter().map(|it| it.title().to_owned()).collect())
    }

    fn name(&mut self, what: What, name: &str) {
        self.files(|it, window, cx| it.begin_naming(what, window, cx));
        self.files(|it, _, cx| {
            it.naming.as_ref().unwrap().field.update(cx, |it, cx| it.set_text(name, cx));
        });
        self.cx.simulate_keystrokes("enter");
    }

    fn new_file(&self, folder: &str) -> What {
        // Joined to nothing, a path ends in a slash.
        let top = self.folder.path();
        let folder = if folder.is_empty() { top.to_owned() } else { top.join(folder) };
        What::New { folder, is_folder: false }
    }
}

#[gpui::test]
fn it_shows_the_folder_as_the_disk_has_it(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main", "readme"]);
    stage.until_rows(&["src", "readme"]);
    stage.select("src");
    stage.cx.simulate_keystrokes("right");
    stage.until_rows(&["src", " main", "readme"]);
    // Another program's.
    let top = stage.folder.path().to_owned();
    put(&top, "src/lib");
    stage.until_rows(&["src", " lib", " main", "readme"]);
    fs::remove_file(top.join("src/main")).unwrap();
    put(&top, "a/b");
    stage.until_rows(&["a", "src", " lib", "readme"]);
    fs::remove_dir_all(top.join("src")).unwrap();
    stage.until_rows(&["a", "readme"]);
    assert_eq!(stage.files(|it, _, _| (it.failed.clone(), it.deaf.clone())), (None, None));
}

/// Focus the File Tree, from wherever the keyboard is.
#[gpui::test]
fn the_keyboard_is_sent_to_the_tree(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main", "readme"]);
    stage.until_rows(&["src", "readme"]);
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    let asks = |stage: &mut Stage| {
        stage.cx.dispatch_action(overterm_window::AskPanel("files.focus"));
        stage.cx.run_until_parked();
    };
    let stands = |stage: &mut Stage| {
        let has_it = stage.files(|it, window, cx| it.focus.contains_focused(window, cx));
        let is_shown = stage.window(|it, _, _| it.shown_panel().is_some());
        let row =
            stage.files(|it, _, _| it.tree.selected().map(|(_, row)| row.entry().name.to_string()));
        (is_shown && has_it, row)
    };
    assert!(!stands(&mut stage).0);
    asks(&mut stage);
    assert_eq!(stands(&mut stage), (true, Some("src".into())));
    // Once more it stays, on the row that was chosen.
    stage.cx.simulate_keystrokes("down");
    asks(&mut stage);
    assert_eq!(stands(&mut stage), (true, Some("readme".into())));

    // A folder that isn't read yet: on the first row as soon as there is one.
    let other = tempfile::tempdir().unwrap();
    put(other.path(), "one");
    let there = other.path().to_owned();
    stage.window(|it, window, cx| {
        it.toggle_sidebar(window, cx);
        it.open_terminal(Some(there), overterm_layout::Opening::Here, None, window, cx);
    });
    asks(&mut stage);
    stage.until("a row of the other", |it| stands(it) == (true, Some("one".into())));
}

#[gpui::test]
fn off_the_screen_it_reads_nothing(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["one"]);
    stage.until_rows(&["one"]);
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    let reads = stage.files(|it, _, _| it.reads);
    let top = stage.folder.path().to_owned();
    put(&top, "two");
    let elsewhere = tempfile::tempdir().unwrap();
    let there = elsewhere.path().to_owned();
    let before = stage.window(|it, _, _| it.tabs().selected_id().unwrap());
    stage.window(|it, window, cx| {
        it.open_terminal(Some(there), overterm_layout::Opening::Here, None, window, cx);
        it.go_to(before, window, cx);
    });
    std::thread::sleep(Duration::from_millis(700));
    stage.cx.run_until_parked();
    assert_eq!(stage.files(|it, _, _| it.reads), reads);
    // It has what changed meanwhile as soon as it is back.
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    stage.until_rows(&["one", "two"]);
}

/// A build beside the tree writes thousands of files, and none of it is read
/// or drawn; a folder that changes to what it was isn't drawn either.
#[gpui::test]
fn what_doesnt_show_costs_nothing(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["target/x", "one"]);
    stage.until_rows(&["target", "one"]);
    let top = stage.folder.path().to_owned();
    // Heard from now on.
    put(&top, "two");
    stage.until_rows(&["target", "one", "two"]);
    let settle = |stage: &mut Stage| {
        for _ in 0..60 {
            std::thread::sleep(Duration::from_millis(10));
            stage.cx.executor().advance_clock(Duration::from_millis(500));
            stage.cx.run_until_parked();
        }
        stage.files(|it, _, _| (it.reads, it.draws))
    };
    let (reads, draws) = settle(&mut stage);
    for number in 0..500 {
        fs::write(top.join(format!("target/{number}")), "").unwrap();
    }
    fs::write(top.join("one"), "something in it").unwrap();
    // A busy system may say only that something below has changed. Then what
    // shows is read again, once or twice, and not for each of the files.
    let (again, drawn) = settle(&mut stage);
    assert!(again <= reads + 4 && drawn == draws, "{again} after {reads}, {drawn} after {draws}");
    put(&top, "three");
    fs::remove_file(top.join("three")).unwrap();
    assert_eq!(settle(&mut stage).1, draws);
}

#[gpui::test]
fn a_file_in_front_is_shown_in_it(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/deep/file", "readme", ".git/HEAD"]);
    stage.until_rows(&["src", "readme"]);
    let file = stage.folder.path().join("src/deep/file");
    stage.window(|it, window, cx| drop(it.open_file(&file, window, cx)));
    stage.until_rows(&["src", " deep", "  file", "readme"]);
    assert_eq!(stage.files(|it, _, _| it.tree.selection().map(Path::to_owned)), Some(file));
    // The keyboard is the file's.
    assert!(!stage.files(|it, window, _| it.focus.is_focused(window)));
}

#[gpui::test]
fn the_tree_stays_at_a_press_on_its_row(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["inside/.git/HEAD", "inside/file", "readme"]);
    stage.until_rows(&["inside", "readme"]);
    let file = stage.folder.path().join("inside/file");
    stage.window(|it, window, cx| drop(it.open_file(&file, window, cx)));
    stage.until_rows(&["inside", " file", "readme"]);
    // A terminal in there is another matter.
    let inside = stage.folder.path().join("inside");
    stage.window(|it, window, cx| {
        it.open_terminal(Some(inside), overterm_layout::Opening::Here, None, window, cx);
    });
    stage.until_rows(&["file"]);
}

#[gpui::test]
fn something_new_is_made_where_it_is_asked_for(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main", "readme"]);
    stage.until_rows(&["src", "readme"]);
    stage.name(stage.new_file("src"), "lib");
    stage.until_rows(&["src", " lib", " main", "readme"]);
    stage.until("a tab", |it| it.tabs().contains(&"lib".to_owned()));
    // Its name is another's: it stays to be typed again.
    stage.name(stage.new_file(""), "readme");
    stage.until("a word about it", |it| it.files(|it, _, _| it.failed.is_some()));
    let failed = stage.files(|it, _, _| (it.failed.clone(), it.naming.is_some()));
    assert_eq!(failed, (Some("“readme” is already there.".into()), true));
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(stage.files(|it, _, _| (it.failed.clone(), it.naming.is_some())), (None, false));
    assert!(stage.files(|it, window, _| it.focus.is_focused(window)));
    // Nothing typed is nothing made.
    stage.name(stage.new_file(""), "");
    assert!(stage.files(|it, _, _| it.naming.is_none()));
    let folder = stage.folder.path().to_owned();
    stage.name(What::New { folder, is_folder: true }, "a/b");
    stage.until_rows(&["a", " b", "src", " lib", " main", "readme"]);
}

#[gpui::test]
fn a_file_with_another_name_keeps_its_tab(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main", "readme"]);
    let top = stage.folder.path().to_owned();
    let main = top.join("src/main");
    stage.window(|it, window, cx| drop(it.open_file(&main, window, cx)));
    stage.until_rows(&["src", " main", "readme"]);
    let tabs = stage.tabs().len();
    stage.name(What::Rename { path: main.clone() }, "start");
    stage.until_rows(&["src", " start", "readme"]);
    stage.until("the tab too", |it| it.tabs().contains(&"start".to_owned()));
    assert_eq!(stage.tabs().len(), tabs);
    // The folder it is in.
    stage.name(What::Rename { path: top.join("src") }, "lib");
    stage.until_rows(&["lib", "readme"]);
    let start = top.join("lib/start");
    stage.until("its new place", |it| {
        it.window(|it, _, cx| it.front_item().map(|it| it.file(cx))) == Some(start.clone())
    });
    // With something unsaved in it, the file would be written under its old
    // name.
    let is_open = |it: &OpenFile| it.is_unsaved;
    stage.window(|it, _, cx| {
        let item = it.front_item().unwrap();
        item.as_any().downcast_ref::<Note>().unwrap().unsaved.set(true);
        assert!(it.open_files(&start, cx).iter().any(is_open));
    });
    stage.name(What::Rename { path: top.join("lib") }, "other");
    let failed = stage.files(|it, _, _| it.failed.clone());
    assert_eq!(failed.as_deref(), Some("“start” has unsaved changes: save them first."));
    assert!(top.join("lib/start").exists());
}

#[gpui::test]
fn the_trash_is_asked_about(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main", "readme"]);
    let main = stage.folder.path().join("src/main");
    stage.window(|it, window, cx| drop(it.open_file(&main, window, cx)));
    stage.until_rows(&["src", " main", "readme"]);
    stage.select("src");
    let key = if cfg!(target_os = "macos") { "cmd-backspace" } else { "delete" };
    stage.cx.simulate_keystrokes(key);
    let (question, detail) = stage.cx.pending_prompt().unwrap();
    assert!(question.starts_with("Move “src” to the "), "{question}");
    assert!(detail.starts_with("The folder and everything in it. "), "{detail}");
    stage.cx.simulate_prompt_answer("Cancel");
    stage.cx.run_until_parked();
    assert!(main.exists());
    stage.cx.simulate_keystrokes(key);
    let answer = if cfg!(windows) { "Move to Recycle Bin" } else { "Move to Trash" };
    stage.cx.simulate_prompt_answer(answer);
    stage.until_rows(&["readme"]);
    stage.until("no tab of it", |it| !it.tabs().contains(&"main".to_owned()));
    assert!(!main.exists());
    // Only the file was open: the window stays all the same.
    let readme = stage.folder.path().join("readme");
    stage.window(|it, window, cx| drop(it.open_file(&readme, window, cx)));
    let others = stage.window(|it, _, _| {
        let front = it.tabs().selected_id();
        it.tabs().iter().map(|it| it.id).filter(|it| Some(*it) != front).collect::<Vec<_>>()
    });
    stage.window(|it, window, cx| it.close_tabs(others, window, cx));
    if stage.cx.has_pending_prompt() {
        stage.cx.simulate_prompt_answer("Close Tab");
        stage.cx.run_until_parked();
    }
    assert_eq!(stage.tabs(), ["readme"]);
    stage.select("readme");
    stage.cx.simulate_keystrokes(key);
    stage.cx.simulate_prompt_answer(answer);
    stage.until("a terminal in its place", |it| it.tabs().len() == 1 && it.tabs() != ["readme"]);
}

/// In the program that files were opened with last, and in one to choose; a folder in
/// neither.
#[gpui::test]
fn a_file_opens_elsewhere(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["a.txt", "folder/"]);
    stage.until_rows(&["folder", "a.txt"]);
    let menu = |stage: &mut Stage, row: usize| {
        stage.files(|it, window, cx| {
            let row = it.tree.rows()[row].clone();
            it.open_menu(Some(&row), gpui::point(px(20.), px(20.)), window, cx);
        });
        stage.window(|it, _, cx| it.menu_labels(cx)).unwrap()
    };
    let elsewhere = |labels: &[String]| {
        let all = labels.iter().filter(|it| it.starts_with("Open "));
        all.cloned().collect::<Vec<_>>()
    };
    let of_a_folder = menu(&mut stage, 0);
    assert_eq!(elsewhere(&of_a_folder), [""; 0]);
    assert!(!of_a_folder.contains(&"Run…".into()));
    assert_eq!(elsewhere(&menu(&mut stage, 1)), ["Open With…"]);
    stage.host.opener.set(Some("Zed"));
    let labels = menu(&mut stage, 1);
    assert_eq!(elsewhere(&labels), ["Open in Zed", "Open With…"]);
    assert!(labels.contains(&"Run…".into()));
    let file = stage.folder.path().join("a.txt");
    for (label, asks) in [("Open in Zed", false), ("Open With…", true)] {
        let lines = menu(&mut stage, 1).into_iter().filter(|it| it != "-");
        let at = lines.take_while(|it| it != label).count();
        stage.cx.simulate_keystrokes(&format!("{}enter", "down ".repeat(at + 1)));
        assert_eq!(stage.host.elsewhere.take(), [(file.clone(), asks)], "{label}");
    }
}

#[gpui::test]
fn a_copy_comes_beside_it(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main.rs", "readme"]);
    stage.until_rows(&["src", "readme"]);
    let top = stage.folder.path().to_owned();
    stage.files(|it, window, cx| it.duplicate(&top.join("readme"), window, cx));
    stage.until_rows(&["src", "readme", "readme copy"]);
    let selected = stage.files(|it, _, _| it.tree.selection().map(Path::to_owned));
    assert_eq!(selected, Some(top.join("readme copy")));
    stage.files(|it, window, cx| it.duplicate(&top.join("src"), window, cx));
    stage.until_rows(&["src", "src copy", "readme", "readme copy"]);
    assert!(top.join("src copy/main.rs").exists());
    assert!(stage.files(|it, _, _| it.copying.is_empty() && it.failed.is_none()));
    stage.files(|it, window, cx| it.duplicate(&top.join("none"), window, cx));
    stage.until("a word about it", |it| it.files(|it, _, _| it.failed.is_some()));
}

/// One click opens a file here, the second hands it to the other program; a folder's
/// closes it again.
#[gpui::test]
fn a_double_click_opens_it_elsewhere(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main.rs", "readme"]);
    stage.until_rows(&["src", "readme"]);
    let file = stage.folder.path().join("readme");
    stage.click(1, 1);
    stage.until("its tab", |it| it.tabs().contains(&"readme".to_owned()));
    assert_eq!(stage.host.elsewhere.take(), []);
    stage.click(1, 2);
    assert_eq!(stage.host.elsewhere.take(), [(file, false)]);
    // A third is no second one.
    stage.click(1, 3);
    stage.click(0, 1);
    stage.until_rows(&["src", " main.rs", "readme"]);
    stage.click(0, 2);
    stage.until_rows(&["src", "readme"]);
    assert_eq!(stage.host.elsewhere.take(), []);
}

#[cfg(unix)]
#[gpui::test]
fn the_real_path_has_no_links_in_it(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["deep/file"]);
    stage.until_rows(&["deep"]);
    let top = stage.folder.path().to_owned();
    std::os::unix::fs::symlink("deep/file", top.join("link")).unwrap();
    stage.files(|it, window, cx| it.copy_real_path(top.join("link"), window, cx));
    let real = top.join("deep/file").canonicalize().unwrap();
    // The clipboard of an isolated window is its own: a field has it from there.
    stage.files(|it, window, cx| it.begin_naming(What::Rename { path: top.clone() }, window, cx));
    stage.until("it on the clipboard", |it| {
        it.files(|it, _, cx| {
            let field = &it.naming.as_ref().unwrap().field;
            field.update(cx, |it, cx| {
                it.set_text("", cx);
                cx.emit(overterm_field::FieldEvent::Pasted);
            });
        });
        it.files(|it, _, cx| {
            it.naming.as_ref().unwrap().field.read(cx).text() == real.to_str().unwrap()
        })
    });
}

/// What takes a while says so, and can be ended.
#[gpui::test]
fn a_long_copy_can_be_stopped(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["one"]);
    stage.until_rows(&["one"]);
    let one = stage.folder.path().join("one");
    let is_stopped = stage.files(|it, _, cx| it.show_copying(&one, cx));
    let list =
        |stage: &mut Stage| stage.files(|it, _, _| it.scroll.0.borrow().base_handle.bounds());
    let before = list(&mut stage);
    stage.cx.executor().advance_clock(Duration::from_millis(500));
    stage.cx.run_until_parked();
    // A line at the panel's foot, with Stop at its end.
    let panel = list(&mut stage);
    assert!(panel.bottom() < before.bottom() - px(20.), "{before:?} {panel:?}");
    assert!(!is_stopped.load(Relaxed));
    let stop = point(panel.right() - px(24.), (panel.bottom() + before.bottom()) / 2.);
    stage.cx.simulate_click(stop, gpui::Modifiers::default());
    assert!(is_stopped.load(Relaxed));
}

/// Whoever knows something of a file says it here; without him nothing is said.
#[gpui::test]
fn a_row_has_the_mark_it_is_given(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main", "readme"]);
    stage.until_rows(&["src", "readme"]);
    let says = |stage: &mut Stage| {
        stage.files(|it, _, _| {
            let words = |row: &Row| row.words(it.marks.get(&row.path()), None).to_string();
            it.tree.rows().iter().map(words).collect::<Vec<_>>()
        })
    };
    assert_eq!(says(&mut stage), ["src, folder, collapsed", "readme"]);
    let top = stage.folder.path().to_owned();
    let mark = |says: &'static str| Mark { says: says.into(), ..Mark::default() };
    let marks = [(top.join("src"), mark("has changes")), (top.join("readme"), mark("modified"))];
    let panel = Files(stage.files.clone());
    stage.cx.update(|_, cx| panel.set_marks(marks.into_iter().collect(), cx));
    assert_eq!(says(&mut stage), ["src, folder, collapsed, has changes", "readme, modified"]);
}

/// Whoever says the marks is told the folder shown, and that none is once the
/// panel is put away; what is in a faint folder is faint too.
#[gpui::test]
fn the_marks_are_asked_of_the_folder_shown(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["target/debug/shop", "src/main"]);
    stage.until_rows(&["src", "target"]);
    let told = Rc::new(RefCell::new(Vec::new()));
    let panel = Files(stage.files.clone());
    let hears = told.clone();
    stage.cx.update(|_, cx| panel.ask_marks_of(move |root, _| hears.borrow_mut().push(root), cx));
    stage.cx.run_until_parked();
    let top = stage.files(|it, _, _| it.tree.root().unwrap().to_owned());
    assert_eq!(told.take(), [Some(top.clone())]);
    let faint = Mark { is_faint: true, says: "ignored".into(), ..Mark::default() };
    stage.cx.update(|_, cx| panel.set_marks([(top.join("target"), faint)].into(), cx));
    let in_faint =
        |stage: &mut Stage, path: &str| stage.files(|it, _, _| it.in_faint(&top.join(path)));
    assert!(in_faint(&mut stage, "target/debug") && in_faint(&mut stage, "target/debug/shop"));
    assert!(!in_faint(&mut stage, "target") && !in_faint(&mut stage, "src/main"));
    stage.cx.update(|window, cx| panel.set_shown(false, window, cx));
    stage.cx.run_until_parked();
    assert_eq!(told.take(), [None]);
    assert!(stage.files(|it, _, _| it.marks.is_empty()));
}
