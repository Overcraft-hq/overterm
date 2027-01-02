use std::path::PathBuf;

use super::*;

#[test]
fn a_new_tab_goes_right_after_the_anchor_and_is_selected() {
    let mut strip = Strip::of("a b");
    let tab = Strip::named("c");
    let anchor = strip.id("a");
    strip.tabs.insert(tab, Some(anchor), None);
    assert_eq!(strip.order(), "a c b");
    assert_eq!(strip.selected(), "c");
}

#[test]
fn closing_the_selected_tab_selects_its_right_neighbour_else_the_left() {
    let mut strip = Strip::of("a b c");
    strip.tabs.select(strip.id("b"));
    for (closed, then) in [("b", "c"), ("c", "a"), ("a", "none")] {
        strip.tabs.remove(strip.id(closed));
        assert_eq!(strip.selected(), then, "after {closed}");
    }
}

#[test]
fn closing_another_tab_keeps_the_selection() {
    let mut strip = Strip::of("a b");
    strip.tabs.select(strip.id("a"));
    strip.tabs.remove(strip.id("b"));
    assert_eq!(strip.selected(), "a");
}

#[test]
fn pinned_tabs_stay_first() {
    let mut strip = Strip::of("a b c");
    strip.tabs.set_pinned(strip.id("c"), true);
    assert_eq!(strip.order(), "c a b");
    strip.tabs.set_pinned(strip.id("b"), true);
    assert_eq!(strip.order(), "c b a", "pinning goes to the end of the pinned ones");
    strip.tabs.set_pinned(strip.id("c"), false);
    assert_eq!(strip.order(), "b c a", "unpinning puts it first after them");
}

#[test]
fn a_new_tab_from_a_pinned_one_lands_after_the_pinned_ones() {
    let mut strip = Strip::of("a b");
    for name in ["a", "b"] {
        strip.tabs.set_pinned(strip.id(name), true);
    }
    let anchor = strip.id("a");
    strip.tabs.insert(Strip::named("new"), Some(anchor), None);
    assert_eq!(strip.order(), "a b new");
}

#[test]
fn moves_stay_in_their_part() {
    let mut strip = Strip::of("p a b");
    let (p, a, b) = (strip.id("p"), strip.id("a"), strip.id("b"));
    strip.tabs.set_pinned(p, true);
    strip.tabs.move_by(a, -5);
    assert_eq!(strip.order(), "p a b", "no unpinned tab among the pinned ones");
    strip.tabs.move_by(a, 1);
    assert_eq!(strip.order(), "p b a");
    strip.tabs.move_by(p, 3);
    assert_eq!(strip.order(), "p b a");
    strip.tabs.move_to(a, p);
    assert_eq!(strip.order(), "p b a", "nor by a drag");
    strip.tabs.move_to(a, b);
    assert_eq!(strip.order(), "p a b");
}

/// Swift moved it by one place of the list, which was into the island, and out
/// of it again at the next look: the key did nothing.
#[test]
fn moving_a_loose_tab_steps_over_an_island() {
    let mut strip = Strip::of("x a b c y");
    strip.group("a b c", "work");
    let x = strip.id("x");
    strip.tabs.move_by(x, 1);
    assert_eq!(strip.islands(), "[work: a b c] x y");
    strip.tabs.move_by(x, -1);
    assert_eq!(strip.islands(), "x [work: a b c] y");
    strip.tabs.move_by(strip.id("a"), 9);
    assert_eq!(strip.islands(), "x [work: b c a] y", "one of its own stays in it");
    strip.tabs.move_by(strip.id("a"), -9);
    assert_eq!(strip.islands(), "x [work: a b c] y");
}

#[test]
fn a_dragged_tab_goes_after_the_middles_it_passed() {
    let mut strip = Strip::of("a b c");
    strip.lay_out();
    let c = strip.id("c");
    let mut drag = |at: f32| {
        strip.tabs.drag_move(c, at, &strip.frames);
        strip.order()
    };
    assert_eq!(drag(20.0), "c a b", "left of a's middle: first");
    // The strip says where things are a moment late: the same pointer again.
    assert_eq!(drag(20.0), "c a b");
    assert_eq!(drag(30.0), "c a b", "no swinging back on old frames");
    assert_eq!(drag(170.0), "a b c", "past b's middle: last");
}

#[test]
fn a_dragged_tab_stays_in_its_part() {
    let mut strip = Strip::of("p a");
    strip.tabs.set_pinned(strip.id("p"), true);
    strip.lay_out();
    strip.drag("a", 0.0);
    assert_eq!(strip.order(), "p a", "it stops after the pinned ones");
    strip.drag("p", 1000.0);
    assert_eq!(strip.order(), "p a");
}

