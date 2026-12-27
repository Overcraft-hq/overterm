//! The find bar's second row, and looking in a part of the text only.

use gpui::{Entity, TestAppContext, VisualTestContext};
use overterm_text::{Query, Selection};

use super::finding::{count, settle};
use super::{of_text, select, shown, take_all_back};
use crate::{EditorPane, Options, keys};

const IS_MAC: bool = cfg!(target_os = "macos");
const FIND: &str = if IS_MAC { "cmd-f" } else { "ctrl-f" };
const REPLACE: &str = if IS_MAC { "cmd-shift-alt-f" } else { "ctrl-h" };
const ALL: &str = if IS_MAC { "cmd-alt-enter" } else { "ctrl-alt-enter" };
const UNDO: &str = if IS_MAC { "cmd-z" } else { "ctrl-z" };

/// Opens both rows, with these in them; the keyboard is in the second.
fn replace(pane: &Entity<EditorPane>, what: &str, with: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(REPLACE);
    assert!(has_row(pane, cx));
    cx.simulate_input(what);
    cx.simulate_keystrokes("tab");
    cx.simulate_input(with);
    settle(cx);
}

fn has_row(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> bool {
    pane.read_with(cx, |pane, _| pane.search.as_ref().unwrap().replacing.is_some())
}

fn toggle(
    pane: &Entity<EditorPane>,
    option: fn(&mut Query) -> &mut bool,
    cx: &mut VisualTestContext,
) {
    pane.update(cx, |pane, cx| pane.toggle(option, cx));
    settle(cx);
}

fn is_pattern(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    toggle(pane, |query| &mut query.regex, cx);
}

fn toggle_scope(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    pane.update(cx, |pane, cx| pane.toggle_scope(cx));
    settle(cx);
}

fn said(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    pane.read_with(cx, |pane, _| pane.said.as_ref().map(ToString::to_string))
}

fn text(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> String {
    shown(pane, cx).replace(['|', '«', '»'], "")
}

#[gpui::test]
fn one_after_another(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("ab x Ab y ab\n", Options::default(), cx);
    replace(&pane, "ab", "abc", cx);
    assert_eq!((count(&pane, cx), shown(&pane, cx)), ("1/3".into(), "«ab» x Ab y ab\n".into()));
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "abc x «Ab» y ab\n");
    // Left as it is, and back again.
    cx.simulate_keystrokes("f3");
    assert_eq!(shown(&pane, cx), "abc x Ab y «ab»\n");
    cx.simulate_keystrokes("shift-enter");
    assert_eq!(shown(&pane, cx), "abc x «Ab» y ab\n");
    cx.simulate_keystrokes("enter");
    cx.simulate_keystrokes("enter");
    assert_eq!(text(&pane, cx), "abc x abc y abc\n");
    // Each is a step; the keyboard stayed where it was.
    cx.simulate_input("d");
    cx.simulate_keystrokes("shift-tab");
    settle(cx);
    assert_eq!(text(&pane, cx), "abc x abc y abc\n");
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(UNDO);
    assert_eq!(text(&pane, cx), "abc x abc y ab\n");
    cx.simulate_keystrokes(UNDO);
    assert_eq!(text(&pane, cx), "abc x Ab y ab\n");
}

/// The caret somewhere else: Return goes to the next one first.
#[gpui::test]
fn only_what_is_seen_is_replaced(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("ab ab ab\n", Options::default(), cx);
    replace(&pane, "ab", "x", cx);
    select(&pane, &[4..4], cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "ab ab «ab»\n");
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "«ab» ab x\n");
}

