//! Files of rows: what is seen of them, and what a person does with them.

#![allow(clippy::single_range_in_vec_init, reason = "ranges are what is compared")]

use std::fmt::Write as _;
use std::path::Path;

use gpui::{
    ClipboardEntry, Entity, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext, VisualTestContext, point, px,
};
use overterm_text::Rope;

use super::{open, until};
use crate::PreviewPane;
use crate::table::Seen;

pub(super) fn seen(pane: &Entity<PreviewPane>, cx: &mut VisualTestContext) -> Seen {
    cx.run_until_parked();
    pane.read_with(cx, |pane, cx| pane.table().expect("a table").read(cx).seen())
}

/// Until all of it was gone through, and what is seen of it is here.
pub(super) fn settle(pane: &Entity<PreviewPane>, cx: &mut VisualTestContext) -> Seen {
    until(cx, "the table is at rest", |cx| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        pane.read_with(cx, |pane, cx| pane.table().is_some_and(|view| view.read(cx).is_at_rest()))
    });
    seen(pane, cx)
}

pub(super) fn write(path: &Path, text: &str) {
    let new = path.with_extension("new");
    std::fs::write(&new, text).unwrap();
    std::fs::rename(new, path).unwrap();
}

pub(super) fn numbers(rows: usize) -> String {
    let mut text = String::from("id,twice,name\n");
    for row in 0..rows {
        let _ = writeln!(text, "{row},{},name {}", row * 2, row % 10);
    }
    text
}

/// The middle of a cell on the screen, by its place there.
fn at(seen: &Seen, row: usize, column: usize) -> Point<Pixels> {
    let left: f32 = seen.widths[..column].iter().sum();
    seen.bounds.origin + point(px(left + 10.0), px(row as f32 * 22.0 + 11.0))
}

fn clipboard(cx: &mut VisualTestContext) -> String {
    let item = cx.read_from_clipboard().expect("something is copied");
    match item.into_entries().next() {
        Some(ClipboardEntry::String(text)) => text.text().clone(),
        other => panic!("{other:?}"),
    }
}

fn can_copy(cx: &mut VisualTestContext) -> bool {
    cx.update(|window, cx| window.is_action_available(&overterm_field::edit::Copy, cx))
}

fn click(cx: &mut VisualTestContext, at: Point<Pixels>, modifiers: Modifiers) {
    cx.simulate_click(at, modifiers);
    cx.run_until_parked();
}

#[gpui::test]
fn a_long_table_is_gone_through_with_keys(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("long.csv");
    std::fs::write(&path, numbers(50_000)).unwrap();
    let (pane, cx) = open(&path, cx);
    let first = settle(&pane, cx);
    assert_eq!((first.rows.start, first.columns.clone()), (0, 0..3));
    assert_eq!(first.cells[2], ["2", "4", "name 2"]);
    assert_eq!(first.line, "50,000 rows, 3 columns — 911 KB");

    cx.simulate_keystrokes("down down down");
    assert_eq!(settle(&pane, cx).chosen, [2..3]);
    assert!(can_copy(cx));
    cx.simulate_keystrokes("end");
    let last = settle(&pane, cx);
    assert_eq!((last.rows.end, &last.chosen[..]), (50_000, &[49_999..50_000][..]));
    assert_eq!(last.cells.last().unwrap(), &["49999", "99998", "name 9"]);
    assert!(last.line.ends_with("— row 50,000"), "{}", last.line);
    cx.simulate_keystrokes("shift-pageup");
    let page = last.rows.end - last.rows.start - 2;
    let chosen = settle(&pane, cx).chosen;
    assert!(chosen[0].end == 50_000 && chosen[0].start.abs_diff(49_999 - page) <= 1);
    cx.simulate_keystrokes("shift-home");
    let all = settle(&pane, cx);
    assert_eq!((all.rows.start, &all.chosen[..]), (0, &[0..50_000][..]));
    cx.simulate_keystrokes("escape");
    assert!(seen(&pane, cx).chosen.is_empty());
    assert!(!can_copy(cx), "there is nothing to copy");
    cx.simulate_keystrokes("home secondary-a secondary-c");
    settle(&pane, cx);
    let copied = clipboard(cx);
    assert_eq!(copied.lines().count(), 50_000);
    assert!(copied.starts_with("0\t0\tname 0\n1\t2\tname 1\n"));
}

