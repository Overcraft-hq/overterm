//! The view in a window whose terminals have no programs, over changes that are only told of.

use std::cell::RefCell;
use std::path::Path;

use ghostty_config::Action;
use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle, size};
use overterm_checkpoints::Reason;
use overterm_git::status::Kind;
use overterm_layout::Opening;
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_usage::edits::{Reason as Said, Source as From};
use overterm_usage::spending::Agent;
use overterm_window::{Host, Item, Runs, Takes};

use super::*;

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

/// What is told, and what was asked for.
#[derive(Default)]
struct Told {
    read: RefCell<Read>,
    why: RefCell<Why>,
    /// The folder and the checkpoint of each reading.
    reads: RefCell<Vec<(PathBuf, Option<String>)>>,
    diffs: RefCell<Vec<String>>,
    asked: RefCell<Vec<Does>>,
}

struct Teller(Rc<Told>);

impl Source for Teller {
    fn read(&self, folder: PathBuf, picked: Option<String>, _: &mut App) -> Task<Read> {
        self.0.reads.borrow_mut().push((folder, picked));
        Task::ready(self.0.read.borrow().clone())
    }

    fn why(&self, _: PathBuf, _: Arc<Since>, _: &mut App) -> Task<Why> {
        Task::ready(self.0.why.borrow().clone())
    }

    fn diff(
        &self,
        _: PathBuf,
        since: Arc<Since>,
        file: ChangedFile,
        _: &mut App,
    ) -> Task<Result<Diff, String>> {
        self.0.diffs.borrow_mut().push(format!("{} {}", file.path, since.now));
        Task::ready(Ok(Diff::new("@@ -1 +1 @@\n-one\n+two\n")))
    }

    fn does(&self, what: Does, _: PathBuf, _: &mut Window, _: &mut Context<Workspace>) {
        self.0.asked.borrow_mut().push(what);
    }
}

struct Scripted {
    told: Rc<Told>,
    list: RefCell<Option<Entity<List>>>,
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

