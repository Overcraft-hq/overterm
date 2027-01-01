//! The pane and a language server: the core's tests' one, `overterm-lsp-fake`,
//! which this test program plays when it is started again.

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use overterm_lsp::{Servers, Status};
use overterm_platform::Platform;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Environment, Processes};
use serde_json::Value;

use super::going::{gone_to, rows};
use super::{APP, select, shown, with};
use crate::problems::ProblemsOf;
use crate::{EditorEvent, EditorPane, Look, Options, Permission, Serving, Target, keys};

/// Not a test: the server, in a process of its own. What libtest prints
/// around it is no message, and passed over by who reads it.
#[test]
#[ignore = "the server that the tests here start"]
fn plays_the_server() {
    super::fake::main();
}

/// A checkout in a temporary folder, whose Go server is the fake one.
pub(super) struct Bench {
    pub folder: tempfile::TempDir,
    pub platform: Platform,
    processes: Processes,
    pub servers: Arc<Servers>,
}

/// Nobody guards a test's programs, so one that hangs would outlive it.
impl Drop for Bench {
    fn drop(&mut self) {
        self.processes.shutdown(Duration::ZERO);
    }
}

impl Bench {
    /// With the arguments of the fake; `FILE` in one is the folder.
    pub fn new(arguments: &[&str]) -> Self {
        let bench = Self::made(tempfile::tempdir().unwrap(), "".into(), |servers| servers);
        bench.serve("go", arguments);
        bench
    }

    /// With the servers that are installed here. They get nothing of the
    /// person's but the `PATH`: their home is in the folder. Go is told to take
    /// what is here, and to say so if that isn't enough.
    pub fn with_installed() -> Self {
        let path = std::env::var_os("PATH").unwrap_or_default();
        // By its real path: macOS's temporary folder is behind a link, and
        // clangd has what is behind one twice.
        let folder = std::env::temp_dir().canonicalize().unwrap();
        Self::made(tempfile::tempdir_in(folder).unwrap(), path, Servers::with_installed)
    }

    fn made(
        folder: tempfile::TempDir,
        path: OsString,
        servers: impl FnOnce(Servers) -> Servers,
    ) -> Self {
        for below in ["repo/.git", "home"] {
            fs::create_dir_all(folder.path().join(below)).unwrap();
        }
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let windows = std::env::var_os("SystemRoot").map(|folder| ("SystemRoot", folder));
        let home = folder.path().join("home");
        let environment = Environment::empty().with("PATH", path).with("HOME", home);
        let environment = environment
            .with("GOFLAGS", "-mod=readonly")
            .with("GOPROXY", "off")
            .with("GOTOOLCHAIN", "local")
            .with("GOTELEMETRY", "off");
        let environment =
            windows.into_iter().fold(environment, |all, (name, value)| all.with(name, value));
        let servers = servers(Servers::new(&platform, processes.clone(), environment));
        Self { folder, platform, processes, servers: Arc::new(servers) }
    }

    /// One that gives what is made for its checkout, by the method.
    pub fn answering(make: impl FnOnce(&Self) -> Value) -> Self {
        let bench = Self::new(&["answers=FILEanswers"]);
        fs::write(bench.folder.path().join("answers"), make(&bench).to_string()).unwrap();
        bench
    }

    /// A file of the checkout as the protocol names it.
    pub fn uri(&self, name: &str) -> String {
        let path = self.folder.path().join("repo").join(name);
        let path = path.display().to_string().replace('\\', "/");
        let slash = if path.starts_with('/') { "" } else { "/" };
        let sign = |byte: u8| match byte {
            b'/' | b'-' | b'.' | b'_' | b':' => char::from(byte).to_string(),
            _ if byte.is_ascii_alphanumeric() => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        };
        format!("file://{slash}{}", path.bytes().map(sign).collect::<String>())
    }

