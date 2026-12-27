//! A change since the last commit, opened: its old lines and the way back.

use std::fs;

use gpui::{Bounds, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, px};
use gpui_base::input::GutterColumn;

use super::folding::beside;
use super::marks::{BEFORE, NAME, UNDO, commit, committed, idle, marks};
use super::navigating::Checkout;
use super::serving::until;
use super::{select, shown};
use crate::{Command, EditorPane, Options, VimMemory, Wraps};
use overterm_vim::Fold;

/// "+0..1 ~2..3 -4(2)"
const AFTER: &str = "zero\none\nTwo\nthree\nsix\nseven\n";

fn open<'a>(
    checkout: &Checkout,
    text: &str,
    options: Options,
    cx: &'a mut TestAppContext,
) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
    fs::write(checkout.file(NAME), text).unwrap();
    let (pane, cx) = checkout.open(NAME, options, cx);
    idle(&pane, cx);
    (pane, cx)
}

pub(super) fn dispatch(id: &str, cx: &mut VisualTestContext) {
    let action = Command::named(id).unwrap().action();
    cx.update(|window, cx| window.dispatch_action(action, cx));
    cx.run_until_parked();
}

/// On the mark of a line, in its upper or lower half.
fn mark_at(
    pane: &Entity<EditorPane>,
    line: usize,
    is_lower: bool,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    let middle = beside(pane, line, GutterColumn::Decorations, cx);
    middle + gpui::point(px(0.), if is_lower { px(5.) } else { px(-5.) })
}