#[gpui::test]
fn all_of_them_are_one_step(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("ab x Ab y ab z\n", Options::default(), cx);
    replace(&pane, "ab", "şşş", cx);
    select(&pane, &[13..13], cx);
    cx.simulate_keystrokes(ALL);
    cx.run_until_parked();
    assert_eq!(shown(&pane, cx), "şşş x şşş y şşş |z\n");
    assert_eq!(said(&pane, cx).as_deref(), Some("Replaced 3 matches"));
    settle(cx);
    assert_eq!(count(&pane, cx), "No results");
    cx.simulate_keystrokes(ALL);
    cx.run_until_parked();
    assert_eq!(said(&pane, cx).as_deref(), Some("There is nothing to replace"));
    cx.simulate_keystrokes("escape");
    cx.simulate_keystrokes(UNDO);
    assert_eq!(shown(&pane, cx), "ab x Ab y ab |z\n");
    pane.read_with(cx, |pane, _| assert!(!pane.is_unsaved()));
}

#[gpui::test]
fn with_what_the_pattern_found(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("a=1\r\nbc=2\r\n", Options::default(), cx);
    replace(&pane, r"^(\w+)=(\d)$", r"$2:\n\t$1", cx);
    assert_eq!(count(&pane, cx), "No results");
    is_pattern(&pane, cx);
    // By itself it is what it is among the others.
    cx.simulate_keystrokes("enter");
    assert_eq!(shown(&pane, cx), "1:\r\n\ta\r\n«bc=2»\r\n");
    cx.simulate_keystrokes(ALL);
    cx.run_until_parked();
    assert_eq!(text(&pane, cx), "1:\r\n\ta\r\n2:\r\n\tbc\r\n");
    assert_eq!(said(&pane, cx).as_deref(), Some("Replaced 1 match"));
}

/// A pattern may find a place without a letter.
#[gpui::test]
fn at_the_start_of_each_line(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one\ntwo\n\nthree", Options::default(), cx);
    replace(&pane, "^", "- ", cx);
    is_pattern(&pane, cx);
    assert_eq!(count(&pane, cx), "1/4");
    for _ in 0..2 {
        cx.simulate_keystrokes("enter");
    }
    assert_eq!(shown(&pane, cx), "- one\n- two\n|\nthree");
    // Only gone through.
    cx.simulate_keystrokes("f3");
    assert_eq!(shown(&pane, cx), "- one\n- two\n\n|three");
    cx.simulate_keystrokes("shift-f3");
    assert_eq!(shown(&pane, cx), "- one\n- two\n|\nthree");
    for _ in 0..2 {
        cx.simulate_keystrokes("enter");
    }
    assert_eq!(text(&pane, cx), "- one\n- two\n- \n- three");
}

#[gpui::test]
fn in_what_was_selected(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("a\na\na a\na\n", Options::default(), cx);
    select(&pane, &[2..7], cx);
    replace(&pane, "a", "bb", cx);
    assert_eq!(count(&pane, cx), "2/5");
    // What is found is selected instead by now.
    toggle_scope(&pane, cx);
    assert_eq!((count(&pane, cx), shown(&pane, cx)), ("1/3".into(), "a\n«a»\na a\na\n".into()));
    // Round its end, not the text's.
    cx.simulate_keystrokes("shift-f3");
    assert_eq!(shown(&pane, cx), "a\na\na «a»\na\n");
    cx.simulate_keystrokes("f3");
    assert_eq!(shown(&pane, cx), "a\n«a»\na a\na\n");
    cx.simulate_keystrokes("enter");
    settle(cx);
    assert_eq!(count(&pane, cx), "1/2");
    cx.simulate_keystrokes(ALL);
    cx.run_until_parked();
    assert_eq!(text(&pane, cx), "a\nbb\nbb bb\na\n");
    // It went with the text: what was put in at its end is in it.
    let scope = pane.read_with(cx, |pane, _| pane.search.as_ref().unwrap().scope.clone());
    assert_eq!(scope, [2..10]);
    toggle_scope(&pane, cx);
    assert!(count(&pane, cx).ends_with("/2"));
}

