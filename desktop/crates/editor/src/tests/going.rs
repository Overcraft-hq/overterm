//! What is known of a word, what a call takes, and where things are: in a
//! real pane, from the tests' server (`serving.rs`).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, px};
use overterm_syntax::Language;
use serde_json::{Value, json};

use super::completing::put;
use super::serving::{Bench, until};
use super::{of_text, select, shown};
use crate::{EditorEvent, EditorPane, Options, Target, VimMemory};

fn hovered(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| pane.hovered())
}

fn signature(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| pane.signature())
}

pub(super) fn said(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| pane.said.as_ref().map(ToString::to_string))
}

pub(super) fn rows(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<Vec<String>> {
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| pane.picker.as_ref().map(|picker| picker.texts()))
}

pub(super) fn gone_to(
    pane: &Entity<EditorPane>,
    cx: &mut VisualTestContext,
) -> Rc<RefCell<Vec<Target>>> {
    let gone = Rc::new(RefCell::new(Vec::new()));
    let kept = gone.clone();
    cx.update(|_, cx| {
        let told = cx.subscribe(pane, move |_, event: &EditorEvent, _| {
            if let EditorEvent::GoTo(target) = event {
                kept.borrow_mut().push(target.clone());
            }
        });
        told.detach();
    });
    gone
}

/// The middle of the letter at a place.
fn letter(pane: &Entity<EditorPane>, at: usize, cx: &mut VisualTestContext) -> Point<Pixels> {
    cx.run_until_parked();
    pane.read_with(cx, |pane, cx| {
        let place = pane.view.read(cx).range_to_bounds(&(at..at + 1)).unwrap();
        place.center()
    })
}

fn wait(milliseconds: u64, cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(milliseconds));
    cx.run_until_parked();
}

/// A place of a line, as the protocol has it.
fn place(uri: &str, line: u32, from: u32, to: u32) -> Value {
    let range = json!({
        "start": {"line": line, "character": from},
        "end": {"line": line, "character": to},
    });
    json!({"uri": uri, "range": range})
}

const NO_KEYS: Modifiers =
    Modifiers { control: false, alt: false, shift: false, platform: false, function: false };

#[gpui::test]
fn the_word_under_the_pointer(cx: &mut TestAppContext) {
    let hover = json!({"contents": {"kind": "markdown", "value": "```go\nvar bad int\n```\nIs *not* good."}});
    let bench = Bench::answering(|_| json!({"textDocument/hover": hover}));
    let (pane, cx) = bench.open("a.go", "is bad and more\n", bench.options(), cx);
    until("a problem", cx, |cx| pane.read_with(cx, |pane, _| pane.problem_count().is_some()));
    let bad = letter(&pane, 5, cx);
    cx.simulate_mouse_move(bad, None, NO_KEYS);
    wait(300, cx);
    assert_eq!(hovered(&pane, cx), None, "it goes on");
    wait(200, cx);
    let all = "bad: a bad word\nvar bad int\nIs *not* good.";
    until("what it is", cx, |cx| hovered(&pane, cx).as_deref() == Some(all));
    // Within the word it stays; away from it, it goes after a while.
    let place = letter(&pane, 3, cx);
    cx.simulate_mouse_move(place, None, NO_KEYS);
    wait(1000, cx);
    assert!(hovered(&pane, cx).is_some());
    let place = letter(&pane, 9, cx);
    cx.simulate_mouse_move(place + point(px(0.), px(200.)), None, NO_KEYS);
    assert!(hovered(&pane, cx).is_some());
    wait(1000, cx);
    assert_eq!(hovered(&pane, cx), None);
    // Onto it, and it stays as long as the pointer does.
    cx.simulate_mouse_move(bad, None, NO_KEYS);
    wait(500, cx);
    until("again", cx, |cx| hovered(&pane, cx).as_deref() == Some(all));
    cx.simulate_mouse_move(bad + point(px(0.), px(30.)), None, NO_KEYS);
    wait(2000, cx);
    assert!(hovered(&pane, cx).is_some(), "the pointer is over it");
    // A key, and it is out of the way.
    cx.simulate_input("x");
    assert_eq!(hovered(&pane, cx), None);
}

