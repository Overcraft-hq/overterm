//! A program beside the language server.

use std::cell::{Cell, RefCell};
use std::path::Path;
use std::rc::Rc;

use gpui::{App, Entity, Modifiers, Task, TestAppContext, VisualTestContext};
use overterm_text::Rope;

use super::changes::{dispatch, text};
use super::disk::Files;
use super::marks::UNDO;
use super::serving::Bench;
use super::{select, shown};
use crate::{EditorEvent, EditorPane, Found, Helper, Helps, Look, Options, Stands, Wants};

/// Has two spaces before each `=` line, and says so to a save when it is told to.
#[derive(Default)]
struct Program {
    formats_saves: Cell<bool>,
    fails: Cell<bool>,
    asked: RefCell<Vec<Wants>>,
}

impl Helps for Program {
    fn knows(&self, file: &Path, _: &App) -> bool {
        file.extension().is_some_and(|it| it == "tf")
    }

    fn format(
        &self,
        file: &Path,
        text: &Rope,
        wants: Wants,
        cx: &mut App,
    ) -> Option<Task<Result<String, String>>> {
        if !self.knows(file, cx) || wants == Wants::Save && !self.formats_saves.get() {
            return None;
        }
        self.asked.borrow_mut().push(wants);
        if self.fails.get() {
            return Some(Task::ready(Err("line 2:\n Unclosed block".into())));
        }
        let text = text.to_string().replace("\nb", "\n  b");
        Some(cx.background_executor().spawn(async move { Ok(text) }))
    }
}

fn open<'a>(
    name: &str,
    text: &str,
    files: &Files,
    program: &Rc<Program>,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, Rc<RefCell<Vec<EditorEvent>>>, &'a mut VisualTestContext) {
    let path = files.write(name, text);
    let options = Options { helper: Some(Helper(program.clone())), ..Options::default() };
    open_with(&path, files, options, cx)
}

fn open_with<'a>(
    path: &Path,
    files: &Files,
    options: Options,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, Rc<RefCell<Vec<EditorEvent>>>, &'a mut VisualTestContext) {
    cx.executor().allow_parking();
    let (path, platform) = (path.to_owned(), files.platform.clone());
    let (pane, cx) = super::with(cx, |window, cx| {
        EditorPane::open(path, &platform, options, Look::default(), window, cx)
    });
    let heard = Rc::new(RefCell::new(Vec::new()));
    let hears = heard.clone();
    cx.update(|_, cx| {
        cx.subscribe(&pane, move |_, event: &EditorEvent, _| {
            hears.borrow_mut().push(event.clone())
        })
        .detach();
    });
    (pane, heard, cx)
}

fn said(pane: &Entity<EditorPane>, cx: &VisualTestContext) -> String {
    pane.read_with(cx, |pane, _| pane.said.clone().unwrap_or_default().into())
}

#[gpui::test]
fn the_text_as_the_program_has_it(cx: &mut TestAppContext) {
    let (files, program) = (Files::new(), Rc::new(Program::default()));
    let (pane, _, cx) = open("a.tf", "a {\nb = 1\n}\n", &files, &program, cx);
    select(&pane, &[8..8], cx);
    dispatch("editor.format", cx);
    // One step to take back, and the caret beside what it was beside.
    assert_eq!(shown(&pane, cx), "a {\n  b = 1|\n}\n".replace("1|", "|1"));
    assert_eq!(program.asked.take(), [Wants::Person]);
    dispatch("editor.format", cx);
    assert_eq!(said(&pane, cx), "There is nothing to format");
    cx.simulate_keystrokes(UNDO);
    assert_eq!(text(&pane, cx), "a {\nb = 1\n}\n");
    program.fails.set(true);
    dispatch("editor.format", cx);
    assert_eq!(said(&pane, cx), "Not formatted: line 2: Unclosed block");
    assert_eq!(text(&pane, cx), "a {\nb = 1\n}\n");
}