    fn panels(&self, _: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let checkpoints = Checkpoints::new(Rc::new(Teller(self.told.clone())), cx);
        self.list.replace(Some(checkpoints.0.clone()));
        vec![Rc::new(checkpoints)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

fn one(number: u32) -> Checkpoint {
    Checkpoint {
        id: format!("id{number}"),
        tree: format!("tree{number}"),
        number,
        at: Timestamp::from_second(1_798_000_000 + i64::from(number)).unwrap(),
        reason: Reason::TurnEnded,
        turn: number,
        agent: Some("Claude".into()),
    }
}

fn file(path: &str) -> ChangedFile {
    ChangedFile {
        path: path.into(),
        original: None,
        kind: Kind::Modified,
        staged: false,
        unstaged: true,
        added: Some(3),
        removed: Some(1),
        unmerged: None,
    }
}

fn since(files: &[&str], now: &str) -> Read {
    let files = files.iter().map(|it| file(it)).collect();
    let since = Since { all: vec![one(2), one(1)], one: one(1), now: now.into(), files };
    Read { since: Some(Arc::new(since)), ..Read::default() }
}

fn edit(text: &str) -> Edit {
    let reason = Arc::new(Said { text: text.into(), source: From::Said });
    let (agent, session) = (Agent::Claude, "one".into());
    Edit { agent, session, at: None, hunks: Vec::new(), is_new: false, reason }
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    told: Rc<Told>,
    list: Entity<List>,
}

impl Stage {
    fn new(read: Read, cx: &mut TestAppContext) -> Self {
        let told = Rc::new(Told { read: RefCell::new(read), ..Told::default() });
        let host = Rc::new(Scripted { told: told.clone(), list: RefCell::default() });
        let made = host.clone();
        let window = cx.open_window(size(gpui::px(1_300.), gpui::px(700.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&CHECKPOINTS], cx);
            window.activate_window();
        });
        let list = host.list.borrow().clone().unwrap();
        let mut stage = Self { cx, window, told, list };
        stage.tab("/work/shop");
        stage
    }

    fn tab(&mut self, folder: &str) {
        let folder = Some(PathBuf::from(folder));
        self.update(|it, window, cx| it.open_terminal(folder, Opening::Here, None, window, cx));
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        let done = self.window.update(&mut self.cx, update).unwrap();
        self.cx.run_until_parked();
        done
    }

    fn toggles(&mut self) {
        self.update(|it, window, cx| it.show_panel(CHECKPOINTS.id, window, cx));
    }

    fn pass(&mut self, time: Duration) {
        self.cx.executor().advance_clock(time);
        self.cx.run_until_parked();
    }

    fn press(&mut self, name: &'static str) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
        let at = self.cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}")).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn reads<R>(&mut self, read: impl FnOnce(&List) -> R) -> R {
        self.list.read_with(&self.cx, |it, _| read(it))
    }
}

/// Git takes a picture of the whole checkout for it: only for who looks.
#[gpui::test]
fn it_reads_only_while_it_is_on_screen(cx: &mut TestAppContext) {
    let mut stage = Stage::new(since(&["a.rs"], "now"), cx);
    stage.pass(EVERY * 3);
    stage.cx.update(|_, cx| changed(cx));
    assert!(stage.told.reads.borrow().is_empty());
    stage.toggles();
    assert_eq!(stage.told.reads.take(), [(PathBuf::from("/work/shop"), None)]);
    stage.pass(EVERY);
    assert_eq!(stage.told.reads.take().len(), 1);
    stage.cx.update(|_, cx| changed(cx));
    stage.cx.run_until_parked();
    assert_eq!(stage.told.reads.take().len(), 1);
    // Another checkout: nothing of the one before stands there.
    stage.told.read.replace(Read { note: Some("None yet".into()), ..Read::default() });
    stage.tab("/work/site");
    assert_eq!(stage.told.reads.take(), [(PathBuf::from("/work/site"), None)]);
    assert_eq!(stage.reads(|it| (it.files().len(), it.empty())), (0, Some("None yet".into())));
    stage.update(|it, window, cx| it.close_aside(CHECKPOINTS.id, window, cx));
    stage.told.reads.take();
    stage.pass(EVERY * 3);
    assert!(stage.told.reads.borrow().is_empty());
}

#[gpui::test]
fn a_file_opens_with_all_its_reasons(cx: &mut TestAppContext) {
    let mut stage = Stage::new(since(&["a.rs", "b.rs"], "now"), cx);
    let edits = [("a.rs".to_owned(), vec![edit("The total was wrong"), edit("First try")])];
    let unread = vec!["pi".to_owned()];
    stage.told.why.replace(Why { edits: edits.into(), unread });
    stage.toggles();
    // One at first, and that nobody reads what another agent writes down.
    assert_eq!(stage.reads(|it| (it.why("a.rs", false).len(), it.why("a.rs", true).len())), (2, 2));
    assert_eq!(stage.reads(|it| it.why("b.rs", false).len()), 1);
    let unread = stage.reads(|it| it.why.unread());
    assert_eq!(unread.as_deref(), Some("pi’s session isn’t read: why it changed isn’t shown"));
    stage.press("changed a.rs");
    assert_eq!(stage.told.diffs.take(), ["a.rs now"]);
    let lines = stage.reads(|it| it.open.as_ref().unwrap().diff.clone().unwrap().unwrap().lines);
    assert_eq!(lines.len(), 3);
    // The same is read again for nothing; what changed since is.
    stage.pass(EVERY);
    assert!(stage.told.diffs.borrow().is_empty());
    stage.told.read.replace(since(&["a.rs", "b.rs"], "later"));
    stage.pass(EVERY);
    assert_eq!(stage.told.diffs.take(), ["a.rs later"]);
    // It isn't changed any more.
    stage.told.read.replace(since(&["b.rs"], "last"));
    stage.pass(EVERY);
    assert!(stage.reads(|it| it.open.is_none() && it.marked.as_deref() == Some("b.rs")));
}

#[gpui::test]
fn the_keys_walk_and_escape_closes(cx: &mut TestAppContext) {
    let mut stage = Stage::new(since(&["a.rs", "b.rs"], "now"), cx);
    // Without a key it is opened by its line in the menu, and has the keyboard then.
    stage.toggles();
    stage.cx.simulate_keystrokes("down down enter");
    assert_eq!(stage.reads(|it| it.open.as_ref().map(|it| it.file.clone())), Some("b.rs".into()));
    stage.cx.simulate_keystrokes("enter up");
    assert!(stage.reads(|it| it.open.is_none() && it.marked.as_deref() == Some("a.rs")));
    stage.cx.simulate_keystrokes("escape");
    assert!(stage.update(|it, _, _| it.shown_aside().is_none()));
}

/// Nothing is put back here: it is asked for, and whoever does it asks the person.
#[gpui::test]
fn another_checkpoint_and_the_way_back(cx: &mut TestAppContext) {
    let mut stage = Stage::new(since(&["a.rs"], "now"), cx);
    stage.toggles();
    stage.told.reads.take();
    stage.press("the checkpoint");
    let labels = stage.update(|it, _, cx| it.menu_labels(cx)).unwrap();
    assert_eq!(labels.len(), 2);
    assert!(labels[0].starts_with("After turn 2 · Claude · "), "{labels:?}");
    stage.cx.simulate_keystrokes("down enter");
    let reads = stage.told.reads.take();
    assert_eq!(reads, [(PathBuf::from("/work/shop"), Some("id2".into()))]);
    stage.press("Restore…");
    assert_eq!(stage.told.asked.take(), [Does::Restore(Box::new(one(1)))]);

    // One that was cut off has both ways, and can be left.
    let read = since(&["a.rs"], "now");
    let interrupted = Some(Interrupted { to: one(1), before: one(2) });
    stage.told.read.replace(Read { interrupted, ..read });
    stage.pass(EVERY);
    for name in ["Finish…", "Undo…", "Leave It"] {
        stage.press(name);
    }
    let asked =
        [Does::Restore(Box::new(one(1))), Does::Restore(Box::new(one(2))), Does::LeaveInterrupted];
    assert_eq!(stage.told.asked.take(), asked);
}

#[test]
fn a_long_diff_is_cut_and_says_so() {
    let lines: String = (0..Diff::LINES * 2).map(|it| format!("+{it}\n")).collect();
    let diff = Diff::new(&format!("diff --git a/a b/a\n@@ -0,0 +1,800 @@\n{lines}"));
    assert!(diff.is_cut && diff.lines.len() <= Diff::LINES);
    assert!(diff.lines.iter().all(|it| it.kind != diff::Kind::Meta));
    let diff = Diff::new(&format!("@@ -0,0 +1 @@\n+{}\n", "é".repeat(100_000)));
    assert_eq!(diff.lines[1].text.chars().count(), Diff::LETTERS + 1);
}