#[gpui::test]
fn the_mouse_chooses_sorts_and_copies(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("small.csv");
    std::fs::write(&path, "name,size\nb,10\na,9\nc,100\nd,\n").unwrap();
    let (pane, cx) = open(&path, cx);
    let shown = settle(&pane, cx);
    let none = Modifiers::none();
    click(cx, at(&shown, 1, 0), none);
    assert_eq!(seen(&pane, cx).chosen, [1..2]);
    click(cx, at(&shown, 3, 1), Modifiers::shift());
    assert_eq!(seen(&pane, cx).chosen, [1..4]);
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    click(cx, at(&shown, 2, 1), secondary);
    assert_eq!(seen(&pane, cx).chosen, [1..2, 3..4]);

    // Dragged over three of them, and let go outside.
    let button = MouseButton::Left;
    cx.simulate_event(MouseDownEvent {
        button,
        position: at(&shown, 0, 0),
        modifiers: none,
        click_count: 1,
        first_mouse: false,
    });
    cx.run_until_parked();
    let position = at(&shown, 2, 1);
    cx.simulate_event(MouseMoveEvent { position, pressed_button: Some(button), modifiers: none });
    cx.simulate_event(MouseUpEvent { button, position, modifiers: none, click_count: 1 });
    assert_eq!(seen(&pane, cx).chosen, [0..3]);
    let position = at(&shown, 3, 1);
    cx.simulate_event(MouseMoveEvent { position, pressed_button: None, modifiers: none });
    assert_eq!(seen(&pane, cx).chosen, [0..3], "it was let go");

    // By the size: numbers as numbers, what is empty last.
    let head = at(&shown, 0, 1) - point(px(0.), px(22.));
    let names = |seen: &Seen| seen.cells.iter().map(|row| row[0].clone()).collect::<String>();
    click(cx, head, none);
    let sorted = settle(&pane, cx);
    assert_eq!((names(&sorted).as_str(), sorted.chosen.len()), ("abcd", 0));
    click(cx, at(&shown, 1, 0), none);
    let one = seen(&pane, cx);
    assert!(one.line.ends_with("— row 1"), "it is the file's first: {}", one.line);
    cx.simulate_keystrokes("shift-down secondary-c");
    settle(&pane, cx);
    assert_eq!(clipboard(cx), "b\t10\nc\t100");
    click(cx, head, none);
    assert_eq!(names(&settle(&pane, cx)), "cbad");
    click(cx, head, none);
    assert_eq!(names(&settle(&pane, cx)), "bacd");

    // The menu, and one of its lines.
    cx.simulate_mouse_down(at(&shown, 2, 1), MouseButton::Right, none);
    cx.run_until_parked();
    let menu = seen(&pane, cx);
    assert!(menu.has_menu);
    assert_eq!(menu.chosen, [2..3]);
    let value = at(&shown, 2, 1) + point(px(20.), px(36.));
    click(cx, value, none);
    settle(&pane, cx);
    assert_eq!(clipboard(cx), "100");
    assert!(!seen(&pane, cx).has_menu);
}

