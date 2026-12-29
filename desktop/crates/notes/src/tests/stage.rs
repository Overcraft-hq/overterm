//! A window with the panel in it, over a vault made here.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::Duration;

use ghostty_config::Action;
use gpui::{
    AnyView, App, Context, Entity, FocusHandle, Render, SharedString, Task, TestAppContext,
    VisualTestContext, Window, div, prelude::*, px, size,
};
use overterm_agents::brief::Brief;
use overterm_git::program::Git;
use overterm_git::review::Source;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{Folder, Platform};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Checkout, Host, Item, Panel, Runs, Takes, TellCheckout, Workspace};

use crate::drawn::Picture;
use crate::graph::{GraphPanel, GraphView};
use crate::hub::{Ground, Notes, Wishes};
use crate::inside::Inside;
use crate::panel::{NotesPanel, OpenFiles, Shown, Written};
use crate::rows::Line;

pub const APP: overterm_platform::App = overterm_platform::App {
    id: "io.github.overcraft-hq.overterm.notes-view-test",
    name: "Overterm Notes View Test",
    folder: "overterm-notes-view-test",
};

struct Page(FocusHandle);

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().track_focus(&self.0)
    }
}

/// A file in a tab that shows nothing of it.
struct Open {
    path: PathBuf,
    view: Entity<Page>,
    focus: FocusHandle,
    unsaved: Cell<bool>,
}

impl Item for Open {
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

/// The texts of what is open with changes, by their real paths: an editor's.
pub type Texts = Rc<RefCell<HashMap<PathBuf, String>>>;

/// What the panel handed to the window and to the app.
#[derive(Default)]
pub struct Handed {
    /// What is selected in the file in front: a test's to say.
    pub selected: RefCell<String>,
    /// The app's: those that are open.
    pub checkouts: RefCell<Vec<PathBuf>>,
    /// To ask an agent.
    pub briefs: RefCell<Vec<Brief>>,
    /// To the review page.
    pub reviews: RefCell<Vec<(PathBuf, Source)>>,
    /// To print what is in front.
    pub prints: RefCell<Vec<Option<PathBuf>>>,
    /// To make a picture of what is in front.
    pub pictures: RefCell<Vec<Picture>>,
    /// How often the note in front was turned to Live Preview, or back.
    pub turned: Cell<usize>,
    pub graph: RefCell<Option<Entity<GraphView>>>,
    /// To look for words in a vault.
    pub searches: RefCell<Vec<(Inside, String)>>,
    /// The checkout that every folder is said to be in: a test's to say.
    pub on: RefCell<Option<Checkout>>,
    pub tells: RefCell<Vec<TellCheckout>>,
}

/// What the window asks of the app, with nothing of it but the panel.
struct Scripted {
    hub: Entity<Notes>,
    settings: TerminalSettings,
    lines: Rc<RefCell<Vec<(PathBuf, usize)>>>,
    open: Texts,
    handed: Rc<Handed>,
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
        Rc::new(Open { path: file.to_owned(), view, focus, unsaved: Cell::new(false) })
    }

    fn panels(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let lines = self.lines.clone();
        let opens = move |file: &Path, line: usize, _: &mut Window, _: &mut App| {
            lines.borrow_mut().push((file.to_owned(), line));
        };
        let open = self.open.clone();
        let changes = move |file: &Path, change: &dyn Fn(&str) -> String, _: &mut App| {
            let mut open = open.borrow_mut();
            let Some(text) = open.get_mut(&file.canonicalize().unwrap()) else { return false };
            *text = change(text);
            true
        };
        let (open, handed) = (self.open.clone(), self.handed.clone());
        let reads = move |workspace: &Workspace, cx: &App| {
            let file = workspace.front_item()?.file(cx).canonicalize().ok()?;
            let typed = open.borrow().get(&file).cloned();
            let text = typed.or_else(|| fs::read_to_string(&file).ok())?;
            Some(Written { text, selected: handed.selected.borrow().clone() })
        };
        let (printing, turned) = (self.handed.clone(), self.handed.clone());
        let (pictured, searched) = (self.handed.clone(), self.handed.clone());
        let files = OpenFiles {
            opens: Rc::new(opens),
            changes: Rc::new(changes),
            reads: Rc::new(reads),
            prints: Rc::new(move |_, to, _, _| printing.prints.borrow_mut().push(to)),
            pictures: Rc::new(move |_, to, _, _| pictured.pictures.borrow_mut().push(to)),
            turns_live: Rc::new(move |_, _, _| turned.turned.set(turned.turned.get() + 1)),
            searches: Rc::new(move |_, inside, words, _, _| {
                searched.searches.borrow_mut().push((inside, words));
            }),
        };
        let panel = NotesPanel::new(self.hub.clone(), files, window, cx);
        let handed = self.handed.clone();
        panel.on_review(
            move |root, source, _, _| handed.reviews.borrow_mut().push((root, source)),
            cx,
        );
        let graph = GraphPanel::new(&panel, window, cx);
        *self.handed.graph.borrow_mut() = Some(graph.0.clone());
        vec![Rc::new(panel), Rc::new(graph)]
    }