#[test]
fn next_goes_around_and_a_number_past_the_end_is_the_last() {
    let mut strip = Strip::of("a b");
    strip.tabs.select_adjacent(1);
    assert_eq!(strip.selected(), "a", "past the end");
    strip.tabs.select_adjacent(-1);
    assert_eq!(strip.selected(), "b", "past the start");
    strip.tabs.select_drawn(0);
    assert_eq!(strip.selected(), "a");
    strip.tabs.select_drawn(9);
    assert_eq!(strip.selected(), "b");
}

#[test]
fn selecting_the_selected_tab_changes_nothing() {
    let mut strip = Strip::of("a b");
    let (a, b) = (strip.id("a"), strip.id("b"));
    assert!(!strip.tabs.select(b), "whoever gives it the keyboard would end a rename");
    assert!(strip.tabs.select(a));
    let gone = strip.tabs.remove(b).unwrap().id;
    assert!(!strip.tabs.select(gone));
    assert_eq!(strip.selected(), "a");
}

#[test]
fn several_are_marked_and_the_selected_one_is_always_among_them() {
    let mut strip = Strip::of("a b c");
    let (a, c) = (strip.id("a"), strip.id("c"));
    assert_eq!(strip.tabs.chosen(), [c]);
    strip.tabs.toggle_mark(a);
    strip.tabs.toggle_mark(c);
    assert!(!strip.tabs.is_marked(c), "the selected one can't be marked or unmarked");
    assert_eq!(strip.tabs.chosen(), [a, c], "in the strip's order");
    strip.tabs.toggle_mark(a);
    assert_eq!(strip.tabs.chosen(), [c]);
    strip.tabs.toggle_mark(a);
    strip.tabs.select(strip.id("b"));
    assert_eq!(strip.tabs.chosen(), [strip.id("b")], "a plain press starts anew");
}

#[test]
fn the_title_follows_the_shell_unless_the_tab_was_named() {
    let mut tab = Tab::new(PaneId::new(), Some(PathBuf::from("/tmp/project")));
    assert_eq!(tab.title(), "project", "it starts as its folder's name");
    tab.shell_title = "vim main.go".into();
    assert_eq!(tab.title(), "vim main.go");
    tab.custom_title = Some("feat/x".into());
    assert_eq!(tab.title(), "feat/x", "a name is never shortened");
    tab.custom_title = None;
    assert_eq!(tab.title(), "vim main.go");
    tab.shell_title = "/Users/me/Documents/m1".into();
    assert_eq!(tab.title(), "m1");
    assert_eq!(Tab::new(PaneId::new(), None).title(), "Terminal");
}

#[test]
fn a_title_that_is_only_a_path_is_cut_to_its_folder() {
    assert_eq!(shortened("/Users/me/Documents/m1"), "m1");
    assert_eq!(shortened("~/Documents/opensource/terminus"), "terminus");
    assert_eq!(shortened("src/app/"), "app");
    assert_eq!(shortened("/Users/me/Documents/m1//"), "m1");
    assert_eq!(shortened(r"C:\Users\me\shop"), "shop");
    assert_eq!(shortened(r"\\server\share\shop\"), "shop");
}

#[test]
fn anything_that_is_not_only_a_path_is_left_alone() {
    for title in ["pnpm dev", "nvim src/main.rs", "claude", "~", "", "/", r"a\b", "//"] {
        assert_eq!(shortened(title), title);
    }
}

#[test]
fn a_rename_to_nothing_or_to_the_shells_title_goes_back_to_the_shell() {
    let named = |draft| custom_title(draft, "~/src/shop");
    assert_eq!(named("  logs "), Some("logs".into()));
    assert_eq!(named("   "), None);
    assert_eq!(named("~/src/shop"), None);
    assert_eq!(named("shop"), None, "the title as it was shown, committed untouched");
}

#[test]
fn a_tab_is_found_by_its_pane_while_it_closes_too() {
    let mut strip = Strip::of("a b");
    let (a, b) = (strip.id("a"), strip.id("b"));
    let pane = strip.tabs.get(a).unwrap().focused;
    assert_eq!(strip.tabs.of_pane(pane).map(|it| it.id), Some(a));
    strip.tabs.withdraw(a, std::time::Instant::now());
    assert_eq!(strip.tabs.of_pane(pane).map(|it| it.id), Some(a));
    assert!(strip.tabs.get(a).is_none() && strip.tabs.live_mut(a).is_some());
    assert_eq!(strip.tabs.selected_id(), Some(b));
}