#[gpui::test]
fn the_word_at_the_caret(cx: &mut TestAppContext) {
    let bench = Bench::answering(|_| json!({"textDocument/hover": null}));
    let (pane, cx) = bench.open("a.go", "", bench.options(), cx);
    let key = if cfg!(target_os = "macos") { "alt-f1" } else { "ctrl-f1" };
    put(&pane, "is bad| and\n", cx);
    until("a problem", cx, |cx| pane.read_with(cx, |pane, _| pane.problem_count().is_some()));
    cx.simulate_keystrokes(key);
    until("asked", cx, |_| bench.told("textDocument/hover") == 1);
    assert_eq!(hovered(&pane, cx).unwrap(), "bad: a bad word");
    cx.simulate_keystrokes("escape");
    assert_eq!(hovered(&pane, cx), None);
    // The next problem says what it is.
    cx.simulate_keystrokes("f8");
    assert_eq!(hovered(&pane, cx).unwrap(), "bad: a bad word");
    cx.simulate_keystrokes("right");
    assert_eq!(hovered(&pane, cx), None);
    cx.simulate_keystrokes("home");
    cx.simulate_keystrokes(key);
    until("it says so", cx, |cx| said(&pane, cx).as_deref() == Some("Nothing is known about this"));
    cx.simulate_keystrokes("right");
    assert_eq!(said(&pane, cx), None);
    // What is wrong with it can go without a key: the next server finds nothing.
    cx.simulate_keystrokes("f8");
    assert_eq!(hovered(&pane, cx).unwrap(), "bad: a bad word");
    bench.serve("go", &["mute"]);
    pane.update(cx, |pane, cx| pane.restart_server(cx));
    until("nothing is wrong", cx, |cx| hovered(&pane, cx).is_none());
}

#[gpui::test]
fn what_a_call_takes(cx: &mut TestAppContext) {
    let first = json!({"label": "a: Int", "documentation": "The first.\n\nMore of it."});
    let call = json!({
        "label": "f(a: Int, b: Int)",
        "documentation": "Adds.",
        "parameters": [first, {"label": "b: Int"}],
    });
    let help = json!({"signatures": [call], "activeParameter": 0});
    let bench = Bench::answering(|_| json!({"textDocument/signatureHelp": help}));
    let (pane, cx) = bench.open("a.go", "", bench.options(), cx);
    let asked = || bench.told("textDocument/signatureHelp");
    cx.simulate_input("f");
    assert_eq!(signature(&pane, cx), None);
    cx.simulate_input("(");
    let all = "f(<a: Int>, b: Int)|The first.|Adds.";
    until("the call", cx, |cx| signature(&pane, cx).as_deref() == Some(all));
    assert_eq!(asked(), 1);
    // The server says what each letter means for it.
    cx.simulate_input("1");
    until("asked again", cx, |_| asked() == 2);
    assert!(signature(&pane, cx).is_some());
    cx.simulate_keystrokes("backspace");
    until("and when one goes", cx, |_| asked() == 3);
    cx.simulate_keystrokes("left");
    assert_eq!(signature(&pane, cx), None, "before the call");
    cx.simulate_input("(");
    until("the call", cx, |cx| signature(&pane, cx).is_some());
    cx.simulate_keystrokes("escape");
    assert_eq!(signature(&pane, cx), None);
    cx.simulate_input("2");
    assert_eq!(signature(&pane, cx), None);
}