/// The old lines, and how many rows they have; None when none are shown.
fn old(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<(Vec<String>, usize)> {
    pane.read_with(cx, |pane, _| pane.marks.opened.as_ref().map(|one| one.said()))
}

fn wait_for_old(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> (Vec<String>, usize) {
    until("the old lines are there", cx, |cx| old(pane, cx).is_some_and(|(_, rows)| rows > 0));
    old(pane, cx).unwrap()
}

pub(super) fn said(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    pane.read_with(cx, |pane, _| pane.said.as_ref().map(ToString::to_string))
}

fn row(pane: &Entity<EditorPane>, line: usize, cx: &mut VisualTestContext) -> Bounds<Pixels> {
    pane.read_with(cx, |pane, cx| pane.view.read(cx).row_bounds(line).unwrap())
}

pub(super) fn text(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, _| pane.text().to_string())
}

pub(super) fn press(button: &'static str, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(button).unwrap_or_else(|| panic!("no {button}"));
    cx.simulate_click(at.center(), Modifiers::none());
    cx.run_until_parked();
}

#[gpui::test]
fn a_press_on_a_mark_shows_what_was(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let (pane, cx) = open(&checkout, AFTER, checkout.options(), cx);
    assert_eq!(marks(&pane, cx), "+0..1 ~2..3 -4(2)");
    let height = row(&pane, 0, cx).size.height;
    let is_near = |one: Pixels, other: Pixels| (one - other).abs() < px(0.5);

    // Under what the line is now, a row with words over them.
    let two = mark_at(&pane, 2, false, cx);
    cx.simulate_click(two, Modifiers::none());
    assert_eq!(wait_for_old(&pane, cx), (vec!["two".to_owned()], 2));
    let (its, next) = (row(&pane, 2, cx), row(&pane, 3, cx));
    assert!(is_near(next.top(), its.bottom() + height * 2.), "{its:?} {next:?}");
    let lines = cx.debug_bounds("old-lines").unwrap();
    assert!(is_near(lines.top(), its.bottom() + height), "{its:?} {lines:?}");
    assert!(is_near(lines.bottom(), next.top()), "{lines:?} {next:?}");
    // The caret is where it was, and what is typed goes there.
    assert_eq!(shown(&pane, cx), format!("|{AFTER}"));
    // A press on them is none in the text.
    cx.simulate_click(lines.center(), Modifiers::none());
    assert_eq!(shown(&pane, cx), format!("|{AFTER}"));

    // Lines that are gone are where they were; one is open at a time.
    let gone = mark_at(&pane, 4, false, cx);
    cx.simulate_click(gone, Modifiers::none());
    let expected = (vec!["four".to_owned(), "five".to_owned()], 3);
    until("the others are there", cx, |cx| old(&pane, cx).as_ref() == Some(&expected));
    let (before, after) = (row(&pane, 3, cx), row(&pane, 4, cx));
    assert!(is_near(after.top(), before.bottom() + height * 3.), "{before:?} {after:?}");
    assert!(is_near(row(&pane, 3, cx).top(), row(&pane, 2, cx).bottom()));

    // The same mark again; its other side, at the line before, too.
    let gone = mark_at(&pane, 3, true, cx);
    cx.simulate_click(gone, Modifiers::none());
    assert_eq!(old(&pane, cx), None);
    assert!(is_near(row(&pane, 4, cx).top(), row(&pane, 3, cx).bottom()));

    // Of new lines there is only to be said that they are.
    let new = mark_at(&pane, 0, false, cx);
    cx.simulate_click(new, Modifiers::none());
    assert_eq!(wait_for_old(&pane, cx), (vec![], 1));
    cx.simulate_keystrokes("escape");
    assert_eq!(old(&pane, cx), None);
    // No mark is here.
    let none = mark_at(&pane, 5, true, cx);
    cx.simulate_click(none, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(old(&pane, cx), None);
}

#[gpui::test]
fn a_change_is_put_back(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let (pane, cx) = open(&checkout, AFTER, checkout.options(), cx);
    let status = checkout.git(&["status", "--porcelain=v2"]);
    let two = mark_at(&pane, 2, false, cx);
    cx.simulate_click(two, Modifiers::none());
    wait_for_old(&pane, cx);
    press("old-copy", cx);
    let copied = cx.update(|_, cx| cx.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("two\n"));
    press("old-revert", cx);
    let after = AFTER.replace("Two", "two");
    until("it is put back", cx, |cx| text(&pane, cx) == after);
    assert_eq!(old(&pane, cx), None);
    assert_eq!(shown(&pane, cx), after.replace("two", "|two"));
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "+0..1 -4(2)");
    // One step, and the caret is where it was.
    cx.simulate_keystrokes(UNDO);
    assert_eq!(shown(&pane, cx), format!("|{AFTER}"));
    idle(&pane, cx);

    // By the command it is the one at the caret, open or not.
    let at = |word: &str| AFTER.find(word).unwrap();
    select(&pane, &[at("six")..at("six")], cx);
    dispatch("editor.revertHunk", cx);
    let after = AFTER.replace("six", "four\nfive\nsix");
    until("the lines are there again", cx, |cx| text(&pane, cx) == after);
    assert_eq!(shown(&pane, cx), after.replace("four", "|four"));
    idle(&pane, cx);
    select(&pane, &[at("one")..at("one")], cx);
    dispatch("editor.revertHunk", cx);
    // The one over it, whose edge it is at, isn't its own.
    assert_eq!(said(&pane, cx).as_deref(), Some("Nothing is changed here since the last commit"));
    select(&pane, &[0..0], cx);
    dispatch("editor.revertHunk", cx);
    until("the new line is gone", cx, |cx| text(&pane, cx) == after.replace("zero\n", ""));

    // It is an edit and nothing else: the file and git have what they had.
    assert_eq!(fs::read_to_string(checkout.file(NAME)).unwrap(), AFTER);
    assert_eq!(checkout.git(&["status", "--porcelain=v2"]), status);
}

/// What was typed since is taken for what it is, and what is typed while it is
/// looked for is not written over.
#[gpui::test]
fn the_text_goes_on_meanwhile(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let (pane, cx) = open(&checkout, AFTER, checkout.options(), cx);
    // Joined with the line before, it begins in the middle of one.
    let two = AFTER.find("Two").unwrap();
    select(&pane, &[two..two], cx);
    cx.simulate_keystrokes("backspace");
    assert_eq!(shown(&pane, cx), AFTER.replace("\nTwo", "|Two"));
    dispatch("editor.revertHunk", cx);
    let after = AFTER.replace("zero\n", "").replace("Two", "two");
    until("the lines are as they were", cx, |cx| text(&pane, cx) == after);
    cx.simulate_keystrokes(UNDO);
    cx.simulate_keystrokes(UNDO);
    assert_eq!(text(&pane, cx), AFTER);
    idle(&pane, cx);

    select(&pane, &[two..two], cx);
    pane.update_in(cx, |pane, window, cx| {
        pane.revert_hunk(&crate::keys::RevertHunk, window, cx);
        pane.type_text(None, "x", window, cx);
    });
    until("it was looked for", cx, |cx| {
        pane.read_with(cx, |pane, _| pane.marks.reverting.is_none())
    });
    assert_eq!(text(&pane, cx), AFTER.replace("Two", "xTwo"));
    let words = "The text was changed meanwhile: nothing was done";
    assert_eq!(said(&pane, cx).as_deref(), Some(words));
}

#[gpui::test]
fn it_goes_along_with_the_text(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let (pane, cx) = open(&checkout, AFTER, checkout.options(), cx);
    let two = mark_at(&pane, 2, false, cx);
    cx.simulate_click(two, Modifiers::none());
    wait_for_old(&pane, cx);
    let height = row(&pane, 0, cx).size.height;
    let is_under = |line, cx: &mut VisualTestContext| {
        let (its, next) = (row(&pane, line, cx), row(&pane, line + 1, cx));
        (next.top() - its.bottom() - height * 2.).abs() < px(0.5)
    };
    cx.simulate_input("a");
    cx.simulate_keystrokes("enter");
    assert!(is_under(3, cx));
    idle(&pane, cx);
    assert!(is_under(3, cx));
    // The next line is another too by now, and the lines gone after it are of
    // the same change.
    let text = "a\nzero\none\nTwo\nthree\nsix\nseven\n";
    let three = text.find("three").unwrap();
    let wait_for = |lines: &[&str], cx: &mut VisualTestContext| {
        let lines: Vec<_> = lines.iter().map(ToString::to_string).collect();
        let expected = Some((lines.clone(), lines.len() + 1));
        until("the lines are there", cx, |cx| old(&pane, cx) == expected);
    };
    select(&pane, &[three..three + 1], cx);
    cx.simulate_input("T");
    idle(&pane, cx);
    wait_for(&["two", "three", "four", "five"], cx);
    // What is left of it.
    select(&pane, &[three - 4..three + 1], cx);
    cx.simulate_input("two\nt");
    idle(&pane, cx);
    wait_for(&["four", "five"], cx);
    // Then there is nothing to be shown.
    let six = text.find("six").unwrap();
    select(&pane, &[six..six], cx);
    cx.simulate_input("four\nfive\n");
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "+0..2");
    assert_eq!(old(&pane, cx), None);
}

