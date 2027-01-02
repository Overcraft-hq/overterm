//! Another name for something, in all its files; and texts as their formatter
//! has them. In real panes, from the tests' server (`serving.rs`).

use std::fs;
use std::time::Duration;

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext, WindowHandle};
use serde_json::{Value, json};

use super::serving::{Bench, until};
use super::{Shown, select, shown};
use crate::{EditorPane, Look, Options, keys};

fn said(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| pane.said.as_ref().map(ToString::to_string))
}

/// What the field says, while it is there.
fn field(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| pane.renames())
}

/// These parts of the first line, each to be `new`.
fn edits(places: &[(u32, u32)], new: &str) -> Value {
    let edit = |&(from, to): &(u32, u32)| {
        let place = |character: u32| json!({"line": 0, "character": character});
        json!({"range": {"start": place(from), "end": place(to)}, "newText": new})
    };
    places.iter().map(edit).collect()
}

/// A file of the checkout in a window of its own.
fn beside(
    bench: &Bench,
    name: &str,
    options: Options,
    cx: &mut VisualTestContext,
) -> (Entity<EditorPane>, WindowHandle<Shown>) {
    let (path, platform) = (bench.folder.path().join("repo").join(name), bench.platform.clone());
    let made = std::rc::Rc::new(std::cell::OnceCell::new());
    let kept = made.clone();
    let window = cx.cx.add_window(|window, cx| {
        let look = Look::default();
        let pane = cx.new(|cx| EditorPane::open(path, &platform, options, look, window, cx));
        let _ = kept.set(pane.clone());
        Shown(pane)
    });
    let pane = made.get().unwrap().clone();
    until("it is read", cx, |cx| !pane.read_with(cx, |pane, _| pane.is_reading()));
    (pane, window)
}

#[gpui::test]
fn in_one_file_it_is_done_at_once(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let (pane, cx) = bench.open("a.go", "one two\nthree one\n", bench.options(), cx);
    select(&pane, &[3..3], cx);
    cx.simulate_keystrokes("f2");
    assert!(field(&pane, cx).unwrap().ends_with(" renames it, Esc leaves it"));
    // The old name is there to be written over.
    cx.simulate_input("uno");
    cx.simulate_keystrokes("enter");
    until("renamed", cx, |cx| shown(&pane, cx) == "uno| two\nthree uno\n");
    assert_eq!(field(&pane, cx), None);
    assert!(!cx.has_pending_prompt());
    until("said", cx, |cx| said(&pane, cx).as_deref() == Some("Renamed 2 places in 1 file"));
    // One step, not saved, and the text has the keyboard.
    let path = bench.folder.path().join("repo").join("a.go");
    assert!(pane.read_with(cx, |pane, _| pane.is_unsaved()));
    assert_eq!(fs::read_to_string(path).unwrap(), "one two\nthree one\n");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" });
    assert!(shown(&pane, cx).ends_with(" two\nthree one\n"));
    let is_same = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| !pane.is_unsaved());
    assert!(is_same(cx));

    // Left alone, by Esc or with the same name.
    select(&pane, &[1..1], cx);
    for last in ["escape", "enter"] {
        cx.simulate_keystrokes("f2");
        assert!(field(&pane, cx).is_some());
        cx.simulate_keystrokes(last);
        assert_eq!(field(&pane, cx), None);
    }
    assert!(is_same(cx));
    select(&pane, &[8..8], cx);
    cx.simulate_keystrokes("left left left left f2");
    assert!(field(&pane, cx).is_some(), "right after a name");
}

