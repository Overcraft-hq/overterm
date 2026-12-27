//! PDF: what is seen of it, and what a person does with it.

use std::path::{Path, PathBuf};

use gpui::{
    ClipboardEntry, Entity, Focusable as _, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, PinchEvent, Pixels, Point, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, point, px,
};
use overterm_pages::test_support::{pages, words};

use super::{can_read, open, until};
use crate::PreviewPane;
use crate::pages::{Fit, PagesView, Seen};

/// Written by macOS, opened by "open sesame".
const LOCKED: &[u8] = include_bytes!("../../../../../core/crates/pages/tests/locked.pdf");

const NONE: Modifiers =
    Modifiers { control: false, alt: false, shift: false, platform: false, function: false };
const LEFT: MouseButton = MouseButton::Left;

fn view(pane: &Entity<PreviewPane>, cx: &mut VisualTestContext) -> Entity<PagesView> {
    pane.read_with(cx, |pane, _| pane.pages().expect("a document").clone())
}

pub(super) fn seen(pane: &Entity<PreviewPane>, cx: &mut VisualTestContext) -> Seen {
    cx.run_until_parked();
    pane.read_with(cx, |pane, cx| pane.pages().expect("a document").read(cx).seen())
}

/// Until all that is seen is drawn and nothing is looked for any more.
pub(super) fn settle(pane: &Entity<PreviewPane>, cx: &mut VisualTestContext) -> Seen {
    until(cx, "the document is at rest", |cx| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        pane.read_with(cx, |pane, cx| pane.pages().is_some_and(|view| view.read(cx).is_at_rest()))
    });
    seen(pane, cx)
}

pub(super) fn write(folder: &tempfile::TempDir, bytes: &[u8]) -> PathBuf {
    let path = folder.path().join("paper.pdf");
    let new = folder.path().join("new");
    std::fs::write(&new, bytes).unwrap();
    std::fs::rename(new, &path).unwrap();
    path
}

/// Twenty pages of 300 × 200 points: their number, and a line on some.
pub(super) fn paper() -> Vec<u8> {
    let lines: Vec<[String; 2]> = (1..=20)
        .map(|page| {
            let second = if page % 5 == 0 { "Every fifth page" } else { "hello world" };
            [format!("Page {page}"), second.to_owned()]
        })
        .collect();
    let lines: Vec<Vec<&str>> =
        lines.iter().map(|page| page.iter().map(String::as_str).collect()).collect();
    words((300, 200), &lines.iter().map(Vec::as_slice).collect::<Vec<_>>())
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    match cx.read_from_clipboard()?.into_entries().next() {
        Some(ClipboardEntry::String(text)) => Some(text.text().clone()),
        other => panic!("{other:?}"),
    }
}

/// Where a point of a page that is seen is on the screen; `line` counts from 0.
fn on(seen: &Seen, page: usize, x: f64, line: usize) -> Point<Pixels> {
    let [left, top, ..] = seen.areas[page - seen.pages.start];
    // The words' first line is 30 below the paper's edge, the next 20 below.
    let y = 26.0 + line as f64 * 20.0;
    let spot = [left + x * seen.scale, top + y * seen.scale];
    seen.bounds.origin + point(px(spot[0] as f32), px(spot[1] as f32))
}

fn down(cx: &mut VisualTestContext, at: Point<Pixels>, clicks: usize, modifiers: Modifiers) {
    cx.simulate_event(MouseDownEvent {
        button: LEFT,
        position: at,
        modifiers,
        click_count: clicks,
        first_mouse: false,
    });
}

fn drag(cx: &mut VisualTestContext, at: Point<Pixels>) {
    let pressed_button = Some(LEFT);
    cx.simulate_event(MouseMoveEvent { position: at, pressed_button, modifiers: NONE });
}

fn up(cx: &mut VisualTestContext, at: Point<Pixels>) {
    let up = MouseUpEvent { button: LEFT, position: at, modifiers: NONE, click_count: 1 };
    cx.simulate_event(up);
}

/// What is copied of what is chosen now.
fn copied(pane: &Entity<PreviewPane>, cx: &mut VisualTestContext) -> Option<String> {
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("nothing".into()));
    cx.simulate_keystrokes("secondary-c");
    settle(pane, cx);
    clipboard(cx)
}