#[gpui::test]
fn a_commit_closes_it(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let (pane, cx) = open(&checkout, AFTER, checkout.options(), cx);
    let two = AFTER.find("Two").unwrap();
    select(&pane, &[two..two], cx);
    dispatch("editor.showOldLines", cx);
    wait_for_old(&pane, cx);
    commit(&checkout);
    until("the commit was heard of", cx, |cx| {
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        marks(&pane, cx).is_empty()
    });
    assert_eq!(old(&pane, cx), None);
    dispatch("editor.showOldLines", cx);
    assert_eq!(said(&pane, cx).as_deref(), Some("Nothing is changed here since the last commit"));
}

/// Open, the next one is opened by going there. Escape closes it before the
/// bar.
#[gpui::test]
fn by_the_keys(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let options = Options { read_only: true, ..checkout.options() };
    let (pane, cx) = open(&checkout, AFTER, options, cx);
    cx.simulate_keystrokes("alt-f5");
    assert_eq!(old(&pane, cx), None);
    dispatch("editor.showOldLines", cx);
    assert_eq!(wait_for_old(&pane, cx).0, ["two"]);
    // Nothing is put back in a text that isn't written to.
    assert!(cx.debug_bounds("old-close").is_some());
    assert!(cx.debug_bounds("old-revert").is_none());
    cx.simulate_keystrokes("alt-f5");
    until("the next one is there", cx, |cx| {
        old(&pane, cx) == Some((vec!["four".into(), "five".into()], 3))
    });
    assert_eq!(said(&pane, cx).as_deref(), Some("Change 3 of 3: 2 lines removed here"));
    let is_finding =
        |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.search.is_some());
    let find = if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" };
    cx.simulate_keystrokes(find);
    select(&pane, &[0..0], cx);
    pane.update_in(cx, |pane, window, cx| pane.take_keyboard(window, cx));
    cx.simulate_keystrokes("escape");
    assert_eq!((old(&pane, cx), is_finding(cx)), (None, true));
    cx.simulate_keystrokes("escape");
    assert!(!is_finding(cx));
}