#[gpui::test]
fn to_a_definition(cx: &mut TestAppContext) {
    let definition = |bench: &Bench| place(&bench.uri("a.go"), 0, 4, 7);
    let bench = Bench::answering(|bench| json!({"textDocument/definition": definition(bench)}));
    let (pane, cx) = bench.open("a.go", "var one\n\n  one two\n", bench.options(), cx);
    select(&pane, &[12..12], cx);
    cx.simulate_keystrokes("f12");
    let found = "var «one»\n\n  one two\n";
    until("there", cx, |cx| shown(&pane, cx) == found);
    // By a click with the key that opens links, which shows the word as one.
    select(&pane, &[8..8], cx);
    let (at, held) = (letter(&pane, 12, cx), cx.update(|_, cx| Modifiers::secondary_key(cx)));
    cx.simulate_mouse_move(at, None, NO_KEYS);
    let link = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, _| pane.link().map(|link| pane.text().slice(link).to_string()))
    };
    assert_eq!(link(cx), None);
    cx.simulate_modifiers_change(held);
    assert_eq!(link(cx).as_deref(), Some("one"));
    cx.simulate_modifiers_change(NO_KEYS);
    assert_eq!(link(cx), None);
    // The text is another under the pointer, with the key still held.
    cx.simulate_modifiers_change(held);
    let all = 0..pane.read_with(cx, |pane, _| pane.text().len());
    select(&pane, &[all], cx);
    assert!(link(cx).is_some());
    cx.update(|window, cx| {
        pane.update(cx, |pane, cx| {
            pane.type_text(None, "x", window, cx);
            assert_eq!(pane.link(), None);
        });
    });
    cx.run_until_parked();
    cx.simulate_modifiers_change(NO_KEYS);
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" });
    select(&pane, &[8..8], cx);
    cx.simulate_click(at, held);
    until("there again", cx, |cx| shown(&pane, cx) == found);
    // A plain one is the text's.
    cx.simulate_click(at, NO_KEYS);
    cx.run_until_parked();
    let caret = shown(&pane, cx).find('|').unwrap();
    assert!((11..=13).contains(&caret), "{caret}");
    // Vim takes no selection for it: that is a mode of its own.
    let memory = Some(VimMemory::default());
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.set_vim(memory, window, cx)));
    cx.simulate_keystrokes("f12");
    until("there", cx, |cx| shown(&pane, cx) == "var |one\n\n  one two\n");
}

#[gpui::test]
fn into_another_file(cx: &mut TestAppContext) {
    let bench = Bench::answering(|bench| {
        let (own, other) = (bench.uri("a.go"), bench.uri("in/b c.go"));
        json!({
            "textDocument/definition": place(&other, 1, 5, 8),
            "textDocument/references": [
                place(&own, 0, 0, 3), place(&other, 1, 5, 8), place(&bench.uri("gone.go"), 6, 0, 1),
            ],
        })
    });
    let other = bench.write("in/b c.go", "package b\nfunc Öne() {}\n");
    let (pane, cx) = bench.open("a.go", "one()\n", bench.options(), cx);
    let gone = gone_to(&pane, cx);
    cx.simulate_keystrokes("f12");
    until("told to go there", cx, |_| gone.borrow().len() == 1);
    assert_eq!(shown(&pane, cx), "|one()\n");
    let target = gone.borrow()[0].clone();
    assert_eq!(target.file().canonicalize().unwrap(), other.canonicalize().unwrap());

    cx.simulate_keystrokes("shift-f12");
    until("a list", cx, |cx| rows(&pane, cx).is_some());
    let path = std::path::Path::new("in").join("b c.go");
    let there = format!("|{}:2|func Öne() {{}}", path.display());
    let gone_file = bench.folder.path().join("repo").join("gone.go");
    let all = rows(&pane, cx).unwrap();
    assert_eq!(all[..2], ["|a.go:1|one()".to_owned(), there.clone()]);
    // One that can't be read has a place all the same.
    assert!(all[2].ends_with("gone.go:7|"), "{} {all:?}", gone_file.display());
    cx.simulate_input("öne");
    assert_eq!(rows(&pane, cx).unwrap(), [there]);
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!(gone.borrow().len(), 2);

    // The owner opens it, and it goes there once it is read.
    let platform = bench.platform.clone();
    let opened = cx.update(|window, cx| {
        use gpui::AppContext as _;
        cx.new(|cx| {
            let look = crate::Look::default();
            let mut pane = EditorPane::open(other, &platform, Options::default(), look, window, cx);
            pane.go_to(&target, cx);
            pane
        })
    });
    until("it is read", cx, |cx| !opened.read_with(cx, |pane, _| pane.is_reading()));
    assert_eq!(shown(&opened, cx), "package b\nfunc «Öne»() {}\n");
}

#[gpui::test]
fn nowhere_to_go(cx: &mut TestAppContext) {
    let no = json!({"error": {"code": 1, "message": "no such\nname"}});
    let bench =
        Bench::answering(|_| json!({"textDocument/definition": [], "textDocument/references": no}));
    let (pane, cx) = bench.open("a.go", "one\n", bench.options(), cx);
    cx.simulate_keystrokes("f12");
    until("it says so", cx, |cx| said(&pane, cx).as_deref() == Some("No definition was found"));
    cx.simulate_keystrokes("shift-f12");
    until("and why", cx, |cx| said(&pane, cx).as_deref() == Some("No such name"));
    cx.simulate_input("x");
    assert_eq!(said(&pane, cx), None);
}