#[gpui::test]
fn the_keys_of_a_document(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = write(&folder, &paper());
    let (pane, cx) = open(&path, cx);
    let first = settle(&pane, cx);
    assert!(first.line.starts_with("20 pages — "), "{}", first.line);
    assert_eq!((first.pages.start, first.current, first.fit), (0, 0, Fit::Width));
    let press = |cx: &mut VisualTestContext, keys: &str| {
        cx.simulate_keystrokes(keys);
        settle(&pane, cx)
    };
    assert_eq!(press(cx, "1").scale, 96.0 / 72.0);
    assert!((press(cx, "=").scale - 96.0 / 72.0 * 1.25).abs() < 1e-9);
    assert!((press(cx, "-").scale - 96.0 / 72.0).abs() < 1e-9);
    assert_eq!(press(cx, "f").fit, Fit::Page);
    // Nothing beside it: the arrows turn the pages.
    assert_eq!((press(cx, "right").current, press(cx, "right right").current), (1, 3));
    assert_eq!(press(cx, "left").current, 2);
    let end = press(cx, "end");
    assert_eq!((end.current, end.pages.end), (19, 20));
    assert_eq!(press(cx, "home").pages.start, 0);
    let one = press(cx, "space").areas[0][1];
    assert!(one < 0.0 && press(cx, "shift-space").areas[0][1] > 0.0);
    let lower = press(cx, "down").areas[0][1];
    assert!(press(cx, "up").areas[0][1] > lower);
    assert_eq!(press(cx, "w"), first);
    // A page by its number.
    cx.simulate_keystrokes("secondary-alt-g");
    cx.simulate_input("12");
    let there = press(cx, "enter");
    assert_eq!((there.pages.start, there.areas[0][1]), (11, 12.0));
    // The keyboard is with the pages again.
    assert_eq!(press(cx, "home").pages.start, 0);
}

#[gpui::test]
fn words_are_chosen_and_copied(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = write(&folder, &paper());
    let (pane, cx) = open(&path, cx);
    cx.simulate_keystrokes("1");
    let now = settle(&pane, cx);
    assert_eq!(copied(&pane, cx).as_deref(), Some("nothing"));
    // From the middle of the first word to behind the line.
    down(cx, on(&now, 0, 20.5, 0), 1, NONE);
    drag(cx, on(&now, 0, 280.0, 0));
    up(cx, on(&now, 0, 280.0, 0));
    assert_eq!(copied(&pane, cx).as_deref(), Some("Page 1"));
    // Further with shift.
    down(cx, on(&now, 0, 280.0, 1), 1, Modifiers { shift: true, ..NONE });
    up(cx, on(&now, 0, 280.0, 1));
    assert_eq!(copied(&pane, cx).as_deref(), Some("Page 1\nhello world"));
    // A word by two clicks, and to another word while it is held; a line by
    // three.
    for clicks in [1, 2] {
        down(cx, on(&now, 0, 55.0, 1), clicks, NONE);
        if clicks == 1 {
            up(cx, on(&now, 0, 55.0, 1));
        }
    }
    assert_eq!(copied(&pane, cx).as_deref(), Some("world"));
    drag(cx, on(&now, 0, 25.0, 1));
    up(cx, on(&now, 0, 25.0, 1));
    assert_eq!(copied(&pane, cx).as_deref(), Some("hello world"));
    down(cx, on(&now, 0, 30.0, 0), 3, NONE);
    up(cx, on(&now, 0, 30.0, 0));
    assert_eq!(copied(&pane, cx).as_deref(), Some("Page 1"));
    // A press alone chooses nothing.
    down(cx, on(&now, 0, 30.0, 0), 1, NONE);
    up(cx, on(&now, 0, 30.0, 0));
    assert_eq!(seen(&pane, cx).chosen, None);
    // All of it, also what was never seen.
    cx.simulate_keystrokes("secondary-a");
    let all = copied(&pane, cx).unwrap();
    assert_eq!(all.lines().count(), 40);
    assert!(all.starts_with("Page 1\nhello world\nPage 2\n") && all.ends_with("Every fifth page"));
    cx.simulate_keystrokes("escape");
    assert_eq!(seen(&pane, cx).chosen, None);
}

