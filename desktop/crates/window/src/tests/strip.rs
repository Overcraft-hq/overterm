use gpui::{Focusable as _, Modifiers, TestAppContext, point, px, size};

use super::support::Stage;
use crate::title_bar;

#[gpui::test]
fn a_press_and_its_release_select(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    let at = stage.name_of(ids[0]);
    stage.press(at, 1);
    // Not yet: it may be a drag.
    assert_eq!(stage.selected(), "tab 3");
    stage.release(at, 1);
    assert_eq!(stage.selected(), "tab 1");
}

#[gpui::test]
fn two_presses_rename(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let id = stage.ids()[0];
    let at = stage.name_of(id);
    stage.click(at);
    stage.press(at, 2);
    stage.release(at, 2);
    stage.cx.simulate_input("named");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.titles()[0], "named");
}

#[gpui::test]
fn a_drag_moves_a_tab(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    let from = stage.name_of(ids[0]);
    let over = stage.place(ids[2]).center();
    stage.press(from, 1);
    stage.move_to(from + point(px(2.0), px(0.0)));
    assert_eq!(stage.titles()[0], "tab 1");
    // Past the middle of the third, and well below the strip: it follows.
    for step in 1_u8..=8 {
        let part = f32::from(step) / 8.0;
        let x = from.x + (over.x + px(8.0) - from.x) * part;
        stage.move_to(point(x, from.y + px(40.0)));
    }
    assert_eq!(stage.titles(), ["tab 2", "tab 3", "tab 1", "tab 4"]);
    // It is in front from the moment it moves.
    assert_eq!(stage.selected(), "tab 1");
    stage.release(point(over.x + px(8.0), from.y), 1);
    assert_eq!(stage.titles(), ["tab 2", "tab 3", "tab 1", "tab 4"]);
}

#[gpui::test]
fn the_cross_closes_and_does_not_select(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let id = stage.ids()[0];
    let place = stage.place(id);
    let cross = point(place.right() - px(14.0), place.center().y);
    stage.press(cross, 1);
    stage.release(cross, 1);
    let (asks, _) = stage.question().unwrap();
    assert_eq!(asks, "Close “tab 1”?");
    stage.answer("Cancel");
}

#[gpui::test]
fn tabs_are_marked_together(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    let marked = |stage: &mut Stage| {
        stage.read(|it, _| it.tabs.iter().filter(|tab| it.tabs.is_marked(tab.id)).count())
    };
    let at = stage.name_of(ids[0]);
    let held = stage.cx.update(|_, cx| Modifiers::secondary_key(cx));
    stage.cx.simulate_click(at, held);
    assert!(marked(&mut stage) > 0);
    // A plain press on a tab is an end of it.
    let other = stage.name_of(ids[1]);
    stage.click(other);
    assert_eq!(marked(&mut stage), 0);
}

#[gpui::test]
fn too_many_tabs_scroll_and_the_selected_is_in_sight(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 24);
    let ids = stage.ids();
    let width = px(1000.0);
    let is_seen = |stage: &mut Stage, at: usize| {
        let place = stage.place(ids[at]);
        place.left() >= px(0.0) && place.right() <= width
    };
    assert!(is_seen(&mut stage, 23));
    assert!(!is_seen(&mut stage, 0));
    stage.update(|it, window, cx| it.go_to(ids[0], window, cx));
    assert!(is_seen(&mut stage, 0));
    assert!(!is_seen(&mut stage, 23));
    // What opens a tab stays where it is, however many there are.
    let new = stage.cx.debug_bounds("new tab");
    assert!(new.is_none_or(|it| it.right() <= width));
}

#[gpui::test]
fn the_strip_is_as_high_as_the_title_bar(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let id = stage.ids()[0];
    let place = stage.place(id);
    assert_eq!(place.center().y, title_bar::HEIGHT / 2.0);
    assert_eq!(place.size.height, px(36.0));
    // A pinned tab is its icon alone.
    stage.update(|it, window, cx| {
        it.tabs.set_pinned(id, true);
        it.settle(window, cx);
    });
    assert_eq!(stage.place(id).size, size(px(38.0), px(36.0)));
}

#[gpui::test]
fn the_chips_open_their_lists(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.runs(ids[1]);
    stage.close(ids[1]);
    stage.answer("Close Tab");
    stage.update(|it, window, cx| it.closing_menu(point(px(700.0), px(40.0)), window, cx));
    assert_eq!(stage.menu(), ["Reopen “tab 2”", "End Now"]);
    stage.choose("Reopen “tab 2”");
    assert_eq!(stage.titles(), ["tab 1", "tab 2", "tab 3"]);
    stage.feed(ids[0], "\x1b]9;Which one?\x07");
    stage.update(|it, window, cx| it.attention_menu(point(px(700.0), px(40.0)), window, cx));
    assert_eq!(stage.menu().len(), 1);
    let line = stage.menu()[0].clone();
    assert!(line.starts_with("tab 1"), "{line}");
    stage.choose(&line);
    assert_eq!(stage.selected(), "tab 1");
}

/// A window is moved by it, and goes on being typed in.
#[gpui::test]
fn the_empty_space_leaves_the_keyboard_where_it_is(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let id = stage.ids()[0];
    let pane = stage.pane(id);
    let has =
        |stage: &mut Stage| stage.cx.update(|window, cx| pane.focus_handle(cx).is_focused(window));
    assert!(has(&mut stage));
    // The strip, and the ground around the cards.
    for (left, top) in [(600.0, 26.0), (880.0, 26.0), (4.0, 300.0), (500.0, 595.0), (300.0, 80.0)] {
        stage.click(point(px(left), px(top)));
        assert!(has(&mut stage), "at {left}, {top}");
    }
}