#[gpui::test]
fn in_other_files_it_is_said_first(cx: &mut TestAppContext) {
    let bench = Bench::answering(|bench| {
        let changes = [
            (bench.uri("a.go"), edits(&[(0, 3)], "uno")),
            (bench.uri("in/closed.go"), edits(&[(0, 3), (4, 7)], "uno")),
            (bench.uri("open.go"), edits(&[(2, 5)], "uno")),
            (bench.uri("unsaved.txt"), edits(&[(0, 3)], "uno")),
        ];
        let changes: serde_json::Map<_, _> = changes.into_iter().collect();
        json!({"textDocument/rename": {"changes": changes}})
    });
    let closed = bench.write("in/closed.go", "one one\r\n");
    let open = bench.write("open.go", "  one\n");
    let unsaved = bench.write("unsaved.txt", "one\n");
    let (pane, cx) = bench.open("a.go", "one\n", bench.options(), cx);
    let (other, _) = beside(&bench, "open.go", bench.options(), cx);
    // The server doesn't have this one's text.
    let (third, window) = beside(&bench, "unsaved.txt", Options::default(), cx);
    let mut inside = VisualTestContext::from_window(window.into(), &cx.cx);
    third.update_in(&mut inside, |pane, window, cx| pane.type_text(None, "x", window, cx));
    until("both are told", cx, |_| bench.told("textDocument/didOpen") == 2);

    let rename = |cx: &mut VisualTestContext| {
        select(&pane, &[0..0], cx);
        cx.update(|window, _| window.activate_window());
        cx.simulate_keystrokes("f2");
        cx.simulate_input("uno");
        cx.simulate_keystrokes("enter");
        until("asked", cx, |cx| cx.has_pending_prompt());
    };
    rename(cx);
    let (question, about) = cx.pending_prompt().unwrap();
    assert_eq!(question, "Rename “one” to “uno” where it can be?");
    let inner = std::path::Path::new("in").join("closed.go");
    let why = "it has unsaved edits the language server doesn’t know of";
    let expected = format!(
        "4 places in 3 files\na.go: 1\n{}: 2\nopen.go: 1\n\n\
         The old name stays in\nunsaved.txt: {why}",
        inner.display()
    );
    let sorted = |text: &str| {
        let mut lines: Vec<_> = text.lines().map(str::to_owned).collect();
        lines.sort();
        lines
    };
    assert_eq!(sorted(&about), sorted(&expected));
    // Nothing is done yet, nor with a no.
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(shown(&pane, cx), "|one\n");
    assert_eq!(fs::read_to_string(&closed).unwrap(), "one one\r\n");

    rename(cx);
    cx.simulate_prompt_answer("Rename There");
    until("renamed", cx, |cx| shown(&pane, cx) == "uno|\n");
    until("said", cx, |cx| said(&pane, cx).as_deref() == Some("Renamed 4 places in 3 files"));
    assert_eq!(fs::read_to_string(&closed).unwrap(), "uno uno\r\n");
    assert_eq!(fs::read_to_string(&unsaved).unwrap(), "one\n");
    // One that is open changes where it is, and is written as the others are.
    assert_eq!(other.read_with(cx, |pane, _| pane.text().to_string()), "  uno\n");
    let own = bench.folder.path().join("repo").join("a.go");
    until("written", cx, |_| {
        let is = |path, text| fs::read_to_string(path).unwrap() == text;
        is(&open, "  uno\n") && is(&own, "uno\n")
    });
}

/// Between the question and the answer all may change.
#[gpui::test]
fn what_changed_meanwhile_is_left(cx: &mut TestAppContext) {
    let bench = Bench::answering(|bench| {
        let changes = ["a.go", "b.go", "c.go", "gone.go"]
            .map(|name| (bench.uri(name), edits(&[(0, 3)], "uno")));
        let changes: serde_json::Map<_, _> = changes.into_iter().collect();
        json!({"textDocument/rename": {"changes": changes}})
    });
    let [second, third, gone] = ["b.go", "c.go", "gone.go"].map(|name| bench.write(name, "one\n"));
    let (pane, cx) = bench.open("a.go", "one\n", bench.options(), cx);
    cx.simulate_keystrokes("f2");
    cx.simulate_input("uno");
    cx.simulate_keystrokes("enter");
    until("asked", cx, |cx| cx.has_pending_prompt());
    assert_eq!(cx.pending_prompt().unwrap().0, "Rename “one” to “uno”?");
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| pane.type_text(None, "x", window, cx));
    });
    fs::write(&second, "another one\n").unwrap();
    fs::remove_file(&gone).unwrap();
    cx.simulate_prompt_answer("Rename");
    until("said", cx, |cx| cx.has_pending_prompt());
    let (question, about) = cx.pending_prompt().unwrap();
    assert_eq!(question, "Not all of it was renamed");
    let mut lines: Vec<_> = about.lines().collect();
    lines.sort_unstable();
    let kept = ["a.go", "b.go", "gone.go"].map(|name| format!("{name}: it was edited meanwhile"));
    assert_eq!(lines[1..], kept, "after {}", lines[0]);
    cx.simulate_prompt_answer("OK");
    assert_eq!(shown(&pane, cx), "x|one\n");
    assert_eq!(fs::read_to_string(second).unwrap(), "another one\n");
    assert_eq!(fs::read_to_string(third).unwrap(), "uno\n");
    assert!(!gone.exists());
}