#[gpui::test]
fn a_drag_past_the_view_goes_on_while_it_is_held(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = write(&folder, &paper());
    let (pane, cx) = open(&path, cx);
    let now = settle(&pane, cx);
    down(cx, on(&now, 0, 20.0, 0), 1, NONE);
    let below = point(now.bounds.center().x, now.bounds.bottom() + px(90.));
    drag(cx, below);
    until(cx, "it goes on", |cx| seen(&pane, cx).pages.start > 3);
    let chosen = seen(&pane, cx).chosen.unwrap();
    assert!(chosen.0.page == 0 && chosen.1.page > 3, "{chosen:?}");
    up(cx, below);
    let stands = seen(&pane, cx).areas;
    cx.executor().advance_clock(std::time::Duration::from_millis(300));
    assert_eq!(seen(&pane, cx).areas, stands);
}

#[gpui::test]
fn words_are_found_all_over_a_document(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = write(&folder, &paper());
    let (pane, cx) = open(&path, cx);
    settle(&pane, cx);
    let found = |cx: &mut VisualTestContext| {
        let seen = settle(&pane, cx);
        (seen.found.unwrap(), seen.pages)
    };
    cx.simulate_keystrokes("secondary-f");
    // Letters that are keys of the pages, too.
    cx.simulate_input("fifth page");
    let (words, pages) = found(cx);
    assert!(words == "1/4" && pages.contains(&4), "{words} {pages:?}");
    cx.simulate_keystrokes("enter");
    let (words, pages) = found(cx);
    assert!(words == "2/4" && pages.contains(&9), "{words} {pages:?}");
    cx.simulate_keystrokes("shift-enter shift-enter");
    let (words, pages) = found(cx);
    assert!(words == "4/4" && pages.contains(&19), "{words} {pages:?}");
    cx.simulate_keystrokes("secondary-g");
    assert_eq!(found(cx).0, "1/4");
    // Across a line's end.
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("PAGE 20 every");
    assert_eq!(found(cx).0, "1/1");
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("nowhere");
    assert_eq!(found(cx).0, "No results");
    // Asked for again it is looked for again, and a match is chosen at the end.
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("page 7");
    assert_eq!(found(cx).0, "1/1");
    cx.simulate_keystrokes("secondary-f");
    assert_eq!(found(cx).0, "1/1");
    // The keyboard goes back to the pages.
    cx.simulate_keystrokes("escape");
    assert_eq!(settle(&pane, cx).found, None);
    assert_eq!(copied(&pane, cx).as_deref(), Some("Page 7"));
    cx.simulate_keystrokes("home");
    assert_eq!(seen(&pane, cx).pages.start, 0);
    // What is chosen is what is looked for.
    let now = settle(&pane, cx);
    down(cx, on(&now, 0, 25.0, 1), 2, NONE);
    up(cx, on(&now, 0, 25.0, 1));
    cx.simulate_keystrokes("secondary-f");
    assert_eq!(found(cx).0, "1/16");
}

#[gpui::test]
fn the_wheel_and_the_trackpad_on_a_document(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = write(&folder, &paper());
    let (pane, cx) = open(&path, cx);
    let before = settle(&pane, cx);
    let middle = before.bounds.center();
    let scroll = |cx: &mut VisualTestContext, delta, modifiers| {
        cx.simulate_event(ScrollEvent { position: middle, delta, modifiers, ..Default::default() });
        settle(&pane, cx)
    };
    let lower = scroll(cx, ScrollDelta::Pixels(point(px(0.), px(-100.))), NONE);
    assert_eq!(lower.areas[0][1], before.areas[0][1] - 100.0);
    let up = scroll(cx, ScrollDelta::Lines(point(0., 9.)), NONE);
    assert_eq!(up, before);
    let control = Modifiers { control: true, ..NONE };
    let near = scroll(cx, ScrollDelta::Lines(point(0., 2.)), control);
    assert!(near.scale > before.scale * 1.2 && near.fit == Fit::No);
    cx.simulate_event(PinchEvent { position: middle, delta: 0.5, ..Default::default() });
    assert!((settle(&pane, cx).scale - near.scale * 1.5).abs() < 1e-9);
}

