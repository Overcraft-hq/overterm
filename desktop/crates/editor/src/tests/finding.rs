//! The find bar and what it marks.

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext};

use super::{of_text, select, shown};
use crate::{EditorPane, Options};

fn find(pane: &Entity<EditorPane>, text: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" });
    cx.simulate_input(text);
    settle(cx);
    pane.read_with(cx, |pane, _| assert!(pane.search.is_some()));
}

/// Past the wait after an edit.
pub(super) fn settle(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
}

pub(super) fn count(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, _| pane.search.as_ref().map(|search| search.count()).unwrap())
}

#[gpui::test]
fn from_one_match_to_the_next(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("ab x Ab y ab\n", Options::default(), cx);
    select(&pane, &[3..3], cx);
    find(&pane, "ab", cx);
    assert_eq!((count(&pane, cx), shown(&pane, cx)), ("2/3".into(), "ab x «Ab» y ab\n".into()));
    cx.simulate_keystrokes("enter");
    assert_eq!((count(&pane, cx), shown(&pane, cx)), ("3/3".into(), "ab x Ab y «ab»\n".into()));
    cx.simulate_keystrokes("enter");
    assert_eq!(count(&pane, cx), "1/3");
    cx.simulate_keystrokes("shift-enter shift-f3");
    assert_eq!(count(&pane, cx), "2/3");
    // The next key asks another thing, from where the looking began.
    cx.simulate_input(" y");
    settle(cx);
    assert_eq!((count(&pane, cx), shown(&pane, cx)), ("1/1".into(), "ab x «Ab y» ab\n".into()));
    cx.simulate_input("z");
    settle(cx);
    assert_eq!(count(&pane, cx), "No results");
    // Closed, the keyboard is the text's again.
    cx.simulate_keystrokes("escape");
    pane.read_with(cx, |pane, _| assert!(pane.search.is_none()));
    cx.simulate_input("q");
    assert_eq!(shown(&pane, cx), "ab x q| ab\n");
}

#[gpui::test]
fn the_matches_go_with_the_text(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("ab x ab\n", Options::default(), cx);
    find(&pane, "ab", cx);
    cx.update(|window, cx| window.focus(&pane.focus_handle(cx), cx));
    select(&pane, &[2..2], cx);
    cx.simulate_input("c");
    pane.read_with(cx, |pane, _| {
        let search = pane.search.as_ref().unwrap();
        assert_eq!(search.places(), [0..2, 6..8]);
    });
    settle(cx);
    assert_eq!(shown(&pane, cx), "abc| x ab\n");
    select(&pane, &[1..1], cx);
    cx.simulate_input("-");
    settle(cx);
    assert_eq!(count(&pane, cx), "–/1");
    assert_eq!(shown(&pane, cx), "a-|bc x ab\n");
}

#[gpui::test]
fn patterns_and_case(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("a1 A2\n", Options::default(), cx);
    find(&pane, "a.", cx);
    assert_eq!(count(&pane, cx), "No results");
    let toggle = |option: fn(&mut overterm_text::Query) -> &mut bool,
                  cx: &mut VisualTestContext| {
        pane.update(cx, |pane, cx| pane.toggle(option, cx));
        settle(cx);
    };
    toggle(|query| &mut query.regex, cx);
    assert_eq!(count(&pane, cx), "1/2");
    toggle(|query| &mut query.match_case, cx);
    assert_eq!(count(&pane, cx), "1/1");
    cx.simulate_input("(");
    settle(cx);
    assert_eq!(count(&pane, cx), "Not a pattern");
}

#[gpui::test]
fn what_is_selected_is_looked_for(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("one two one\n", Options::default(), cx);
    select(&pane, &[8..11], cx);
    find(&pane, "", cx);
    assert_eq!((count(&pane, cx), shown(&pane, cx)), ("2/2".into(), "one two «one»\n".into()));
}