/// With a save only where the program says so, whatever the setting for servers.
#[gpui::test]
fn before_a_save(cx: &mut TestAppContext) {
    let (files, program) = (Files::new(), Rc::new(Program::default()));
    let (pane, _, cx) = open("a.tf", "a\nb\n", &files, &program, cx);
    let path = pane.read_with(cx, |pane, _| pane.file().unwrap().to_owned());
    let written = || std::fs::read_to_string(&path).unwrap();
    let save = |cx: &mut VisualTestContext| {
        let saved = pane.update_in(cx, |pane, window, cx| pane.save(window, cx));
        cx.run_until_parked();
        assert_eq!(futures::FutureExt::now_or_never(saved), Some(true));
    };
    cx.simulate_input("x");
    save(cx);
    assert_eq!(written(), "xa\nb\n");
    program.formats_saves.set(true);
    cx.simulate_input("y");
    save(cx);
    assert_eq!(written(), "xya\n  b\n");
    program.fails.set(true);
    cx.simulate_input("z");
    save(cx);
    assert_eq!(written(), "xyza\n  b\n");
    assert_eq!(said(&pane, cx), "Saved as it is, not formatted: line 2: Unclosed block");
}

/// Beside a line, at the foot, one after another; and gone with the next edit.
#[gpui::test]
fn what_it_found_is_shown_until_the_text_is_another(cx: &mut TestAppContext) {
    let (files, program) = (Files::new(), Rc::new(Program::default()));
    let (pane, heard, cx) = open("a.tf", "one\ntwo\nthree\n", &files, &program, cx);
    let found = |place, is_error, words: &str| Found {
        place,
        is_error,
        words: words.into(),
        program: "terraform validate",
    };
    let version = pane.read_with(cx, |pane, _| pane.version());
    let count = |cx: &VisualTestContext| pane.read_with(cx, |pane, _| pane.problem_count());
    pane.update(cx, |pane, cx| {
        pane.set_found(vec![found(8..13, false, "later"), found(4..7, true, "now")], cx);
        let whole = "terraform validate: 1 error".into();
        pane.set_stands(Some(Stands { short: "1 error".into(), whole }), cx);
    });
    cx.run_until_parked();
    assert_eq!(count(cx).as_deref(), Some("1 error, 1 warning"));
    let words = |at, cx: &VisualTestContext| {
        pane.read_with(cx, |pane, _| pane.problem_at(at).map(|it| it.message.clone()))
    };
    assert_eq!([words(5, cx), words(9, cx)], [Some("now".into()), Some("later".into())]);
    dispatch("editor.nextProblem", cx);
    assert_eq!(shown(&pane, cx), "one\n|two\nthree\n");
    // Its place at the foot is pressed: the app is told.
    let at = cx.debug_bounds("helper").expect("it is at the foot").center();
    heard.take();
    cx.simulate_click(at, Modifiers::none());
    assert!(heard.take().contains(&EditorEvent::HelperPressed));
    dispatch("terraform.validate", cx);
    assert!(heard.take().contains(&EditorEvent::Validate));
    cx.simulate_input("x");
    assert_eq!(count(cx), None);
    assert_ne!(pane.read_with(cx, |pane, _| pane.version()), version);
}

/// A file it has nothing to do with, and one that a server has too.
#[gpui::test]
fn of_other_files_it_knows_nothing(cx: &mut TestAppContext) {
    let (files, program) = (Files::new(), Rc::new(Program::default()));
    let (pane, heard, cx) = open("a.txt", "a\nb\n", &files, &program, cx);
    dispatch("terraform.validate", cx);
    dispatch("editor.format", cx);
    assert!(!heard.borrow().contains(&EditorEvent::Validate));
    assert_eq!((text(&pane, cx), program.asked.take()), ("a\nb\n".into(), vec![]));
}

#[gpui::test]
fn beside_what_a_server_found(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let (pane, cx) = bench.open("a.go", "a bad one\nand good\n", bench.options(), cx);
    let count = |cx: &VisualTestContext| pane.read_with(cx, |pane, _| pane.service.problems.len());
    super::serving::until("found", cx, |cx| count(cx) == 1);
    let found = Found { place: 0..1, is_error: false, words: "it".into(), program: "p" };
    pane.update(cx, |pane, cx| pane.set_found(vec![found], cx));
    assert_eq!(count(cx), 2);
    // The server's stays, the program's was about a text that is gone.
    select(&pane, &[19..19], cx);
    cx.simulate_input("x");
    super::serving::until("one", cx, |cx| count(cx) == 1);
}
