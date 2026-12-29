//! The find bar and what it marks.

use gpui::{Entity, Focusable as _, TestAppContext, VisualTestContext};

use super::{of_text, select, shown};
use crate::{EditorPane, Options};

pub(super) fn find(pane: &Entity<EditorPane>, text: &str, cx: &mut VisualTestContext) {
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

/// The bar's lower edge from the text's upper one, and where the active
/// selection is; whether the one is over the other.
fn is_hidden(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> bool {
    cx.run_until_parked();
    pane.read_with(cx, |pane, cx| {
        let place = pane.selections(cx).swap_remove(0);
        let view = pane.view.read(cx);
        let place = view.range_to_bounds(&place).expect("on the screen");
        assert!(place.intersects(&view.input_bounds()), "{place:?}");
        pane.under_bar(cx).is_some()
    })
}

/// Where the text begins on the screen, in pixels.
fn top(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> f32 {
    cx.run_until_parked();
    pane.read_with(cx, |pane, cx| {
        let view = pane.view.read(cx);
        f32::from(view.range_to_bounds(&(0..0)).unwrap().top() - view.input_bounds().top())
    })
}

#[gpui::test]
fn no_match_is_under_the_bar(cx: &mut TestAppContext) {
    // Each ends where the bar is.
    let line = format!("{}needle\n", ".".repeat(190));
    let (pane, cx) = of_text(&line.repeat(100), Options::default(), cx);
    let before = top(&pane, cx);
    find(&pane, "", cx);
    assert_eq!(top(&pane, cx), before, "it is still where it was");
    cx.simulate_input("needle");
    settle(cx);
    assert_eq!(count(&pane, cx), "1/100");
    assert!(!is_hidden(&pane, cx));
    assert!(top(&pane, cx) > before + 20.);
    // The second row is over the next lines.
    cx.simulate_keystrokes(if cfg!(target_os = "macos") { "alt-cmd-shift-f" } else { "ctrl-h" });
    assert!(!is_hidden(&pane, cx));
    // Upward each comes in at the top.
    cx.simulate_keystrokes("shift-f3");
    assert_eq!(count(&pane, cx), "100/100");
    for _ in 0..99 {
        cx.simulate_keystrokes("shift-f3");
        assert!(!is_hidden(&pane, cx), "{}", count(&pane, cx));
    }
    assert_eq!(count(&pane, cx), "1/100");
    // Closed, the first line is the first row again.
    cx.simulate_keystrokes("escape");
    assert_eq!(top(&pane, cx), before);
}

/// The view wraps the lines again while there is nothing at the screen's top.
#[gpui::test]
fn no_match_is_under_the_bar_in_another_window(cx: &mut TestAppContext) {
    let line = format!("needle {}needle\n", ".".repeat(183));
    let (pane, cx) = of_text(&line.repeat(5_000), Options::default(), cx);
    select(&pane, &[1..1], cx);
    find(&pane, "needle", cx);
    assert_eq!(count(&pane, cx), "2/10000");
    assert!(!is_hidden(&pane, cx));
    for width in [1000., 700., 1920., 1200.] {
        cx.simulate_resize(gpui::size(gpui::px(width), gpui::px(800.)));
        super::aiming::settle(&pane, cx);
        assert!(!is_hidden(&pane, cx), "{width}");
        let top = top(&pane, cx);
        assert!((0. ..200.).contains(&top), "{width}: {top}");
    }
}

#[gpui::test]
fn what_is_seen_stays_when_the_bar_comes_and_goes(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(&"needle\n".repeat(500), Options::default(), cx);
    // The last one is at the end of all there is to scroll to.
    for line in [100, 200, 499] {
        select(&pane, &[line * 7..line * 7], cx);
        settle(cx);
        let place = |cx: &mut VisualTestContext| {
            cx.run_until_parked();
            pane.read_with(cx, |pane, cx| {
                let place = line * 7..line * 7 + 1;
                pane.view.read(cx).range_to_bounds(&place).unwrap().top()
            })
        };
        let before = place(cx);
        find(&pane, "", cx);
        settle(cx);
        assert_eq!(place(cx), before, "{line}");
        cx.simulate_keystrokes("escape");
        assert_eq!(place(cx), before, "{line}");
    }
}