    pub fn serve(&self, language: &str, arguments: &[&str]) {
        let here = format!("{}{}", self.folder.path().display(), std::path::MAIN_SEPARATOR);
        let plays = ["--exact", "tests::serving::plays_the_server", "--ignored", "--nocapture"];
        let mut all: Vec<_> = plays.map(str::to_owned).to_vec();
        all.extend(arguments.iter().map(|one| one.replace("FILE", &here)));
        all.push(format!("log={here}log"));
        self.servers.set_program(language, Some((std::env::current_exe().unwrap(), all)));
    }

    pub fn options(&self) -> Options {
        Options { servers: Some(Serving::new(self.servers.clone())), ..Options::default() }
    }

    pub fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.folder.path().join("repo").join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// A file of this text in a pane, when the server has it.
    pub fn open<'a>(
        &self,
        name: &str,
        text: &str,
        options: Options,
        cx: &'a mut TestAppContext,
    ) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
        let (pane, cx) = self.open_only(name, text, options, cx);
        until("the server runs", cx, |cx| status(&pane, cx) == Some(Status::Running));
        (pane, cx)
    }

    pub fn open_only<'a>(
        &self,
        name: &str,
        text: &str,
        options: Options,
        cx: &'a mut TestAppContext,
    ) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
        cx.executor().allow_parking();
        let (path, platform) = (self.write(name, text), self.platform.clone());
        with(cx, |window, cx| {
            EditorPane::open(path, &platform, options, Look::default(), window, cx)
        })
    }

    /// Everything the server got, how it was started before it.
    pub fn log(&self) -> Vec<Value> {
        let log = fs::read_to_string(self.folder.path().join("log")).unwrap_or_default();
        // The last line may be on its way.
        let whole = log.split_inclusive('\n').filter(|line| line.ends_with('\n'));
        whole.map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    pub fn runs_nothing(&self) -> bool {
        self.processes.running().is_empty()
    }

    pub fn told(&self, method: &str) -> usize {
        self.log().iter().filter(|line| line["method"] == method).count()
    }
}

