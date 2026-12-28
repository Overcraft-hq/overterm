//! A file opened again where it was left.

use std::path::Path;

use gpui::{
    AppContext as _, Entity, Focusable as _, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point, px, size,
};

use super::aiming::settle;
use super::changes::dispatch;
use super::disk::Files;
use super::{Shown, closes_after, of_file, select};
use crate::{EditorPane, Look, Options, Whereabouts, Wraps};

/// The first line on the screen and the last, from 1.
fn seen(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> (usize, usize) {
    settle(pane, cx);
    pane.read_with(cx, |pane, cx| {
        let rows = pane.view.read(cx).visible_row_range().unwrap();
        (rows.start + 1, rows.end + 1)
    })
}

fn place(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Whereabouts {
    pane.read_with(cx, |pane, cx| pane.place(cx)).unwrap()
}

fn scroll(lines: f32, cx: &mut VisualTestContext) {
    cx.simulate_event(ScrollEvent {
        position: point(px(200.), px(200.)),
        delta: ScrollDelta::Lines(point(0., lines)),
        ..Default::default()
    });
}

/// Opened again, in a window of another size, by one who said where it was before
/// it was read.
fn again<'a>(
    path: &Path,
    files: &Files,
    was: Whereabouts,
    options: Options,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
    // Reading a file is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    closes_after(cx);
    cx.update(crate::init);
    let cx = cx.add_empty_window();
    // As a window is that comes back: with its size before anything is in it.
    cx.simulate_resize(size(px(500.), px(300.)));
    let pane = cx.update(|window, cx| {
        let pane = cx.new(|cx| {
            let look = Look::default();
            let mut pane =
                EditorPane::open(path.to_owned(), &files.platform, options, look, window, cx);
            pane.go_back_to(was, cx);
            // Until then it is where it is to be: the app may be quit just now.
            assert_eq!(pane.place(cx), Some(was));
            pane
        });
        let shown = pane.clone();
        window.replace_root(cx, |_, _| Shown(shown));
        window.focus(&pane.focus_handle(cx), cx);
        pane
    });
    cx.run_until_parked();
    (pane, cx)
}

#[gpui::test]
fn where_it_was_left(cx: &mut TestAppContext) {
    let files = Files::new();
    let text: String = (1..=600).map(|at| format!("line {at} ş\n")).collect();
    let path = files.write("a.rs", &text);
    let (pane, first) = of_file(&path, &files.platform, cx);
    assert_eq!(place(&pane, first), Whereabouts { from: [1, 1], to: [1, 1], top: 1 });
    let at = text.find("line 300").unwrap();
    select(&pane, &[at + 5..at + 8], first);
    settle(&pane, first);
    let there = place(&pane, first);
    assert_eq!((there.from, there.to), ([300, 6], [300, 9]));
    // A row that is half gone may be the first that is seen.
    let is_first = |top: usize, (seen, _): (usize, usize)| top == seen || top == seen + 1;
    assert!(is_first(there.top, seen(&pane, first)), "{there:?}");
    // The caret isn't on the screen: it is left where it is, and so is that.
    scroll(-150., first);
    let away = place(&pane, first);
    assert_eq!(away.to, there.to);
    assert!(away.top > 350 && is_first(away.top, seen(&pane, first)), "{away:?}");
    for was in [there, away] {
        let (pane, second) = again(&path, &files, was, Options::default(), cx);
        assert_eq!(seen(&pane, second).0, was.top);
        assert_eq!(place(&pane, second), was);
        assert_eq!(pane.read_with(second, |it, cx| it.selections(cx)), [at + 5..at + 8]);
        // And goes on from there: with a key it is where the caret is.
        dispatch("editor.right", second);
        let (first, last) = seen(&pane, second);
        assert!(first <= 300 && 300 <= last, "{first} to {last}");
    }
    // The other way round, the caret first.
    let was = Whereabouts { from: [12, 7], to: [10, 1], top: 5 };
    let (pane, third) = again(&path, &files, was, Options::default(), cx);
    settle(&pane, third);
    assert_eq!(place(&pane, third), was);
    // One goes elsewhere meanwhile: that is where one is.
    third.simulate_keystrokes("shift-down");
    settle(&pane, third);
    assert_eq!(place(&pane, third), Whereabouts { to: [11, 1], ..was });
}

/// Long lines have rows of their own, others in a window of another width.
#[gpui::test]
fn in_lines_that_are_broken(cx: &mut TestAppContext) {
    let files = Files::new();
    let text: String = (1..=400).map(|at| format!("{at} {}\n", "word ".repeat(60))).collect();
    let path = files.write("a.md", &text);
    let was = Whereabouts { from: [203, 5], to: [203, 5], top: 201 };
    let options = Options { wraps: Wraps::Always, ..Options::default() };
    let (pane, cx) = again(&path, &files, was, options, cx);
    settle(&pane, cx);
    assert_eq!(place(&pane, cx), was);
    cx.simulate_resize(size(px(900.), px(700.)));
    settle(&pane, cx);
    assert_eq!(place(&pane, cx).top, 201);
}

/// The view has it a piece at a time.
#[gpui::test]
fn far_down_in_a_long_text(cx: &mut TestAppContext) {
    let files = Files::new();
    let text: String = (1..=60_000).map(|at| format!("line {at}\n")).collect();
    let path = files.write("a.txt", &text);
    let was = Whereabouts { from: [55_000, 3], to: [55_000, 3], top: 54_990 };
    let (pane, cx) = again(&path, &files, was, Options::default(), cx);
    // Also while that is on its way.
    assert_eq!(place(&pane, cx), was);
    settle(&pane, cx);
    assert_eq!(place(&pane, cx), was);
}

/// Somebody wrote another text there meanwhile, or none.
#[gpui::test]
fn in_a_text_that_is_another(cx: &mut TestAppContext) {
    let files = Files::new();
    let was = Whereabouts { from: [80, 40], to: [90, 2], top: 70 };
    for (text, is) in [
        ("one\ntwo\nthree", Whereabouts { from: [3, 6], to: [3, 2], top: 1 }),
        ("", Whereabouts { from: [1, 1], to: [1, 1], top: 1 }),
    ] {
        let path = files.write("a.txt", text);
        let (pane, cx) = again(&path, &files, was, Options::default(), cx);
        settle(&pane, cx);
        assert_eq!(place(&pane, cx), is, "{text:?}");
    }
    // A file from another program may say nonsense.
    let path = files.write("a.txt", "one\n");
    let none = Whereabouts { from: [0, 0], to: [usize::MAX, usize::MAX], top: 0 };
    let (pane, cx) = again(&path, &files, none, Options::default(), cx);
    settle(&pane, cx);
    assert_eq!(place(&pane, cx), Whereabouts { from: [1, 1], to: [2, 1], top: 1 });
}

/// The file isn't there now: it may be again, on another branch.
#[gpui::test]
fn it_is_kept_for_a_file_that_is_gone(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a.txt", "one\n");
    std::fs::remove_file(&path).unwrap();
    let was = Whereabouts { from: [80, 1], to: [80, 1], top: 70 };
    let (pane, cx) = again(&path, &files, was, Options::default(), cx);
    assert_eq!(place(&pane, cx), was);
}