fn scope(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Vec<Selection> {
    pane.read_with(cx, |pane, _| pane.search.as_ref().unwrap().scope.clone())
}

/// Several places at once, and nothing between them.
#[gpui::test]
fn in_all_that_was_selected(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("aa\na a\na\naaa\na\n", Options::default(), cx);
    // The last is the active one; one is only a caret.
    select(&pane, &[8..12, 0..1, 3..6, 7..7], cx);
    replace(&pane, "a", "b", cx);
    assert_eq!(count(&pane, cx), "6/9");
    toggle_scope(&pane, cx);
    assert_eq!(scope(&pane, cx), [0..1, 3..6, 8..12]);
    assert_eq!(
        (count(&pane, cx), shown(&pane, cx)),
        ("1/6".into(), "«a»a\na a\na\naaa\na\n".into())
    );
    // From one into the next, and round the first.
    cx.simulate_keystrokes("f3");
    assert_eq!(shown(&pane, cx), "aa\n«a» a\na\naaa\na\n");
    for _ in 0..2 {
        cx.simulate_keystrokes("shift-f3");
    }
    assert_eq!(shown(&pane, cx), "aa\na a\na\naa«a»\na\n");

    // All that is selected in them is what was found: that isn't looked in.
    pane.update(cx, |pane, cx| pane.select(&[0..1, 3..4, 5..6], cx));
    toggle_scope(&pane, cx);
    assert_eq!(count(&pane, cx), "8/9");
    toggle_scope(&pane, cx);
    assert_eq!(scope(&pane, cx), [0..1, 3..6, 8..12]);

    // In one step, and they go along with the text.
    cx.simulate_keystrokes(ALL);
    cx.run_until_parked();
    assert_eq!(text(&pane, cx), "ba\nb b\na\nbbb\na\n");
    assert_eq!(said(&pane, cx).as_deref(), Some("Replaced 6 matches"));
    select(&pane, &[0..0], cx);
    pane.update_in(cx, |pane, window, cx| pane.type_text(None, "a\na", window, cx));
    settle(cx);
    assert_eq!(scope(&pane, cx), [0..4, 6..9, 11..15]);
    assert!(count(&pane, cx).ends_with("/2"), "{}", count(&pane, cx));
    // With what was between two of them gone, they are one.
    pane.update(cx, |pane, cx| pane.select(&[4..6], cx));
    pane.update_in(cx, |pane, window, cx| pane.type_text(None, "", window, cx));
    settle(cx);
    assert_eq!(scope(&pane, cx), [0..7, 9..13]);
}

#[gpui::test]
fn nothing_selected_to_look_in(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("a\n", Options::default(), cx);
    replace(&pane, "a", "b", cx);
    toggle_scope(&pane, cx);
    assert_eq!(said(&pane, cx).as_deref(), Some("Select what to look in first"));
    pane.read_with(cx, |pane, _| assert!(pane.search.as_ref().unwrap().scope.is_empty()));
}

/// Before all are found something is typed: nothing is done to another text.
#[gpui::test]
fn not_in_a_text_that_was_edited(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("ab ab\n", Options::default(), cx);
    replace(&pane, "ab", "x", cx);
    select(&pane, &[0..0], cx);
    pane.update_in(cx, |pane, window, cx| {
        pane.replace_all(&keys::ReplaceAll, window, cx);
        pane.type_text(None, "ab ", window, cx);
    });
    cx.run_until_parked();
    assert_eq!(text(&pane, cx), "ab ab ab\n");
    let words = "The text was edited meanwhile: nothing was replaced";
    assert_eq!(said(&pane, cx).as_deref(), Some(words));
    // Nor when the bar was closed.
    pane.update_in(cx, |pane, window, cx| {
        pane.replace_all(&keys::ReplaceAll, window, cx);
        pane.close_find(window, cx);
    });
    cx.run_until_parked();
    assert_eq!(text(&pane, cx), "ab ab ab\n");
}

#[gpui::test]
fn what_was_looked_for_is_there_again(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one a1 two a2\n", Options::default(), cx);
    replace(&pane, "a.", "x", cx);
    is_pattern(&pane, cx);
    assert_eq!(shown(&pane, cx), "one «a1» two a2\n");
    // Asked for again on a pattern's match: that is no new query.
    cx.simulate_keystrokes(FIND);
    settle(cx);
    assert_eq!(count(&pane, cx), "1/2");
    cx.simulate_keystrokes("escape");
    select(&pane, &[0..0], cx);
    cx.simulate_keystrokes(REPLACE);
    settle(cx);
    // It goes nowhere until it is asked to.
    assert_eq!(shown(&pane, cx), "|one a1 two a2\n");
    assert!(count(&pane, cx).ends_with("/2"));
    cx.simulate_keystrokes(ALL);
    cx.run_until_parked();
    assert_eq!(text(&pane, cx), "one x two x\n");
}

#[gpui::test]
fn not_where_nothing_is_written(cx: &mut TestAppContext) {
    let options = Options { read_only: true, ..Options::default() };
    let (pane, cx) = of_text("ab\n", options, cx);
    cx.simulate_keystrokes(REPLACE);
    cx.simulate_input("ab");
    settle(cx);
    assert_eq!(count(&pane, cx), "1/1");
    cx.simulate_keystrokes(ALL);
    cx.simulate_keystrokes("tab");
    cx.run_until_parked();
    assert_eq!(shown(&pane, cx), "«ab»\n");
    assert!(!has_row(&pane, cx));
}

/// More than are made one by one, and more than the view takes at once.
#[gpui::test]
fn very_many(cx: &mut TestAppContext) {
    let line = "one two, one three\n";
    let before = line.repeat(20_000);
    let (pane, cx) = of_text(&before, Options::default(), cx);
    let fill = |cx: &mut VisualTestContext| {
        for _ in 0..10_000 {
            if pane.read_with(cx, |pane, _| pane.filling.is_none()) {
                return;
            }
            cx.executor().advance_clock(std::time::Duration::from_millis(1));
            cx.run_until_parked();
        }
        panic!("the view was never filled");
    };
    fill(cx);
    replace(&pane, r"one (\w)", "$1-şey", cx);
    is_pattern(&pane, cx);
    assert_eq!(count(&pane, cx), "1/40000");
    let caret = line.len() * 9 + "one t".len();
    select(&pane, &[caret..caret], cx);
    cx.simulate_keystrokes(ALL);
    cx.run_until_parked();
    fill(cx);
    assert_eq!(said(&pane, cx).as_deref(), Some("Replaced 40000 matches"));
    let line = "t-şeywo, t-şeyhree\n";
    assert!(pane.read_with(cx, |pane, _| *pane.text() == line.repeat(20_000).as_str()));
    // In its line still, after what is new there.
    let caret = line.len() * 9 + "t-şey".len();
    assert_eq!(pane.read_with(cx, |pane, cx| pane.selections(cx)), [caret..caret]);
    cx.simulate_keystrokes("escape");
    take_all_back(&pane, cx, |cx| cx.simulate_keystrokes(UNDO));
    fill(cx);
    assert!(pane.read_with(cx, |pane, _| *pane.text() == before.as_str()));
}

#[gpui::test]
fn the_arrow_opens_and_closes_the_row(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("ab\n", Options::default(), cx);
    cx.simulate_keystrokes(FIND);
    cx.simulate_input("ab");
    settle(cx);
    let press = |cx: &mut VisualTestContext| {
        pane.update_in(cx, |pane, window, cx| pane.toggle_replacing(window, cx));
        cx.run_until_parked();
    };
    press(cx);
    assert!(has_row(&pane, cx));
    cx.simulate_keystrokes("tab");
    cx.simulate_input("x");
    press(cx);
    assert!(!has_row(&pane, cx));
    // The keyboard is the first row's again.
    cx.simulate_input("b");
    settle(cx);
    assert_eq!((count(&pane, cx), shown(&pane, cx)), ("1/1".into(), "a«b»\n".into()));
    // What was to go there is still in it.
    press(cx);
    cx.simulate_keystrokes("tab");
    cx.simulate_keystrokes("enter");
    assert_eq!(text(&pane, cx), "ax\n");
}
