//! Ways through files without a language server: back and forward.

use std::fs;
use std::path::PathBuf;

use gpui::{
    AppContext as _, Entity, Modifiers, MouseButton, NavigationDirection, TestAppContext,
    VisualTestContext,
};
use overterm_platform::Platform;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Environment, Processes};

use super::going::{gone_to, rows, said};
use super::serving::until;
use super::{APP, select, shown, with};
use crate::{EditorPane, Files, History, Look, Options, Target, VimMemory};

const BACK: &str = if cfg!(target_os = "macos") { "ctrl--" } else { "alt-left" };
const FORWARD: &str = if cfg!(target_os = "macos") { "ctrl-_" } else { "alt-right" };

/// As something that takes the person elsewhere does it.
fn jump(pane: &Entity<EditorPane>, to: usize, cx: &mut VisualTestContext) {
    pane.update(cx, |pane, cx| pane.leave_place(cx));
    select(pane, &[to..to], cx);
}

fn read(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    until("it is read", cx, |cx| !pane.read_with(cx, |pane, _| pane.is_reading()));
}

#[gpui::test]
fn back_to_where_one_was(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    fs::write(&file, "one two three\n").unwrap();
    let platform = Platform::isolated(APP).unwrap();
    let (pane, cx) = with(cx, |window, cx| {
        EditorPane::open(file, &platform, Options::default(), Look::default(), window, cx)
    });
    read(&pane, cx);
    cx.simulate_keystrokes(BACK);
    assert_eq!(said(&pane, cx).as_deref(), Some("Nowhere to go back to"));
    jump(&pane, 8, cx);
    jump(&pane, 4, cx);
    cx.simulate_keystrokes(BACK);
    assert_eq!((shown(&pane, cx), said(&pane, cx)), ("one two |three\n".into(), None));
    // The places go with the text.
    select(&pane, &[0..4], cx);
    cx.simulate_keystrokes("backspace");
    cx.simulate_keystrokes(FORWARD);
    assert_eq!(shown(&pane, cx), "|two three\n");
    cx.simulate_keystrokes(FORWARD);
    assert_eq!(said(&pane, cx).as_deref(), Some("Nowhere to go forward to"));
    jump(&pane, 9, cx);
    // The buttons at a mouse's side.
    let middle = cx.update(|window, _| window.viewport_size().center());
    let press = |direction, cx: &mut VisualTestContext| {
        cx.simulate_mouse_down(middle, MouseButton::Navigate(direction), Modifiers::default());
        cx.simulate_mouse_up(middle, MouseButton::Navigate(direction), Modifiers::default());
        cx.run_until_parked();
    };
    press(NavigationDirection::Back, cx);
    assert_eq!(shown(&pane, cx), "|two three\n");
    press(NavigationDirection::Forward, cx);
    assert_eq!(shown(&pane, cx), "two three|\n");
    // And in Vim's normal mode, whose keys these aren't.
    pane.update_in(cx, |pane, window, cx| pane.set_vim(Some(VimMemory::default()), window, cx));
    cx.simulate_keystrokes(BACK);
    assert_eq!(shown(&pane, cx), "|two three\n");
}

#[gpui::test]
fn back_to_another_file(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let files = ["a.txt", "b.txt"].map(|name| folder.path().join(name));
    files.iter().for_each(|file| fs::write(file, "one two\n").unwrap());
    let platform = Platform::isolated(APP).unwrap();
    let options = Options { history: History::default(), ..Options::default() };
    let make = |window: &mut gpui::Window, cx: &mut gpui::App| {
        files.clone().map(|file| {
            let (options, platform) = (options.clone(), &platform);
            cx.new(|cx| EditorPane::open(file, platform, options, Look::default(), window, cx))
        })
    };
    let (_, cx) = super::of_text("", Options::default(), cx);
    let [one, other] = cx.update(make);
    read(&one, cx);
    read(&other, cx);
    let (from_one, from_other) = (gone_to(&one, cx), gone_to(&other, cx));
    select(&one, &[4..4], cx);
    one.update(cx, |pane, cx| pane.leave_place(cx));
    select(&other, &[2..2], cx);
    other.update(cx, |pane, cx| pane.go_through(true, cx));
    let there = |file: usize, at: usize| Target::Place { file: files[file].clone(), place: at..at };
    assert_eq!(*from_other.borrow(), [there(0, 4)]);
    // The app does as it is told.
    one.update(cx, |pane, cx| pane.go_to(&from_other.borrow()[0], cx));
    one.update(cx, |pane, cx| pane.go_through(false, cx));
    assert_eq!(*from_one.borrow(), [there(1, 2)]);
}

