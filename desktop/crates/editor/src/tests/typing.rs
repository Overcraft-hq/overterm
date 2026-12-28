//! Keys, what is typed and what is composed.

use gpui::{ClipboardItem, TestAppContext};
use overterm_syntax::Language;

use super::{of_text, select, shown};
use crate::{CopyLinesDown, EditorEvent, Options, Shape};

#[gpui::test]
fn typed_indented_and_undone(cx: &mut TestAppContext) {
    let options = Options { language: Language::named("rust"), ..Options::default() };
    let (pane, cx) = of_text("fn a() ", options, cx);
    select(&pane, &[7..7], cx);
    cx.simulate_input("{");
    assert_eq!(shown(&pane, cx), "fn a() {|}");
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "fn a() {\n    |\n}");
    cx.simulate_input("bcd");
    cx.simulate_keystrokes("backspace");
    assert_eq!(shown(&pane, cx), "fn a() {\n    bc|\n}");
    let undo = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
    cx.simulate_keystrokes(undo);
    assert_eq!(shown(&pane, cx), "fn a() {\n    bcd|\n}");
    cx.simulate_keystrokes(undo);
    assert_eq!(shown(&pane, cx), "fn a() {\n    |\n}");
    let redo = if cfg!(target_os = "macos") { "cmd-shift-z" } else { "ctrl-y" };
    cx.simulate_keystrokes(redo);
    assert_eq!(shown(&pane, cx), "fn a() {\n    bcd|\n}");
}

#[gpui::test]
fn the_commands_have_their_keys(cx: &mut TestAppContext) {
    let options = Options { language: Language::named("rust"), ..Options::default() };
    let (pane, cx) = of_text("one\ntwo\nthree\n", options, cx);
    let key = |mac: &'static str, other: &'static str| {
        if cfg!(target_os = "macos") { mac } else { other }
    };
    let steps = [
        (key("cmd-/", "ctrl-/"), "// |one\ntwo\nthree\n"),
        ("alt-down", "two\n// |one\nthree\n"),
        // On Linux that key is another command's, and this one has none.
        ("shift-alt-down", "two\n// one\n// |one\nthree\n"),
        (key("cmd-shift-k", "ctrl-shift-k"), "two\n// one\nthr|ee\n"),
        (key("cmd-enter", "ctrl-enter"), "two\n// one\nthree\n|\n"),
        ("tab", "two\n// one\nthree\n    |\n"),
        ("shift-tab", "two\n// one\nthree\n|\n"),
        ("alt-up", "two\n// one\n|\nthree\n"),
        (key("cmd-shift-enter", "ctrl-shift-enter"), "two\n// one\n|\n\nthree\n"),
    ];
    for (keys, after) in steps {
        if keys == "shift-alt-down" && cfg!(target_os = "linux") {
            cx.dispatch_action(CopyLinesDown);
        } else {
            cx.simulate_keystrokes(keys);
        }
        assert_eq!(shown(&pane, cx), after, "after {keys}");
    }
}

#[gpui::test]
fn many_carets_type_together(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("ab x\nab y\nab z\n", Options::default(), cx);
    let next = if cfg!(target_os = "macos") { "cmd-d" } else { "ctrl-d" };
    cx.simulate_keystrokes(&format!("{next} {next} {next}"));
    assert_eq!(shown(&pane, cx), "«ab» x\n«ab» y\n«ab» z\n");
    cx.simulate_input("şu");
    assert_eq!(shown(&pane, cx), "şu| x\nşu| y\nşu| z\n");
    cx.write_to_clipboard(ClipboardItem::new_string("1\n2\n3".into()));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
    assert_eq!(shown(&pane, cx), "şu1| x\nşu2| y\nşu3| z\n");
    cx.simulate_keystrokes("escape");
    assert_eq!(shown(&pane, cx).matches('|').count(), 1);
}