    fn opener(&self, _: &App) -> Option<SharedString> {
        None
    }

    fn tell_checkout(&self, _: PathBuf, tell: TellCheckout, _: &App) -> Task<()> {
        let _ = tell.unbounded_send(self.handed.on.borrow().clone());
        // Another is told of as long as somebody has this.
        self.handed.tells.borrow_mut().push(tell);
        Task::ready(())
    }

    fn open_elsewhere(&self, _: &Path, _: bool, _: &mut Window, _: &mut Context<Workspace>) {}

    fn ask_agent(
        &self,
        brief: Brief,
        _: &mut Workspace,
        _: &mut Window,
        _: &mut Context<Workspace>,
    ) {
        self.handed.briefs.borrow_mut().push(brief);
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

pub struct Stage {
    pub cx: VisualTestContext,
    window: Entity<Workspace>,
    panel: Entity<Shown>,
    pub hub: Entity<Notes>,
    /// What the panel asked the settings to name.
    pub chosen: Rc<RefCell<Vec<PathBuf>>>,
    pub lines: Rc<RefCell<Vec<(PathBuf, usize)>>>,
    pub open: Texts,
    pub handed: Rc<Handed>,
    folder: tempfile::TempDir,
}

pub fn wishes(vault: &Path) -> Wishes {
    Wishes {
        is_on: true,
        vault: vault.to_string_lossy().into_owned(),
        keeps: true,
        in_strip: true,
        ..Wishes::default()
    }
}

/// A window whose panel shows no vault yet, beside a folder with these files.
pub fn unchosen(cx: &mut TestAppContext, files: &[(&str, &str)]) -> Stage {
    // The disk and its watcher answer when they do.
    cx.executor().allow_parking();
    cx.update(gpui_base::init);
    let folder = tempfile::tempdir().unwrap();
    for (path, text) in files {
        put(folder.path(), path, text);
    }
    let platform = Platform::isolated(APP).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let chosen = Rc::new(RefCell::new(Vec::new()));
    let handed = Rc::<Handed>::default();
    let of_app = handed.clone();
    let hub = cx.update(|cx| {
        let chosen = chosen.clone();
        let chooses = Rc::new(move |root: &Path, _: &mut App| {
            chosen.borrow_mut().push(root.to_owned());
        });
        let git = Git::new(&processes, &platform.environment());
        let checkouts = Rc::new(move |_: &App| of_app.checkouts.borrow().clone());
        let open = Rc::new(|_: &Path, _: &App| None);
        let hub = Notes::new(Ground { platform, chooses, git, asks: None, checkouts, open }, cx);
        hub.update(cx, |it, cx| it.set(Wishes { is_on: true, ..Wishes::default() }, cx));
        hub
    });
    let (settings, lines, open) = (TerminalSettings::default(), Rc::default(), Texts::default());
    let host = Rc::new(Scripted {
        hub: hub.clone(),
        settings: settings.clone(),
        lines: Rc::clone(&lines),
        open: open.clone(),
        handed: handed.clone(),
    });
    let mut panel = None;
    let window = cx.open_window(size(px(900.), px(700.)), |window, cx| {
        let workspace = Workspace::new(host, settings, true, window, cx);
        panel = workspace.shown_panel().unwrap().view().downcast::<Shown>().ok();
        workspace
    });
    let root = window.root(cx).unwrap();
    let cx = VisualTestContext::from_window(*window, cx);
    let panel = panel.unwrap();
    let mut stage = Stage { cx, window: root, panel, hub, chosen, lines, open, handed, folder };
    stage.cx.update(|window, _| window.activate_window());
    stage.cx.run_until_parked();
    stage
}

/// A window whose panel shows a vault with these files in it.
pub fn stage(cx: &mut TestAppContext, files: &[(&str, &str)]) -> Stage {
    let mut stage = unchosen(cx, files);
    let wishes = wishes(stage.top());
    stage.hub.clone().update(&mut stage.cx, |it, cx| it.set(wishes, cx));
    stage.until("the vault is read", |it| {
        it.panel(|it, _, cx| it.book().unwrap().read(cx).tree.is_some())
    });
    stage
}

pub fn put(top: &Path, path: &str, text: &str) {
    let place = top.join(path);
    fs::create_dir_all(place.parent().unwrap()).unwrap();
    fs::write(place, text).unwrap();
}

impl Stage {
    pub fn top(&self) -> &Path {
        self.folder.path()
    }

    /// Git in a folder, with nobody's settings of it.
    pub fn git(&self, folder: &Path, arguments: &[&str]) {
        let platform = self.hub.read_with(&self.cx, |it, _| it.platform.clone());
        let home = platform.folders().path(Folder::Home);
        let ended = Command::new("git")
            .args(["-c", "user.name=Nobody", "-c", "user.email=nobody@example.invalid"])
            .args(arguments)
            .current_dir(folder)
            .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", home)
            .status();
        assert!(ended.unwrap().success());
    }

    pub fn says(&self, path: &str) -> String {
        fs::read_to_string(self.top().join(path)).unwrap()
    }

    pub fn window<R>(
        &mut self,
        does: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let window = self.window.clone();
        let done = self.cx.update(|w, cx| window.update(cx, |it, cx| does(it, w, cx)));
        self.cx.run_until_parked();
        done
    }

    pub fn panel<R>(
        &mut self,
        does: impl FnOnce(&mut Shown, &mut Window, &mut Context<Shown>) -> R,
    ) -> R {
        let panel = self.panel.clone();
        let done = self.cx.update(|w, cx| panel.update(cx, |it, cx| does(it, w, cx)));
        self.cx.run_until_parked();
        done
    }

    pub fn rows(&mut self) -> Vec<String> {
        self.panel(|it, _, _| {
            it.lines.iter().map(|it| format!("{}{}", " ".repeat(it.depth), it.title)).collect()
        })
    }

    pub fn line(&mut self, path: &str) -> Line {
        self.panel(|it, _, _| it.lines.iter().find(|it| it.path == path).unwrap().clone())
    }

    /// What is in front, by its path in the vault, which has a `/` on every system.
    pub fn front(&mut self) -> Option<String> {
        let top = self.top().canonicalize().unwrap();
        let file = self.window(|it, _, cx| it.front_item().map(|it| it.file(cx)))?;
        let file = file.canonicalize().unwrap_or(file);
        Some(file.strip_prefix(top).ok()?.to_string_lossy().replace('\\', "/"))
    }

    /// The file in front has something in it that isn't on the disk.
    pub fn leave_unsaved(&mut self, is_unsaved: bool) {
        self.window(|it, _, _| {
            let item = it.front_item().unwrap();
            item.as_any().downcast_ref::<Open>().unwrap().unsaved.set(is_unsaved);
        });
    }

    /// Opens a note and types `text` in it, which nobody saves.
    pub fn type_in(&mut self, path: &str, text: &str) {
        let line = self.line(path);
        self.panel(|it, window, cx| it.press(&line, window, cx));
        self.leave_unsaved(true);
        let file = self.top().join(path).canonicalize().unwrap();
        self.open.borrow_mut().insert(file, text.to_owned());
    }

    /// What was typed in it, as it is now.
    pub fn typed(&self, path: &str) -> String {
        self.open.borrow()[&self.top().join(path).canonicalize().unwrap()].clone()
    }

    /// Types a name in the sheet that is up, and says yes to it.
    pub fn name(&mut self, name: &str) {
        self.until("a name is asked", |it| it.panel(|it, _, _| it.sheet.is_some()));
        self.panel(|it, _, cx| {
            let sheet = it.sheet.as_ref().unwrap().0.clone();
            sheet.update(cx, |it, cx| {
                it.field.update(cx, |it, cx| it.set_text(name, cx));
                it.done(cx);
            });
        });
    }

    /// Why the sheet that is up doesn't take the name.
    pub fn refusal(&mut self) -> Option<String> {
        self.panel(|it, _, cx| it.sheet.as_ref()?.0.read(cx).problem.clone())
    }

    #[track_caller]
    pub fn until(&mut self, what: &str, mut is_so: impl FnMut(&mut Self) -> bool) {
        for _ in 0..2000 {
            // Its rests are the clock's here.
            self.cx.executor().advance_clock(Duration::from_millis(200));
            self.cx.run_until_parked();
            if is_so(self) {
                return;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("never so: {what}");
    }
}