#[gpui::test]
fn to_a_line(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    fs::write(&file, "one\n  two şey\nthree").unwrap();
    let (pane, cx) = super::of_file(&file, &Platform::isolated(APP).unwrap(), cx);
    read(&pane, cx);
    let go = |typed: &str, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes("ctrl-g");
        cx.simulate_input(typed);
        cx.run_until_parked();
        let rows = rows(&pane, cx).unwrap();
        cx.simulate_keystrokes("enter");
        cx.run_until_parked();
        let is_open = pane.read_with(cx, |pane, _| pane.picker.is_some());
        (rows, is_open, shown(&pane, cx))
    };
    let is_at = |row: &str, text: &str| (vec![row.to_owned()], false, text.to_owned());
    assert_eq!(go("2", cx), is_at("|Line 2|two şey", "one\n«  two şey»\nthree"));
    assert_eq!(go("2:8", cx), is_at("|Line 2, column 8|two şey", "one\n  two ş|ey\nthree"));
    // The most there is, and the least.
    assert_eq!(go("2:99", cx), is_at("|Line 2, column 10|two şey", "one\n  two şey|\nthree"));
    assert_eq!(go(" 70 : ", cx), is_at("|Line 3|three", "one\n  two şey\n«three»"));
    assert_eq!(go("0:0", cx), is_at("|Line 1, column 1|one", "|one\n  two şey\nthree"));
    let huge = go("99999999999999999999999", cx);
    assert_eq!(huge, (Vec::new(), true, "|one\n  two şey\nthree".to_owned()));
    // Without a line it says where one is, and Return is no way out.
    cx.simulate_keystrokes("escape");
    let nothing = go("x", cx);
    assert_eq!((nothing.0, nothing.1), (Vec::new(), true));
    let empty = pane.read_with(cx, |pane, _| pane.picker.as_ref().unwrap().empty());
    assert_eq!(empty, "Line 1 of 3");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(BACK);
    assert_eq!(shown(&pane, cx), "one\n  two şey\n|three");
    // To Vim what is selected is its visual mode, which nobody asked for.
    pane.update_in(cx, |pane, window, cx| pane.set_vim(Some(VimMemory::default()), window, cx));
    assert_eq!(go("2", cx).2, "one\n|  two şey\nthree");
}

const FILE: &str = if cfg!(target_os = "macos") { "cmd-p" } else { "ctrl-p" };

/// A checkout with some files, if there is a git here. Everything is of its own:
/// git's settings, and what the panes remember.
pub(super) struct Checkout {
    folder: tempfile::TempDir,
    pub platform: Platform,
    processes: Processes,
}

impl Checkout {
    pub fn new() -> Option<Self> {
        let folder = tempfile::tempdir().unwrap();
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let one = Self { folder, platform, processes };
        for (file, text) in [
            (".gitignore", "built/\n"),
            ("src/main.rs", "one\ntwo\n"),
            ("src/lib.rs", "one\n"),
            ("docs/main page.md", "one\n"),
            ("built/main.o", "one\n"),
        ] {
            let file = one.file(file);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        one.git(&["init", "--quiet"])?;
        Some(one)
    }

    /// What git answers; None when there is none here.
    pub fn git(&self, words: &[&str]) -> Option<String> {
        let done = self.try_git(words)?;
        assert!(done.status.success(), "{done:?}");
        Some(String::from_utf8(done.stdout).unwrap())
    }

    /// For what git has to say no to.
    pub fn try_git(&self, words: &[&str]) -> Option<std::process::Output> {
        let environment = self.platform.environment();
        let git = overterm_platform::process::find_program("git", &environment)?;
        let done = std::process::Command::new(git)
            .env_clear()
            .envs(environment.iter())
            .args(["-c", "user.name=a", "-c", "user.email=a@b", "-c", "commit.gpgSign=false"])
            .args(words)
            .current_dir(self.folder.path())
            .output()
            .unwrap();
        Some(done)
    }

    pub fn file(&self, name: &str) -> PathBuf {
        name.split('/').fold(self.folder.path().to_owned(), |path, part| path.join(part))
    }

    pub fn options(&self) -> Options {
        let environment = self.platform.environment();
        let files = Files::new(&self.platform, &self.processes, environment);
        Options { files: Some(files), ..Options::default() }
    }

    pub fn open<'a>(
        &self,
        name: &str,
        options: Options,
        cx: &'a mut TestAppContext,
    ) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
        cx.executor().allow_parking();
        let (pane, cx) = with(cx, |window, cx| {
            let look = Look::default();
            EditorPane::open(self.file(name), &self.platform, options, look, window, cx)
        });
        read(&pane, cx);
        cx.run_until_parked();
        (pane, cx)
    }
}

