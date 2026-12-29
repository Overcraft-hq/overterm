//! A window whose terminals have no programs, over a repository of the tests' own in an
//! isolated run's home: never a person's.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, Task, TestAppContext, VisualTestContext, Window, WindowHandle, px, size,
};
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{Folder, Platform};
use overterm_search::checkout::{ContentMatch, Found, Options};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::commands::SearchTerminalAndFiles;
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};

use crate::{Asked, InNotes, Reader, Spotlight};

const APP: overterm_platform::App =
    overterm_platform::App { id: "overterm.test.search", name: "Test", folder: "test-search" };

struct Scripted {
    reader: Option<Reader>,
    notes: Option<InNotes>,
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

    fn panels(&self, _: &mut Window, _: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        Vec::new()
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}

    fn search(&self, it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>) {
        let asked =
            Asked { reader: self.reader.clone(), notes: self.notes.clone(), ..<_>::default() };
        crate::toggle(it, asked, window, cx);
    }
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    platform: Platform,
    _processes: Processes,
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        Self::with(None, cx)
    }

    fn with(notes: Option<InNotes>, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let reader = Reader::new(&processes, &platform.environment());
        assert!(reader.is_some(), "git is there");
        let host = Rc::new(Scripted { reader, notes });
        let window = cx.open_window(size(px(1_200.), px(700.)), |window, cx| {
            Workspace::new(host, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[], cx);
            window.activate_window();
        });
        let stage = Self { cx, window, platform, _processes: processes };
        stage.write("shop/needle.rs", "fn main() {}\n");
        stage.write("shop/notes.txt", "a needle in it\nand a Needle here\nneedles\n");
        stage.write("shop/README.md", "# Shop\n");
        stage.write("elsewhere/plain.txt", "needle\n");
        stage.git(&["init", "--quiet", "--initial-branch=main"]);
        stage
    }

    fn path(&self, path: &str) -> PathBuf {
        self.platform.folders().path(Folder::Home).join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn git(&self, arguments: &[&str]) {
        let home = self.platform.folders().path(Folder::Home);
        let ended = Command::new("git")
            .args(arguments)
            .current_dir(self.path("shop"))
            .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", home)
            .output()
            .unwrap();
        assert!(ended.status.success(), "{}", String::from_utf8_lossy(&ended.stderr));
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        self.window.update(&mut self.cx, update).unwrap()
    }

    /// A tab in `folder`, which has printed `text`.
    fn tab(&mut self, folder: &str, text: &str) -> Entity<TerminalPane> {
        let id = self.update(|it, window, cx| it.new_tab(window, cx));
        let terminal = self.update(|it, _, _| {
            it.terminals().find(|it| it.0 == id).map(|it| it.1.clone()).unwrap()
        });
        let path = self.path(folder);
        let bytes = format!("\x1b]7;file://localhost{}\x07{text}", path.display());
        self.update(|_, window, cx| {
            terminal.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx));
        });
        self.cx.run_until_parked();
        terminal
    }

    fn open(&mut self) {
        self.cx.dispatch_action(SearchTerminalAndFiles);
        self.cx.run_until_parked();
    }

    fn spotlight(&mut self) -> Option<Entity<Spotlight>> {
        self.update(|it, _, _| {
            it.laid_over().and_then(|it| it.clone().downcast::<Spotlight>().ok())
        })
    }

    fn lines(&mut self) -> Vec<String> {
        let spotlight = self.spotlight().expect("the search");
        self.cx.update(|_, cx| spotlight.read(cx).lines(cx))
    }

    fn status(&mut self) -> Option<String> {
        let spotlight = self.spotlight().expect("the search");
        self.cx.update(|_, cx| spotlight.read(cx).status_line().map(str::to_owned))
    }

    fn options(&mut self, options: Options) {
        let spotlight = self.spotlight().expect("the search");
        self.cx.update(|_, cx| spotlight.update(cx, |it, cx| it.set_options_for_test(options, cx)));
    }

    fn typed(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.cx.run_until_parked();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.cx.run_until_parked();
    }

    /// Until what is listed says so: git runs on threads of its own.
    fn until(&mut self, what: &str, mut is_so: impl FnMut(&[String], Option<&str>) -> bool) {
        let begun = Instant::now();
        loop {
            self.cx.run_until_parked();
            self.cx.executor().advance_clock(Duration::from_millis(200));
            self.cx.run_until_parked();
            let (lines, status) = (self.lines(), self.status());
            if is_so(&lines, status.as_deref()) {
                return;
            }
            let late = begun.elapsed() > Duration::from_secs(30);
            assert!(!late, "in vain: {what}: {lines:?} {status:?}");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn in_notes(lines: &[String]) -> usize {
    lines.iter().filter(|it| it.starts_with("notes.txt:")).count()
}

#[gpui::test]
fn it_finds_the_terminal_the_files_and_the_other_panes(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.tab("elsewhere", "a needle printed here\r\n");
    stage.tab("shop", "needle once, NEEDLE twice\r\n");
    stage.open();
    assert!(stage.spotlight().is_some(), "shown");
    assert!(stage.lines().is_empty(), "nothing before a query");
    stage.typed("needle");
    stage.until("every kind", |lines, _| {
        lines.iter().any(|it| it.starts_with("notes.txt:1"))
            && lines.iter().any(|it| it.contains("a needle printed here"))
    });
    let lines = stage.lines();
    assert_eq!(lines[0], "> Find “needle” in the terminal — 2 matches", "{lines:?}");
    assert!(lines.iter().any(|it| it == "needle.rs"), "a name: {lines:?}");
    assert!(lines.iter().any(|it| it == "notes.txt:2 — and a Needle here"), "{lines:?}");
    // The searched tab's own pane isn't another.
    let panes = lines.iter().filter(|it| it.contains("printed")).count();
    assert_eq!(panes, 1, "{lines:?}");
    stage.keys("escape");
    assert!(stage.spotlight().is_none(), "esc puts it away");
}

#[gpui::test]
fn tab_steps_through_the_scopes(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.tab("shop", "");
    stage.open();
    stage.typed("needle");
    stage.until("the lines", |lines, _| in_notes(lines) > 0);
    stage.keys("tab");
    let lines = stage.lines();
    assert!(lines.iter().all(|it| !it.contains("in the terminal")), "Files alone: {lines:?}");
    stage.keys("tab");
    assert_eq!(stage.lines(), ["> Find “needle” in the terminal — 0 matches"]);
    stage.keys("tab");
    assert!(stage.lines().is_empty(), "no other pane");
    stage.keys("tab");
    assert!(stage.lines().len() > 2, "around to All");
}

#[gpui::test]
fn the_switches_change_what_git_finds(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.tab("shop", "");
    stage.open();
    stage.typed("Needle");
    stage.until("every line", |lines, _| in_notes(lines) == 3);
    let options = |match_case, whole_word, regex| Options { match_case, whole_word, regex };
    stage.options(options(true, false, false));
    stage.until("Match Case", |lines, _| in_notes(lines) == 1);
    stage.options(options(false, true, false));
    stage.until("Whole Word", |lines, _| in_notes(lines) == 2);
    stage.options(options(false, false, true));
    stage.keys("backspace backspace backspace backspace backspace backspace");
    stage.typed("ne(");
    stage.until("refused", |_, status| {
        status.is_some_and(|it| it.starts_with("Not a regular expression git can read"))
    });
}

#[gpui::test]
fn a_folder_that_is_no_checkout_says_so(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.tab("elsewhere", "");
    stage.open();
    stage.typed("needle");
    stage.keys("tab");
    stage.until("said", |_, status| status == Some("Not a git checkout"));
}

#[gpui::test]
fn alt_return_types_the_path_into_the_terminal(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let terminal = stage.tab("shop", "");
    stage.open();
    stage.typed("needle.rs");
    stage.until("the file", |lines, _| lines.iter().any(|it| it == "needle.rs"));
    let at = stage.lines().iter().position(|it| it == "needle.rs").unwrap();
    for _ in 0..at {
        stage.keys("down");
    }
    stage.keys("alt-enter");
    assert!(stage.spotlight().is_none(), "gone");
    let written = stage.cx.update(|_, cx| terminal.read(cx).written());
    let written = String::from_utf8_lossy(&written);
    assert!(written.contains("needle.rs "), "{written:?}");
}

#[gpui::test]
fn return_on_the_terminal_row_opens_its_find_bar(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let terminal = stage.tab("shop", "needle\r\n");
    stage.open();
    stage.typed("needle");
    stage.until("counted", |lines, _| lines.first().is_some_and(|it| it.ends_with("1 match")));
    stage.keys("enter");
    assert!(stage.spotlight().is_none(), "gone");
    let matches = stage.cx.update(|_, cx| terminal.read(cx).matches());
    assert!(matches.is_some(), "the find bar is open");
}

/// Two notes in a vault, one of them called so and one that says it, and one in the cloud.
fn a_vault() -> InNotes {
    let line = |line, text: &str| ContentMatch {
        path: "Work/Plan.md".to_owned(),
        line,
        text: text.to_owned(),
    };
    InNotes {
        names: Rc::new(|_, _, _| Task::ready(Found::new(vec!["Needlework.md".to_owned()], false))),
        lines: Rc::new(move |_, most, _| {
            let is_wide = most > 12;
            let lines = if is_wide {
                vec![line(3, "a needle"), line(9, "one more needle")]
            } else {
                vec![line(3, "a needle")]
            };
            Task::ready((Found::new(lines, !is_wide), 2))
        }),
        file: Rc::new(|_, _| None),
    }
}

#[gpui::test]
fn the_notes_have_a_scope_where_there_is_a_vault(cx: &mut TestAppContext) {
    let mut stage = Stage::with(Some(a_vault()), cx);
    stage.tab("elsewhere", "");
    stage.open();
    stage.typed("needle");
    stage.until("a name and a line", |lines, _| {
        lines.contains(&"Needlework".to_owned())
            && lines.contains(&"Work/Plan:3 — a needle".to_owned())
    });
    assert!(stage.lines().contains(&"2+ in Notes".to_owned()), "{:?}", stage.lines());
    // Its own scope is the third, and reads further.
    stage.keys("tab tab");
    let away = "2 notes in iCloud aren't downloaded on this Mac, so they weren't searched";
    stage.until("their own", |lines, status| lines.len() == 3 && status == Some(away));
    let lines = ["> Needlework", "Work/Plan:3 — a needle", "Work/Plan:9 — one more needle"];
    assert_eq!(stage.lines(), lines);
}
