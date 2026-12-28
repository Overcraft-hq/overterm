use crate::{Aside, Front};

const VIEWS: [&str; 3] = ["inbox", "changes", "page"];

#[test]
fn what_goes_gives_the_place_back() {
    let mut aside = Aside::default();
    assert_eq!(aside.shown(&VIEWS), None);
    let steps = [
        ("inbox", Some("inbox")),
        ("changes", Some("changes")),
        ("page", Some("page")),
        // It stood there before: it isn't there twice.
        ("inbox", Some("inbox")),
        ("inbox", Some("page")),
        ("page", Some("changes")),
        ("changes", None),
    ];
    for (pressed, shown) in steps {
        aside.press(pressed, &VIEWS);
        assert_eq!(aside.shown(&VIEWS), shown, "after {pressed}");
    }
    // One that goes from under another takes nothing with it.
    aside.show("inbox");
    aside.show("page");
    aside.close("inbox");
    assert_eq!(aside.shown(&VIEWS), Some("page"));
    aside.close("page");
    assert_eq!(aside.shown(&VIEWS), None);
}

#[test]
fn its_key_closes_it_only_from_inside() {
    let mut aside = Aside::default();
    for (has_keyboard, shown) in [(false, Some("inbox")), (false, Some("inbox")), (true, None)] {
        aside.key("inbox", has_keyboard, &VIEWS);
        assert_eq!(aside.shown(&VIEWS), shown);
    }
}

/// It was there in another version of the app, or is switched off.
#[test]
fn one_that_isnt_there_any_more_is_passed_over() {
    let mut aside = Aside::default();
    aside.show("inbox");
    aside.show("gone");
    assert_eq!(aside.shown(&VIEWS), Some("inbox"));
    assert_eq!(aside.shown(&VIEWS[1..]), None);
}

#[test]
fn it_gets_narrower_first_and_then_what_is_in_front() {
    let mut aside = Aside::default();
    let terminal = Front { wants: 660.0, least: 440.0 };
    let width = |aside: &Aside, room| aside.width("inbox", room, terminal);
    assert_eq!(width(&aside, 1_400.0), 400.0);
    assert_eq!(width(&aside, 1_020.0), 360.0);
    // From here on the terminal gives way.
    for room in [1_000.0, 900.0, 780.0] {
        assert_eq!((width(&aside, room), terminal.has_room(room)), (340.0, true), "{room}");
    }
    // No room for both: a half each, and neither is gone or under the other.
    assert!(!terminal.has_room(779.0));
    for (room, wide) in [(779.0, 340.0), (600.0, 300.0), (200.0, 100.0), (0.0, 0.0), (-5.0, 0.0)] {
        assert_eq!(width(&aside, room), wide, "{room}");
    }

    // Each is as wide as the person had it, and has that back in a wide window.
    aside.drag("inbox", 700.0, 1_400.0, terminal);
    assert_eq!(width(&aside, 1_100.0), 440.0);
    assert_eq!(width(&aside, 1_400.0), 700.0);
    assert_eq!(aside.width("page", 1_400.0, terminal), 400.0);
    aside.drag("inbox", 5_000.0, 1_400.0, terminal);
    assert_eq!(aside.wanted["inbox"], 740.0);
    for room in [1_400.0, 500.0] {
        aside.drag("inbox", 10.0, room, terminal);
        assert_eq!(aside.wanted["inbox"], 340.0);
    }
    aside.reset_width("inbox");
    assert_eq!(aside, Aside::default());
    // A file may say anything.
    aside.wanted.insert("inbox".into(), f32::NAN);
    assert_eq!(width(&aside, 1_400.0), 400.0);
}

#[test]
fn a_page_needs_no_more_than_its_least() {
    let aside = Aside::default();
    let page = Front { wants: 440.0, least: 440.0 };
    for (room, width) in [(1_400.0, 400.0), (800.0, 360.0), (780.0, 340.0), (500.0, 250.0)] {
        assert_eq!(aside.width("inbox", room, page), width, "{room}");
    }
}