#[gpui::test]
fn what_is_composed_is_marked_and_one_step(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("a b\n", Options::default(), cx);
    select(&pane, &[1..1], cx);
    let compose = |text: &str, cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            let end = text.encode_utf16().count();
            pane.update(cx, |pane, cx| {
                pane.compose(None, text, Some(end..end), window, cx);
            });
        });
        cx.run_until_parked();
    };
    let commit = |text: &str, cx: &mut gpui::VisualTestContext| {
        cx.update(|window, cx| {
            pane.update(cx, |pane, cx| pane.type_text(None, text, window, cx));
        });
        cx.run_until_parked();
    };
    for text in ["k", "か", "かn", "かん"] {
        compose(text, cx);
    }
    assert_eq!(shown(&pane, cx), "aかん| b\n");
    assert!(pane.read_with(cx, |pane, cx| pane.view.read(cx).is_composing()));
    commit("漢", cx);
    assert_eq!(shown(&pane, cx), "a漢| b\n");
    assert!(pane.read_with(cx, |pane, cx| !pane.view.read(cx).is_composing()));
    let undo = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
    cx.simulate_keystrokes(undo);
    assert_eq!(shown(&pane, cx), "a| b\n");
    // Given up: nothing happened.
    compose("k", cx);
    compose("", cx);
    assert!(pane.read_with(cx, |pane, _| !pane.document.buffer().can_undo()));
    // At two carets: it is composed at one and goes to both.
    select(&pane, &[3..3, 1..1], cx);
    compose("ka", cx);
    assert_eq!(shown(&pane, cx), "a bka|\n");
    commit("か", cx);
    assert_eq!(shown(&pane, cx), "aか| bか|\n");
    cx.simulate_keystrokes(undo);
    assert_eq!(shown(&pane, cx), "a| b|\n");
}

#[gpui::test]
fn a_line_is_a_line(cx: &mut TestAppContext) {
    let options = Options { shape: Shape::Line, ..Options::default() };
    let (pane, cx) = of_text("", options, cx);
    let entered = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = entered.clone();
    let _told = cx.update(|_, cx| {
        cx.subscribe(&pane, move |_, event, _| {
            if matches!(event, EditorEvent::Entered { .. }) {
                count.set(count.get() + 1);
            }
        })
    });
    cx.simulate_input("a(");
    cx.simulate_keystrokes("enter");
    cx.write_to_clipboard(ClipboardItem::new_string("b\r\nc\n".into()));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
    assert_eq!(shown(&pane, cx), "a(b c |");
    assert_eq!(entered.get(), 1);
}

#[gpui::test]
fn read_only_can_be_read(cx: &mut TestAppContext) {
    let options = Options { read_only: true, ..Options::default() };
    let (pane, cx) = of_text("a b\n", options, cx);
    cx.simulate_input("x");
    cx.simulate_keystrokes("enter backspace delete tab shift-right");
    assert_eq!(shown(&pane, cx), "«a» b\n");
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-c" } else { "ctrl-c" });
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()), Some("a".into()));
}

#[gpui::test]
fn what_is_pasted_ends_its_lines_as_the_text_does(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("a\r\nb\r\n", Options::default(), cx);
    cx.write_to_clipboard(ClipboardItem::new_string("1\n2\r3\r\n".into()));
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" });
    assert_eq!(shown(&pane, cx), "1\r\n2\r\n3\r\n|a\r\nb\r\n");
}

#[gpui::test]
fn carets_put_below_others(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("ab\n\n😀c\n", Options::default(), cx);
    select(&pane, &[2..2], cx);
    let below = crate::Command::all().iter().find(|one| one.id == "editor.addCaretBelow").unwrap();
    for _ in 0..2 {
        cx.update(|window, cx| window.dispatch_action(below.action(), cx));
        cx.run_until_parked();
    }
    cx.simulate_input("x");
    assert_eq!(shown(&pane, cx), "abx|\nx|\n😀x|c\n");
}