#[gpui::test]
fn to_another_file(cx: &mut TestAppContext) {
    let Some(checkout) = Checkout::new() else { return };
    let options = checkout.options();
    let (pane, cx) = checkout.open("src/main.rs", options.clone(), cx);
    let gone = gone_to(&pane, cx);
    let there = |cx: &mut VisualTestContext| rows(&pane, cx).unwrap();
    cx.simulate_keystrokes(FILE);
    let all = ["|.gitignore|", "|main page.md|docs", "|lib.rs|src", "|main.rs|src"];
    until("they are listed", cx, |cx| there(cx) == all);
    // As it is typed, of each what is likeliest; the ignored one isn't there.
    cx.simulate_input("main");
    until("they are found", cx, |cx| there(cx) == ["|main.rs|src", "|main page.md|docs"]);
    cx.simulate_input("nn");
    until("nothing is", cx, |cx| there(cx).is_empty());
    let empty = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, _| pane.picker.as_ref().unwrap().empty())
    };
    assert_eq!(empty(cx), "No results");
    cx.simulate_keystrokes("escape");
    // Return before there is anything: it goes to what is found then.
    cx.simulate_keystrokes(FILE);
    for key in ["l", "i", "b", ":", "1", "enter"] {
        let key = gpui::Keystroke::parse(key).unwrap();
        cx.update(|window, cx| window.dispatch_keystroke(key, cx));
    }
    until("it went there", cx, |_| !gone.borrow().is_empty());
    let line = |file: &str, line| Target::Line { file: checkout.file(file), line, column: None };
    assert_eq!(*gone.borrow(), [line("src/lib.rs", 1)]);
    assert!(pane.read_with(cx, |pane, _| pane.picker.is_none()));
    // This one, by a line of it, is no one else's to open.
    cx.simulate_keystrokes(FILE);
    cx.simulate_input("main.rs:2");
    cx.simulate_keystrokes("enter");
    until("the line", cx, |cx| shown(&pane, cx) == "one\n«two»\n");
    assert_eq!(gone.borrow().len(), 1);
    cx.simulate_keystrokes(BACK);
    assert_eq!(shown(&pane, cx), "|one\ntwo\n");
}

/// Those that were shown come first, in another run of the app too.
#[gpui::test]
fn the_last_files_come_first(cx: &mut TestAppContext) {
    let Some(checkout) = Checkout::new() else { return };
    let options = checkout.options();
    for name in ["docs/main page.md", "src/main.rs", "src/lib.rs"] {
        checkout.open(name, options.clone(), cx);
    }
    fs::remove_file(checkout.file("docs/main page.md")).unwrap();
    let (pane, cx) = checkout.open("src/lib.rs", checkout.options(), cx);
    let gone = gone_to(&pane, cx);
    // Return at once leads to the one before this one.
    cx.simulate_keystrokes(FILE);
    cx.simulate_keystrokes("enter");
    until("it went there", cx, |_| !gone.borrow().is_empty());
    assert_eq!(*gone.borrow(), [Target::File(checkout.file("src/main.rs"))]);
    cx.simulate_keystrokes(FILE);
    let all = ["|main.rs|src", "|.gitignore|", "|lib.rs|src"];
    until("they are listed", cx, |cx| rows(&pane, cx).unwrap() == all);
}

#[gpui::test]
fn no_files_to_go_to(cx: &mut TestAppContext) {
    // Without a checkout around it, and in one that git makes nothing of.
    let folder = tempfile::tempdir().unwrap();
    let platform = Platform::isolated(APP).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let checkout = Checkout { folder, platform, processes };
    let (pane, cx) = checkout.open("a.txt", checkout.options(), cx);
    assert!(!pane.read_with(cx, |pane, _| pane.is_reading()));
    cx.simulate_keystrokes(FILE);
    assert_eq!(said(&pane, cx).as_deref(), Some("This file is in no checkout"));
    fs::write(checkout.file(".git"), "nothing git knows\n").unwrap();
    fs::write(checkout.file("b.txt"), "one\n").unwrap();
    let said = |options: Options, cx: &mut TestAppContext| {
        // A file that isn't there has none to show, and the keys all the same.
        let (pane, cx) = checkout.open("a.txt", options, cx);
        cx.simulate_keystrokes(FILE);
        let empty = |cx: &mut VisualTestContext| {
            pane.read_with(cx, |pane, _| pane.picker.as_ref().unwrap().empty())
        };
        until("it says why", cx, |cx| empty(cx) != "Looking for files…");
        empty(cx)
    };
    let nothing = Files::new(&checkout.platform, &checkout.processes, Environment::empty());
    let without = Options { files: Some(nothing), ..Options::default() };
    let words = "git was not found, which knows the checkout's files";
    assert_eq!(said(without, cx), words);
    let words = said(checkout.options(), cx);
    assert!(words.contains("git ") && words.contains("not "), "{words}");
}