/// Vim's Esc ends what is Vim's first.
#[gpui::test]
fn with_vims_keys(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let options = Options { vim: Some(VimMemory::default()), ..checkout.options() };
    let (pane, cx) = open(&checkout, AFTER, options, cx);
    let two = mark_at(&pane, 2, false, cx);
    cx.simulate_click(two, Modifiers::none());
    wait_for_old(&pane, cx);
    cx.simulate_keystrokes("i x escape");
    assert!(old(&pane, cx).is_some());
    cx.simulate_keystrokes("escape");
    assert_eq!(old(&pane, cx), None);
    assert_eq!(text(&pane, cx), format!("x{AFTER}"));
}

/// All that was is seen when it is opened at the screen's end, and what was
/// longer than a screen is scrolled to.
#[gpui::test]
fn at_the_end_of_the_screen(cx: &mut TestAppContext) {
    let line = |index: usize| format!("line {index}\n");
    let before: String = (0..500).map(line).collect();
    let Some(checkout) = committed(&before) else { return };
    let after: String = (0..500).filter(|index| !(40..340).contains(index)).map(line).collect();
    let (pane, cx) = open(&checkout, &after, checkout.options(), cx);
    // The last that is whole on the screen.
    let seen = pane.read_with(cx, |pane, cx| pane.view.read(cx).input_bounds());
    let height = row(&pane, 0, cx).size.height;
    let last = (seen.size.height / height).floor() as usize - 1;
    assert!((41..53).contains(&last), "{last}");
    dispatch("editor.nextChange", cx);
    let top = |cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, cx| pane.view.read(cx).scroll_y_f64())
    };
    assert!(top(cx).abs() < f64::EPSILON);
    dispatch("editor.showOldLines", cx);
    let (lines, rows) = wait_for_old(&pane, cx);
    assert_eq!((lines.len(), rows), (201, 13));
    assert_eq!(lines[200], "… 100 more");
    cx.run_until_parked();
    let drawn = cx.debug_bounds("old-lines").unwrap();
    assert!(drawn.bottom() <= seen.bottom() + px(1.), "{drawn:?} in {seen:?}");
    // What is on the screen stays there when it closes.
    let before = top(cx);
    assert!(before < 0., "{before}");
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!((top(cx) - before).abs() < 0.5, "{} after {before}", top(cx));
}

/// One open over another that is pressed: the rows go, and what was pressed is
/// still under the pointer.
#[gpui::test]
fn what_was_pressed_stays_there(cx: &mut TestAppContext) {
    let lines = |change: &str| {
        let line = |index: usize| match index {
            110 | 120 | 130 => format!("line {index}{change}\n"),
            _ => format!("line {index}\n"),
        };
        (0..500).map(line).collect::<String>()
    };
    let Some(checkout) = committed(&lines("")) else { return };
    let (pane, cx) = open(&checkout, &lines("!"), checkout.options(), cx);
    let height = row(&pane, 0, cx).size.height;
    pane.update(cx, |pane, cx| pane.scroll_to(100.5 * f64::from(f32::from(height)), 0, cx));
    cx.run_until_parked();
    let mut press = |line: usize| {
        let before = row(&pane, line, cx).top();
        let mark = mark_at(&pane, line, false, cx);
        cx.simulate_click(mark, Modifiers::none());
        let expected = Some((vec![format!("line {line}")], 2));
        until("the old line is there", cx, |cx| old(&pane, cx) == expected);
        cx.run_until_parked();
        let after = row(&pane, line, cx).top();
        assert!((after - before).abs() < px(0.5), "line {line} at {after:?} after {before:?}");
    };
    // Over it, under it, over it again.
    for line in [110, 130, 120, 130, 110] {
        press(line);
    }
}