/// Another process answers when it does: this looks until it has.
#[track_caller]
pub(super) fn until(
    what: &str,
    cx: &mut VisualTestContext,
    mut is_so: impl FnMut(&mut VisualTestContext) -> bool,
) {
    let begun = Instant::now();
    loop {
        cx.run_until_parked();
        if is_so(cx) {
            return;
        }
        assert!(begun.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

/// The pane's own word for it, not the server's: what the pane does when it
/// hears that one runs, it has done then.
fn status(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<Status> {
    pane.read_with(cx, |pane, _| pane.server_status())
}

/// The words under each problem, as it says them.
fn problems(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Vec<String> {
    pane.read_with(cx, |pane, _| {
        let words = |range: std::ops::Range<usize>| pane.text().slice(range).to_string();
        pane.service.problems.iter().map(|one| words(one.range.clone())).collect()
    })
}

fn foot(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<(String, String)> {
    pane.read_with(cx, |pane, _| pane.server_words())
}

#[gpui::test]
fn problems_are_known_and_go_with_the_text(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let (pane, cx) = bench.open("a.go", "a bad one\nand a worst\n", bench.options(), cx);
    until("two problems", cx, |cx| problems(&pane, cx) == ["bad", "worst"]);
    cx.simulate_input("not ");
    // Before the server has looked again.
    assert_eq!(problems(&pane, cx), ["bad", "worst"]);
    pane.read_with(cx, |pane, _| {
        assert_eq!(pane.problem_count().as_deref(), Some("1 error, 1 warning"));
        assert_eq!(pane.problem_at(6).unwrap().message, "a bad word");
        assert!(pane.problem_at(1).is_none());
    });
    select(&pane, &[0..13], cx);
    cx.simulate_input("bad bad");
    until("three problems", cx, |cx| problems(&pane, cx).len() == 3);
    cx.simulate_keystrokes("cmd-s ctrl-s");
    until("the save is told", cx, |_| bench.told("textDocument/didSave") > 0);
    // Another pane takes its place: the file is closed there.
    pane.update(cx, |pane, cx| pane.set_servers(None, cx));
    until("closed", cx, |_| bench.told("textDocument/didClose") == 1);
    assert!(problems(&pane, cx).is_empty());
    assert_eq!(foot(&pane, cx), None);
}

#[gpui::test]
fn from_one_problem_to_the_next(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let (pane, cx) = bench.open("a.go", "bad\n\n worst faint\n", bench.options(), cx);
    until("three problems", cx, |cx| problems(&pane, cx).len() == 3);
    let mut seen = Vec::new();
    for _ in 0..4 {
        cx.simulate_keystrokes("f8");
        seen.push(shown(&pane, cx).find('|').unwrap());
    }
    assert_eq!(seen, [6, 12, 0, 6]);
    cx.simulate_keystrokes("shift-f8 shift-f8");
    assert_eq!(shown(&pane, cx), "bad\n\n worst |faint\n");

    let list = |cx: &mut VisualTestContext| {
        pane.update_in(cx, |pane, window, cx| pane.list_problems(ProblemsOf::File, window, cx));
    };
    list(cx);
    let rows = |cx: &mut VisualTestContext| rows(&pane, cx);
    let (bad, worst) = ("warning|a bad word|Line 1:1", "error|a worst word|Line 3:2");
    assert_eq!(rows(cx).unwrap(), [bad, worst, "hint|a faint word|Line 3:8"]);
    cx.simulate_input("RST");
    assert_eq!(rows(cx).unwrap(), [worst]);
    cx.simulate_keystrokes("enter");
    assert_eq!((rows(cx), shown(&pane, cx)), (None, "bad\n\n |worst faint\n".into()));
    // The text has the keyboard again.
    cx.simulate_input("x");
    assert_eq!(shown(&pane, cx), "bad\n\n x|worst faint\n");
    list(cx);
    cx.simulate_keystrokes("down down down up escape");
    assert_eq!((rows(cx), shown(&pane, cx)), (None, "bad\n\n x|worst faint\n".into()));
}

/// Those of all the files that are open, in whatever window: the ones with
/// the worst first, and as the server finds them.
#[gpui::test]
fn problems_of_every_open_file(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let (faint, _) = bench.open("a.go", "faint\n", bench.options(), cx);
    let (_worst, _) = bench.open("src/b.go", "fine\nbad worst\n", bench.options(), cx);
    // A copy of the first in another checkout, and one without any problem.
    fs::create_dir_all(bench.folder.path().join("repo/other/.git")).unwrap();
    let (_other, _) = bench.open("other/a.go", "bad\n", bench.options(), cx);
    let (pane, cx) = bench.open("fine.go", "fine\n", bench.options(), cx);
    let gone = gone_to(&pane, cx);
    let summary = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, _| pane.picker.as_ref().unwrap().summary.clone())
    };
    let list = if cfg!(target_os = "macos") { "cmd-shift-m" } else { "ctrl-shift-m" };
    cx.simulate_keystrokes(list);
    let worst = "error|a worst word|src/b.go:2:5";
    let bad = "warning|a bad word|src/b.go:2:1";
    let copy = "warning|a bad word|other/a.go:1:1";
    let hint = "hint|a faint word|a.go:1:1";
    until("all are listed", cx, |cx| rows(&pane, cx).unwrap() == [worst, bad, copy, hint]);
    assert_eq!(summary(cx), "1 error, 2 warnings, 1 note in 3 files");
    // Every word, wherever in the row it is; and more as it is found.
    cx.simulate_input("WARN src bad");
    assert_eq!(rows(&pane, cx).unwrap(), [bad]);
    for _ in " src bad".chars() {
        cx.simulate_keystrokes("backspace");
    }
    assert_eq!(rows(&pane, cx).unwrap(), [bad, copy]);
    faint.update_in(cx, |pane, window, cx| {
        pane.select(&[0..5], cx);
        pane.type_text(None, "now bad", window, cx);
    });
    let more = "warning|a bad word|a.go:1:5";
    until("it is listed too", cx, |cx| rows(&pane, cx).unwrap() == [bad, more, copy]);
    assert_eq!(summary(cx), "1 error, 3 warnings in 3 files");
    // This file's, for the same words, and back.
    cx.simulate_keystrokes("tab");
    assert_eq!((rows(&pane, cx).unwrap(), summary(cx)), (vec![], String::new()));
    cx.simulate_keystrokes("tab down enter");
    let target = Target::Place { file: bench.folder.path().join("repo").join("a.go"), place: 4..4 };
    assert_eq!(*gone.borrow(), [target]);
    assert!(rows(&pane, cx).is_none());
}

/// Ask an Agent to Fix Problems…: those of every open file, as the list has
/// them, for the app's sheet; nothing where there is none.
#[gpui::test]
fn the_open_files_problems_go_to_an_agent(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let (_faint, _) = bench.open("a.go", "faint\n", bench.options(), cx);
    let (pane, cx) = bench.open("src/b.go", "fine\nbad worst\n", bench.options(), cx);
    until("its problems", cx, |cx| problems(&pane, cx).len() == 2);
    let told = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let kept = told.clone();
    cx.update(|_, cx| {
        let subscription = cx.subscribe(&pane, move |_, event: &EditorEvent, _| {
            if let EditorEvent::FixProblems(brief) = event {
                kept.borrow_mut().push(brief.clone());
            }
        });
        subscription.detach();
    });
    until("the other's too", cx, |cx| {
        pane.update(cx, |pane, cx| pane.fix_problems(cx));
        told.borrow().last().is_some_and(|brief| brief.text.contains("hint or note"))
    });
    let brief = told.borrow().last().cloned().unwrap();
    assert_eq!(
        brief.text,
        "Problems the editor shows — 1 error, 1 warning in 1 open file:\n\n\
         src/b.go:2:5: error: a worst word\n\
         src/b.go:2:1: warning: a bad word\n\n\
         1 hint or note left out."
    );
    assert_eq!(brief.subject, "1 error, 1 warning in 1 open file");
    assert_eq!(brief.question, "Fix these problems.");
}

#[gpui::test]
fn how_it_stands_is_said_in_words(cx: &mut TestAppContext) {
    let bench = Bench::new(&["mute"]);
    let (pane, cx) = bench.open_only("a.go", "", bench.options(), cx);
    until("it starts", cx, |_| !bench.log().is_empty());
    let (short, _) = foot(&pane, cx).unwrap();
    assert!(short.starts_with("Starting "), "{short}");
    drop(bench);
}

#[gpui::test]
fn a_server_that_isnt_there_is_named(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let (pane, cx) = bench.open_only("a.py", "", bench.options(), cx);
    until("it is missing", cx, |cx| status(&pane, cx) == Some(Status::Missing));
    let (short, whole) = foot(&pane, cx).unwrap();
    assert_eq!(short, "No language server: looked for basedpyright-langserver and others");
    assert!(whole.contains(", pyright-langserver"), "{whole}");
    // Of a file that has none, nothing is said and nobody is asked.
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let asks = asked.clone();
    let serving = Serving::new(bench.servers.clone()).asking(move |_, _| {
        asks.set(asks.get() + 1);
        Permission::Given
    });
    let path = bench.write("a.txt", "");
    let platform = bench.platform.clone();
    let options = Options { servers: Some(serving), ..Options::default() };
    let other = cx.update(|window, cx| {
        cx.new(|cx| EditorPane::open(path, &platform, options, Look::default(), window, cx))
    });
    until("it is read", cx, |cx| !other.read_with(cx, |pane, _| pane.is_reading()));
    assert_eq!((foot(&other, cx), asked.get()), (None, 0));
}

#[gpui::test]
fn one_that_ends_is_said_to_have_and_why(cx: &mut TestAppContext) {
    let bench = Bench::new(&["die=textDocument/didOpen"]);
    let (pane, cx) = bench.open_only("a.go", "bad", bench.options(), cx);
    // It is started once more, by the next key.
    until("it stopped", cx, |cx| {
        cx.simulate_input("x");
        matches!(status(&pane, cx), Some(Status::Failed(_)))
    });
    let (short, _) = foot(&pane, cx).unwrap();
    assert!(short.contains(" stopped: ") && short.len() > 20, "{short}");
    assert!(shown(&pane, cx).ends_with("x|bad"));
}

/// Asked about at the foot, it says why the last one ended, and starts again.
#[gpui::test]
fn one_that_ended_is_started_by_hand(cx: &mut TestAppContext) {
    let bench = Bench::new(&["die=textDocument/hover", "once=FILEdied"]);
    let (pane, cx) = bench.open("a.go", "a bad one", bench.options(), cx);
    pane.update(cx, |pane, cx| pane.restart_server(cx));
    let said = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.said.clone());
    let words = said(cx).unwrap();
    assert!(words.starts_with("Restarting ") && words.ends_with('…'), "{words}");
    until("another", cx, |_| bench.told("textDocument/didOpen") == 2);

    let is_failed =
        |cx: &mut VisualTestContext| matches!(status(&pane, cx), Some(Status::Failed(_)));
    until("it stopped twice", cx, |cx| {
        let _ = fs::remove_file(bench.folder.path().join("died"));
        pane.update_in(cx, |pane, window, cx| pane.show_hover(&keys::ShowHover, window, cx));
        is_failed(cx)
    });
    pane.update_in(cx, |pane, window, cx| pane.ask_about_server(window, cx));
    let (question, told) = cx.pending_prompt().unwrap();
    assert!(question.contains(" stopped: exit code 3: fake: I can't go on"), "{question}");
    assert!(told.contains("It wrote last:"), "{told}");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert!(is_failed(cx));
    let _ = fs::write(bench.folder.path().join("died"), "");
    pane.update_in(cx, |pane, window, cx| pane.ask_about_server(window, cx));
    cx.simulate_prompt_answer("Restart");
    until("it runs", cx, |cx| {
        status(&pane, cx) == Some(Status::Running) && problems(&pane, cx) == ["bad"]
    });
    let words = said(cx).unwrap();
    assert!(words.ends_with("The last one ended: exit code 3: fake: I can't go on"), "{words}");
    cx.simulate_keystrokes("right");
    assert_eq!(said(cx), None);

    // One that nobody serves says so.
    pane.update(cx, |pane, cx| {
        pane.set_servers(None, cx);
        pane.restart_server(cx);
    });
    assert_eq!(said(cx).unwrap(), "No language server is there for this file");
}

#[gpui::test]
fn it_waits_to_be_allowed(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let answer = std::rc::Rc::new(std::cell::Cell::new(Permission::NotYet));
    let answers = answer.clone();
    let serving = Serving::new(bench.servers.clone()).asking(move |_, _| answers.get());
    let options = Options { servers: Some(serving), ..Options::default() };
    let (pane, cx) = bench.open_only("a.go", "bad", options, cx);
    until("it is read", cx, |cx| !pane.read_with(cx, |pane, _| pane.is_reading()));
    assert_eq!(foot(&pane, cx).unwrap().0, "The language server waits to be allowed");
    answer.set(Permission::Refused);
    pane.update(cx, |pane, cx| pane.serve(cx));
    assert_eq!(foot(&pane, cx), None);
    assert!(bench.log().is_empty(), "nothing was started");
    answer.set(Permission::Given);
    pane.update(cx, |pane, cx| pane.serve(cx));
    until("it runs", cx, |cx| problems(&pane, cx) == ["bad"]);
}