/// So near that a page is many tiles, and so far that all are seen at once.
#[gpui::test]
fn a_document_at_its_largest_and_its_smallest(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = write(&folder, &paper());
    let (pane, cx) = open(&path, cx);
    settle(&pane, cx);
    for _ in 0..25 {
        cx.simulate_keystrokes("=");
    }
    let near = settle(&pane, cx);
    assert_eq!((near.scale, near.pages.len()), (64.0 * 96.0 / 72.0, 1));
    cx.simulate_keystrokes("down right down");
    settle(&pane, cx);
    for _ in 0..40 {
        cx.simulate_keystrokes("-");
    }
    let far = settle(&pane, cx);
    assert!(far.pages == (0..20) && far.scale < 0.14, "{far:?}");
}

#[gpui::test]
fn a_document_is_read_again_and_keeps_its_place(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = write(&folder, &paper());
    let (pane, cx) = open(&path, cx);
    settle(&pane, cx);
    let first = view(&pane, cx);
    cx.simulate_keystrokes("1 space space space");
    let before = settle(&pane, cx);
    let lines: Vec<&[&str]> = vec![&["another"]; 19];
    write(&folder, &words((300, 200), &lines));
    until(cx, "it is read again", |cx| {
        cx.update(|window, _| window.refresh());
        seen(&pane, cx).line.starts_with("19 pages")
    });
    let after = settle(&pane, cx);
    assert_eq!(
        (view(&pane, cx), &after.pages, &after.areas),
        (first, &before.pages, &before.areas)
    );
    // It can't be read any more: what was seen stays, and it is said.
    std::fs::write(&path, [0; 50]).unwrap();
    until(cx, "it is told", |cx| pane.read_with(cx, |pane, _| pane.stale().is_some()));
    let stale = pane.read_with(cx, |pane, _| pane.stale().unwrap().to_owned());
    assert!(stale.contains("This PDF can't be read."), "{stale}");
    assert_eq!(seen(&pane, cx).pages, after.pages);
}

#[gpui::test]
fn a_page_that_cannot_be_drawn_leaves_the_others(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    // The first names what isn't there.
    let bytes = pages((300, 200), &["/Nothing Do", "0 0 9 9 re f"], "", &[]);
    let (pane, cx) = open(&write(&folder, &bytes), cx);
    let now = settle(&pane, cx);
    assert!(now.line.starts_with("2 pages"));
    // A scanned page has no words.
    cx.simulate_keystrokes("secondary-f");
    cx.simulate_input("a");
    assert_eq!(settle(&pane, cx).found.as_deref(), Some("No text in it"));
}

#[gpui::test]
fn a_locked_document_asks_for_its_password(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = write(&folder, LOCKED);
    let (pane, cx) = open(&path, cx);
    let is_locked = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.lock().cloned());
    until(cx, "it asks", |cx| is_locked(cx).is_some());
    cx.update(|window, _| window.refresh());
    cx.run_until_parked();
    let lock = is_locked(cx).unwrap();
    assert!(!pane.read_with(cx, |pane, _| pane.is_ready()));
    cx.simulate_input("sesame");
    let typed = lock.read_with(cx, |lock, cx| lock.field().unwrap().read(cx).text().to_string());
    assert_eq!(typed, "sesame");
    cx.simulate_keystrokes("enter");
    until(cx, "it wasn't that", |cx| lock.read_with(cx, |lock, _| lock.was_wrong()));
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("open sesame");
    cx.simulate_keystrokes("enter");
    let now = settle(&pane, cx);
    assert!(now.line.starts_with("1 page — "), "{}", now.line);
    // Its keys are the document's now.
    cx.update(|window, cx| assert!(pane.focus_handle(cx).is_focused(window)));
    cx.simulate_keystrokes("1");
    assert_eq!(settle(&pane, cx).fit, Fit::No);
}

#[gpui::test]
fn a_damaged_document_is_a_sentence(cx: &mut TestAppContext) {
    let Some(_closing) = can_read() else { return };
    let folder = tempfile::tempdir().unwrap();
    let path = write(&folder, b"%PDF-1.7\nand nothing more");
    let (pane, cx) = open(Path::new(&path), cx);
    until(cx, "it is told", |cx| pane.read_with(cx, |pane, _| pane.failure().is_some()));
    let why = pane.read_with(cx, |pane, _| pane.failure().unwrap().to_owned());
    assert_eq!(why, "This PDF can't be read.");
}