/// Beside lines that are folded away it couldn't be seen; under the bar of what
/// is looked for it is under the bar.
#[gpui::test]
fn beside_a_fold_and_under_the_bar(cx: &mut TestAppContext) {
    let before = "gone\nfn one() {\n    two\n    three\n}\n";
    let after = "fn one() {\n    two\n    THREE\n}\n";
    let Some(checkout) = committed(before) else { return };
    let (pane, cx) = open(&checkout, after, checkout.options(), cx);
    let folded = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| !pane.folds.is_empty());
    pane.update_in(cx, |pane, window, cx| {
        pane.fold(Fold::Close, window, cx).unwrap();
    });
    assert!(folded(cx));
    for _ in 0..2 {
        cx.simulate_keystrokes("alt-f5");
    }
    // Going there opened it; folded again, it is opened with the change.
    pane.update_in(cx, |pane, window, cx| {
        pane.select(&[0..0], cx);
        pane.fold(Fold::Close, window, cx).unwrap();
        pane.open_change(1, cx);
    });
    assert_eq!(wait_for_old(&pane, cx).0, ["    three"]);
    assert!(!folded(cx));

    let height = row(&pane, 0, cx).size.height;
    let is_near = |one: Pixels, other: Pixels| (one - other).abs() < px(0.5);
    let find = if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" };
    cx.simulate_keystrokes(find);
    pane.update(cx, |pane, cx| pane.open_change(0, cx));
    assert_eq!(wait_for_old(&pane, cx), (vec!["gone".to_owned()], 2));
    cx.run_until_parked();
    let (lines, first) = (cx.debug_bounds("old-lines").unwrap(), row(&pane, 0, cx));
    let bar = pane.read_with(cx, |pane, _| pane.room.rows);
    let top = pane.read_with(cx, |pane, cx| pane.view.read(cx).input_bounds().top());
    assert!(bar > 0);
    assert!(is_near(lines.bottom(), first.top()), "{lines:?} {first:?}");
    assert!(is_near(first.top(), top + height * (bar + 2) as f32), "{first:?}");
}

/// As wide as the text is, a line of them takes more rows than one.
#[gpui::test]
fn wrapped_as_the_text_is(cx: &mut TestAppContext) {
    let long = "words ".repeat(200);
    let Some(checkout) = committed(&format!("one\n{long}\nthree\n")) else { return };
    let options = Options { wraps: Wraps::Always, ..checkout.options() };
    let (pane, cx) = open(&checkout, "one\ntwo\nthree\n", options, cx);
    dispatch("editor.nextChange", cx);
    dispatch("editor.showOldLines", cx);
    let (_, rows) = wait_for_old(&pane, cx);
    assert!((4..12).contains(&rows), "{rows}");
    let (lines, next) = (cx.debug_bounds("old-lines").unwrap(), row(&pane, 2, cx));
    assert!((lines.bottom() - next.top()).abs() < px(0.5), "{lines:?} {next:?}");
}

/// The lines have the file's own endings, whatever git keeps.
#[gpui::test]
fn with_other_line_endings(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let after = AFTER.replace('\n', "\r\n");
    let (pane, cx) = open(&checkout, &after, checkout.options(), cx);
    assert_eq!(marks(&pane, cx), "+0..1 ~2..3 -4(2)");
    let six = after.find("six").unwrap();
    select(&pane, &[six..six], cx);
    dispatch("editor.revertHunk", cx);
    until("the lines are there again", cx, |cx| {
        text(&pane, cx) == after.replace("six", "four\r\nfive\r\nsix")
    });
}
