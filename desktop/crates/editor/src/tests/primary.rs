//! What is selected, for the middle button. The system that keeps it is a
//! test's own here: only on a Linux with a screen can the rest be seen.

use std::time::Duration;

use gpui::{Entity, Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};

use super::changes::{dispatch, said};
use super::marks::UNDO;
use super::{of_text, select, shown};
use crate::primary::system;
use crate::{EditorPane, Options, VimMemory};

/// What the button would paste.
fn kept(cx: &mut VisualTestContext) -> Option<String> {
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    cx.update(|_, cx| system::read(cx))
}

fn keep(text: &str, cx: &mut VisualTestContext) {
    cx.update(|_, cx| system::write(text.to_owned(), cx));
}

/// Pressed right before the letter at `at`.
fn press_at(pane: &Entity<EditorPane>, at: usize, cx: &mut VisualTestContext) {
    let place = pane.read_with(cx, |pane, cx| pane.line_at(at, cx)).unwrap();
    let place = point(place.left() + px(0.5), place.center().y);
    cx.simulate_mouse_down(place, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_up(place, MouseButton::Middle, Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn what_is_selected_is_kept(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one two\nthree one\n", Options::default(), cx);
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("copied".into()));
    assert_eq!(kept(cx), None);
    cx.simulate_keystrokes("shift-right shift-right");
    // Not at each step.
    assert_eq!(cx.update(|_, cx| system::read(cx)), None);
    assert_eq!(kept(cx).as_deref(), Some("on"));
    // To select nothing takes nothing away.
    cx.simulate_keystrokes("right");
    assert_eq!(kept(cx).as_deref(), Some("on"));
    dispatch("editor.selectNext", cx);
    dispatch("editor.selectNext", cx);
    assert_eq!(shown(&pane, cx), "«one» two\nthree «one»\n");
    assert_eq!(kept(cx).as_deref(), Some("one\none"));
    // More than anybody would paste.
    pane.update_in(cx, |pane, window, cx| pane.set_text("a".repeat(2 << 20), window, cx));
    cx.dispatch_action(gpui_base::input::SelectAll);
    assert_eq!(kept(cx).as_deref(), Some("one\none"));
    let copied = cx.read_from_clipboard().and_then(|item| item.text());
    assert_eq!(copied.as_deref(), Some("copied"));
}

/// A match is selected to be seen, and so is a definition.
#[gpui::test]
fn what_is_only_shown_is_not(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one two\nthree\n", Options::default(), cx);
    keep("elsewhere", cx);
    dispatch("edit.find", cx);
    cx.simulate_input("two");
    super::finding::settle(cx);
    assert_eq!(shown(&pane, cx), "one «two»\nthree\n");
    assert_eq!(kept(cx).as_deref(), Some("elsewhere"));
    cx.simulate_keystrokes("escape");
    pane.update(cx, |pane, cx| pane.go_when_read(|_| vec![8..13], cx));
    cx.run_until_parked();
    assert_eq!(kept(cx).as_deref(), Some("elsewhere"));
    // The same by the person's own hand is theirs.
    cx.simulate_keystrokes("shift-left shift-right");
    assert_eq!(kept(cx).as_deref(), Some("three"));
}

#[gpui::test]
fn it_is_pasted_where_the_pointer_is(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one two\r\nthree\r\n", Options::default(), cx);
    keep("a\nb", cx);
    // What is selected here isn't in its way, nor its place.
    select(&pane, &[0..3], cx);
    press_at(&pane, 9, cx);
    assert_eq!(shown(&pane, cx), "one two\r\na\r\nb|three\r\n");
    // And typed on from there.
    cx.simulate_input("c");
    assert_eq!(shown(&pane, cx), "one two\r\na\r\nbc|three\r\n");
    cx.simulate_keystrokes(UNDO);
    cx.simulate_keystrokes(UNDO);
    let text = shown(&pane, cx).replace(['|', '«', '»'], "");
    assert_eq!(text, "one two\r\nthree\r\n");
    assert_eq!(kept(cx).as_deref(), Some("a\nb"));
}

#[gpui::test]
fn in_vim_it_is_pasted_there_too(cx: &mut TestAppContext) {
    let options = || Options { vim: Some(VimMemory::default()), ..Options::default() };
    let (pane, cx) = of_text("one two\nthree\n", options(), cx);
    cx.simulate_input("ve");
    assert_eq!(kept(cx).as_deref(), Some("one"));
    press_at(&pane, 8, cx);
    assert_eq!(super::changes::text(&pane, cx), "one two\nonethree\n");
    // It is in normal mode, for a press ends the other.
    cx.simulate_input("x");
    assert_eq!(super::changes::text(&pane, cx), "one two\nonehree\n");
}

#[gpui::test]
fn not_where_it_isnt_wanted(cx: &mut TestAppContext) {
    let options = Options { read_only: true, ..Options::default() };
    let (pane, cx) = of_text("one\n", options, cx);
    keep("a", cx);
    press_at(&pane, 0, cx);
    assert_eq!((shown(&pane, cx), said(&pane, cx)), ("|one\n".into(), None));
    // It can be selected there as anywhere.
    cx.simulate_keystrokes("shift-right shift-right shift-right");
    assert_eq!(kept(cx).as_deref(), Some("one"));

    let options = Options { shares_selection: false, ..Options::default() };
    let (pane, cx) = of_text("one\n", options, cx);
    keep("a", cx);
    press_at(&pane, 0, cx);
    cx.simulate_keystrokes("shift-right");
    assert_eq!((shown(&pane, cx), kept(cx).as_deref()), ("«o»ne\n".into(), Some("a")));
}

/// Beside the text there is nothing to paste it into.
#[gpui::test]
fn not_beside_the_text(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one\ntwo\n", Options::default(), cx);
    keep("a", cx);
    let numbers = super::folding::beside(&pane, 1, gpui_base::input::GutterColumn::LineNumbers, cx);
    cx.simulate_mouse_down(numbers, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_up(numbers, MouseButton::Middle, Modifiers::none());
    assert_eq!(shown(&pane, cx), "|one\ntwo\n");
}