#[gpui::test]
fn without_a_server_it_is_said(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one\n", Options::default(), cx);
    for key in ["f12", "shift-f12"] {
        cx.simulate_keystrokes(key);
        let words = "No language server is there for this file";
        assert_eq!(said(&pane, cx).as_deref(), Some(words));
        cx.simulate_keystrokes("right");
        assert_eq!(said(&pane, cx), None);
    }
}

/// What takes long is said to; what the person doesn't wait for is let go.
#[gpui::test]
fn a_server_that_takes_its_time(cx: &mut TestAppContext) {
    let bench = Bench::new(&["silent=textDocument/definition"]);
    let (pane, cx) = bench.open("a.go", "one\n", bench.options(), cx);
    cx.simulate_keystrokes("f12");
    assert_eq!(said(&pane, cx), None);
    wait(500, cx);
    assert_eq!(said(&pane, cx).as_deref(), Some("Asking the language server…"));
    // One that isn't sent yet has nothing to be taken back.
    until("asked", cx, |_| bench.told("textDocument/definition") == 1);
    cx.simulate_keystrokes("right");
    assert_eq!(said(&pane, cx), None);
    until("taken back", cx, |_| bench.told("$/cancelRequest") == 1);
}

#[gpui::test]
fn the_symbols_of_the_file(cx: &mut TestAppContext) {
    let symbol = |name: &str, kind: u8, line: u32| {
        let whole = place("", line, 0, 9)["range"].clone();
        let name_range = place("", line, 5, 8)["range"].clone();
        json!({"name": name, "kind": kind, "range": whole, "selectionRange": name_range})
    };
    let symbols = json!([symbol("Two", 23, 1), symbol("lateOne", 12, 2), symbol("One", 12, 0)]);
    let bench = Bench::answering(|_| json!({"textDocument/documentSymbol": symbols}));
    let text = "func One\ntype Two\nfunc lateOne\n";
    let (pane, cx) = bench.open("a.go", text, bench.options(), cx);
    cx.simulate_keystrokes(SYMBOLS);
    let (one, two) = ("fn|One|function · line 1", "T|Two|struct · line 2");
    let late = "fn|lateOne|function · line 3";
    until("symbols", cx, |cx| rows(&pane, cx).is_some_and(|rows| rows == [two, late, one]));
    cx.simulate_input("one");
    assert_eq!(rows(&pane, cx).unwrap(), [one, late]);
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "func «One»\ntype Two\nfunc lateOne\n");
    // What is typed before they are here is looked for in them, and in
    // nobody's text.
    cx.simulate_keystrokes(SYMBOLS);
    cx.simulate_input("two");
    until("symbols", cx, |cx| rows(&pane, cx).is_some_and(|rows| rows == [two]));
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "func One\ntype «Two»\nfunc lateOne\n");
}

const SYMBOLS: &str = if cfg!(target_os = "macos") { "cmd-shift-o" } else { "ctrl-shift-o" };

/// Where no server says it, the grammar does.
#[gpui::test]
fn the_symbols_without_a_server(cx: &mut TestAppContext) {
    let options = Options { language: Language::named("go"), ..Options::default() };
    let (pane, cx) = of_text(DEFINED, options, cx);
    defined_here(&pane, cx);
    // One whose grammar knows no definitions.
    let options = Options { language: Language::named("json"), ..Options::default() };
    let (pane, cx) = of_text("{}\n", options, cx);
    cx.simulate_keystrokes(SYMBOLS);
    assert_eq!(said(&pane, cx).as_deref(), Some("No language server is there for this file"));
    assert!(rows(&pane, cx).is_none());
}

/// And where one has no answer.
#[gpui::test]
fn the_symbols_beside_a_server(cx: &mut TestAppContext) {
    let bench = Bench::answering(|_| json!({"textDocument/documentSymbol": []}));
    let (pane, cx) = bench.open("a.go", DEFINED, bench.options(), cx);
    defined_here(&pane, cx);
}

const DEFINED: &str = "// One.\nfunc One() {\n}\n\ntype Two int\n\nfunc (t Two) one() {\n}\n";