#[gpui::test]
fn a_column_is_made_wider_and_fitted(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("wide.csv");
    let long = "x".repeat(100);
    std::fs::write(&path, format!("a,b\n{long},2\n")).unwrap();
    let (pane, cx) = open(&path, cx);
    let shown = settle(&pane, cx);
    assert_eq!(shown.widths[0], 420.0);
    let side = shown.bounds.origin + point(px(418.), px(-12.));
    let (button, modifiers) = (MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_down(side, button, modifiers);
    cx.run_until_parked();
    let position = side + point(px(-120.), px(80.));
    cx.simulate_event(MouseMoveEvent { position, pressed_button: Some(button), modifiers });
    cx.simulate_mouse_up(position, button, modifiers);
    let narrow = settle(&pane, cx);
    assert_eq!(narrow.widths[0], 300.0);
    assert_eq!(narrow.cells[0][0], long, "it wasn't sorted by that");
    let position = side - point(px(120.), px(0.));
    cx.simulate_event(MouseDownEvent {
        button,
        position,
        modifiers,
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent { button, position, modifiers, click_count: 2 });
    let fitted = settle(&pane, cx);
    assert_eq!(fitted.widths[0], (100.0_f32 * 7.2 + 17.0).ceil());
}

#[gpui::test]
fn the_wheel_goes_both_ways(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("many.tsv");
    let mut text = Vec::from_iter((0..500).map(|column| format!("c{column}"))).join("\t");
    for row in 0..200 {
        text += "\n";
        text += &Vec::from_iter((0..500).map(|column| format!("{row}/{column}"))).join("\t");
    }
    std::fs::write(&path, text).unwrap();
    let (pane, cx) = open(&path, cx);
    let shown = settle(&pane, cx);
    assert!(shown.columns.end < 60, "only what is seen is drawn: {:?}", shown.columns);
    let mut scroll = |x: f32, y: f32| {
        cx.simulate_event(ScrollEvent {
            position: at(&shown, 3, 1),
            delta: ScrollDelta::Pixels(point(px(x), px(y))),
            ..Default::default()
        });
        settle(&pane, cx)
    };
    let moved = scroll(-3000.0, -220.0);
    assert_eq!(moved.rows.start, 10);
    assert!(moved.columns.start > 40);
    assert_eq!(moved.cells[0][0], format!("10/{}", moved.columns.start));
    let end = scroll(-1e6, -1e6);
    assert_eq!((end.rows.end, end.columns.end), (200, 500));
    assert_eq!(end.cells.last().unwrap().last().unwrap(), "199/499");
    let start = scroll(1e6, 1e6);
    assert_eq!((start.rows.start, start.columns.start), (0, 0));
}

#[gpui::test]
fn a_file_that_grows_is_followed_where_one_looks(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("log.csv");
    std::fs::write(&path, numbers(1000)).unwrap();
    let (pane, cx) = open(&path, cx);
    settle(&pane, cx);
    pane.update(cx, |pane, cx| {
        pane.table().unwrap().update(cx, |view, cx| view.go(600, false, cx));
    });
    let before = settle(&pane, cx);
    write(&path, &numbers(2000));
    until(cx, "the new rows", |cx| seen(&pane, cx).line.starts_with("2,000 rows"));
    let after = settle(&pane, cx);
    assert_eq!((&after.rows, &after.cells), (&before.rows, &before.cells));
    assert_eq!(after.chosen, [600..601]);

    // Other columns: another table.
    write(&path, "x,y\n1,2\n");
    until(cx, "the other one", |cx| seen(&pane, cx).line.starts_with("1 row, 2 columns"));
    let other = settle(&pane, cx);
    assert_eq!((other.cells, other.chosen), (vec![vec!["1".to_owned(), "2".into()]], vec![]));
    write(&path, "");
    until(cx, "nothing", |cx| seen(&pane, cx).line.starts_with("0 rows"));
}

#[gpui::test]
fn what_is_written_and_not_saved_is_shown(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("a.csv");
    std::fs::write(&path, "a,b\n1,2\n").unwrap();
    let (pane, cx) = open(&path, cx);
    settle(&pane, cx);
    let text = Rope::from("a,b\n1,2\n3,\"not saved\"\n");
    pane.update(cx, |pane, cx| pane.set_unsaved(Some(&text), cx));
    until(cx, "the text", |cx| seen(&pane, cx).cells.len() == 2);
    assert_eq!(settle(&pane, cx).cells[1], ["3", "not saved"]);
    // The file changes meanwhile: it is still the person's text.
    write(&path, "a,b\n7,8\n");
    for _ in 0..40 {
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
    }
    assert_eq!(settle(&pane, cx).cells[1], ["3", "not saved"]);
    pane.update(cx, |pane, cx| pane.set_unsaved(None, cx));
    until(cx, "the file", |cx| seen(&pane, cx).cells == [["7", "8"]]);
}

#[gpui::test]
fn objects_a_line_have_their_names_as_columns(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join("events.jsonl");
    let text = "{\"id\":1,\"at\":null}\nno object\n{\"id\":2,\"more\":{\"a\":[1]}}\n";
    std::fs::write(&path, text).unwrap();
    let (pane, cx) = open(&path, cx);
    let shown = settle(&pane, cx);
    assert_eq!(shown.cells, [["1", "", ""], ["2", "", "{\"a\":[1]}"]]);
    assert_eq!(shown.line, "2 rows, 3 columns — 55 bytes — 1 line that is no object isn't shown");
}