#[gpui::test]
fn a_name_that_cant_be_is_said_at_the_field(cx: &mut TestAppContext) {
    let no = json!({"error": {"code": 1, "message": "not a name"}});
    let bench = Bench::answering(|_| json!({"textDocument/rename": no}));
    let (pane, cx) = bench.open("a.go", "one  \n", bench.options(), cx);
    cx.simulate_keystrokes("f2");
    cx.simulate_input("1");
    cx.simulate_keystrokes("enter");
    until("it says why", cx, |cx| field(&pane, cx).as_deref() == Some("Not a name"));
    cx.simulate_keystrokes("escape");
    assert_eq!((field(&pane, cx), shown(&pane, cx)), (None, "|one  \n".into()));
    select(&pane, &[4..4], cx);
    cx.simulate_keystrokes("f2");
    assert_eq!(said(&pane, cx).as_deref(), Some("There is no name here"));
}

fn formats(new: &str, to: (u32, u32)) -> Value {
    let place = |(line, character): (u32, u32)| json!({"line": line, "character": character});
    let range = json!({"start": place((0, 0)), "end": place(to)});
    json!({
        "textDocument/formatting": [{"range": range, "newText": new}],
    })
}

#[gpui::test]
fn the_text_is_formatted(cx: &mut TestAppContext) {
    let bench = Bench::answering(|_| formats("one\n  two\n", (2, 0)));
    let (pane, cx) = bench.open("a.go", " one\ntwo\n", bench.options(), cx);
    select(&pane, &[7..7], cx);
    let key = if cfg!(target_os = "linux") { "ctrl-shift-i" } else { "shift-alt-f" };
    cx.simulate_keystrokes(key);
    // All of it is another; the caret is in its line still.
    until("formatted", cx, |cx| shown(&pane, cx) == "one\n  |two\n");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" });
    let text = |cx: &mut VisualTestContext| shown(&pane, cx).replace(['|', '«', '»'], "");
    assert_eq!(text(cx), " one\ntwo\n");
    // What is typed before the answer is there is worth more.
    pane.update_in(cx, |pane, window, cx| {
        pane.format_document(&keys::FormatDocument, window, cx);
        pane.type_text(None, "x", window, cx);
    });
    until("asked again", cx, |_| bench.told("textDocument/formatting") == 2);
    let is_done = |cx: &mut VisualTestContext| {
        cx.run_until_parked();
        pane.read_with(cx, |pane, _| pane.formatting.as_ref().unwrap().is_ready())
    };
    until("answered", cx, is_done);
    assert!(text(cx).contains('x') && text(cx).starts_with(" one"), "{}", text(cx));
}

#[gpui::test]
fn a_save_formats_first_if_it_is_to(cx: &mut TestAppContext) {
    let bench = Bench::answering(|_| formats("one\n", (0, 4)));
    let options = Options { format_on_save: true, ..bench.options() };
    let (pane, cx) = bench.open("a.go", " one\n", options, cx);
    let path = bench.folder.path().join("repo").join("a.go");
    let save = if cfg!(target_os = "macos") { "cmd-s" } else { "ctrl-s" };
    cx.simulate_keystrokes(save);
    until("saved", cx, |_| fs::read_to_string(&path).unwrap() == "one\n\n");
    until("and nothing is unsaved", cx, |cx| !pane.read_with(cx, |pane, _| pane.is_unsaved()));
    pane.update(cx, |pane, _| pane.set_format_on_save(false));
    cx.simulate_input("x");
    cx.simulate_keystrokes(save);
    until("saved", cx, |_| fs::read_to_string(&path).unwrap().contains('x'));
    assert_eq!(bench.told("textDocument/formatting"), 1);
}

/// It is saved all the same, and closing waits for it without a question.
#[gpui::test]
fn a_save_waits_only_so_long(cx: &mut TestAppContext) {
    let bench = Bench::new(&["silent=textDocument/formatting"]);
    let options = Options { format_on_save: true, ..bench.options() };
    let (pane, cx) = bench.open("a.go", "one\n", options, cx);
    let path = bench.folder.path().join("repo").join("a.go");
    cx.simulate_input("x");
    let saved = pane.update_in(cx, |pane, window, cx| pane.save(window, cx));
    until("asked", cx, |_| bench.told("textDocument/formatting") == 1);
    assert_eq!(fs::read_to_string(&path).unwrap(), "one\n");
    let closes = pane.update_in(cx, |pane, window, cx| pane.may_close(window, cx));
    assert!(!cx.has_pending_prompt());
    until("both are asked", cx, |_| bench.told("textDocument/formatting") == 2);
    cx.executor().advance_clock(Duration::from_secs(4));
    until("saved", cx, |_| saved.is_ready() && closes.is_ready());
    assert_eq!(fs::read_to_string(&path).unwrap(), "xone\n");
    let words = said(&pane, cx).unwrap();
    assert!(words.starts_with("Saved as it is, not formatted. "), "{words}");
}