fn defined_here(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    let (one, two) = ("fn|One|function · line 2", "T|Two|type · line 5");
    let method = "fn|one|method · line 7";
    cx.simulate_keystrokes(SYMBOLS);
    until("symbols", cx, |cx| rows(pane, cx).is_some_and(|rows| rows == [one, two, method]));
    cx.simulate_input("two");
    assert_eq!(rows(pane, cx).unwrap(), [two]);
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(pane, cx), DEFINED.replace("type Two", "type «Two»"));
}

/// Where the file is, and what the caret is in.
fn breadcrumb(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> String {
    cx.run_until_parked();
    pane.read_with(cx, |pane, _| pane.breadcrumb_words().0.replace("  ›  ", "/"))
}

#[gpui::test]
fn what_the_caret_is_in(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let text = "import a\n\ntype T int\n\nfunc One() {\n\tif a {\n\t}\n}\n";
    let options = Options { breadcrumb: true, servers: None, ..Options::default() };
    let (pane, cx) = bench.open_only("src/a.go", text, options, cx);
    until("it is read", cx, |cx| !pane.read_with(cx, |pane, _| pane.is_reading()));
    assert_eq!(breadcrumb(&pane, cx), "repo/src/a.go");
    let within = text.find("if a").unwrap();
    select(&pane, &[within..within], cx);
    wait(500, cx);
    until("it is known", cx, |cx| breadcrumb(&pane, cx) == "repo/src/a.go/One");
    // Not before the caret rests.
    let of_type = text.find("T int").unwrap();
    select(&pane, &[of_type..of_type], cx);
    assert_eq!(breadcrumb(&pane, cx), "repo/src/a.go/One");
    wait(60, cx);
    assert_eq!(breadcrumb(&pane, cx), "repo/src/a.go/T");
    select(&pane, &[0..0], cx);
    wait(60, cx);
    assert_eq!(breadcrumb(&pane, cx), "repo/src/a.go");
    // What was typed since moves them; and a new name is known when it rests.
    cx.simulate_input("// More.\n");
    let within = pane.read_with(cx, |pane, _| pane.text().to_string().find("T int").unwrap());
    select(&pane, &[within..within], cx);
    wait(60, cx);
    assert_eq!(breadcrumb(&pane, cx), "repo/src/a.go/T");
    cx.simulate_input("New");
    wait(60, cx);
    assert_eq!(breadcrumb(&pane, cx), "repo/src/a.go/T");
    wait(500, cx);
    until("the new name", cx, |cx| breadcrumb(&pane, cx) == "repo/src/a.go/NewT");
    // It leads to all there is, and the text has the keyboard afterwards.
    let name = pane.read_with(cx, |pane, cx| pane.view.read(cx).input_bounds().origin);
    cx.simulate_click(name + point(px(30.), px(-10.)), Modifiers::none());
    until("the symbols", cx, |cx| rows(&pane, cx).is_some_and(|rows| rows.len() == 2));
    cx.simulate_keystrokes("escape");
    cx.simulate_input("x");
    assert!(shown(&pane, cx).contains("Newx|T"), "{}", shown(&pane, cx));
}

/// The server knows better than the grammar, once it runs.
#[gpui::test]
fn what_the_caret_is_in_by_a_server(cx: &mut TestAppContext) {
    let whole = place("", 0, 0, 9)["range"].clone();
    let one = json!({"name": "One\n of it", "kind": 12, "range": whole, "selectionRange": whole});
    let bench = Bench::answering(|_| json!({"textDocument/documentSymbol": [one]}));
    let options = Options { breadcrumb: true, ..bench.options() };
    let deep = "a/b/c/d/e/f/g.go";
    let (pane, cx) = bench.open(deep, "func Two() {}\n", options, cx);
    cx.run_until_parked();
    wait(500, cx);
    until("it is known", cx, |cx| breadcrumb(&pane, cx) == "repo/…/d/e/f/g.go/One of it");
    // One without a file, and one that doesn't want it, have none.
    for options in [Options::default(), Options { breadcrumb: true, ..Options::default() }] {
        let (pane, cx) = of_text("one\n", options, cx);
        assert!(!pane.read_with(cx, |pane, _| pane.has_breadcrumb()));
    }
}
