use crate::{Aside, Front, Lies};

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
fn it_leaves_the_tab_what_that_needs_or_lies_over_it() {
    let mut aside = Aside::default();
    let lies = |aside: &Aside, room| aside.lies("inbox", room, Front::Keeps(660.0));
    let beside = |width| Lies { width, is_over: false };
    assert_eq!(lies(&aside, 1_400.0), beside(400.0));
    // Less of it first, then over the tab.
    assert_eq!(lies(&aside, 1_020.0), beside(360.0));
    assert_eq!(lies(&aside, 1_000.0), beside(340.0));
    assert_eq!(lies(&aside, 999.0), Lies { width: 400.0, is_over: true });
    assert_eq!(lies(&aside, 200.0), Lies { width: 200.0, is_over: true });
    assert_eq!(lies(&aside, -5.0).width, 0.0);

    // Each is as wide as the person had it, and has that back in a wide window.
    aside.drag("inbox", 700.0, 1_400.0, Front::Keeps(660.0));
    assert_eq!(lies(&aside, 1_100.0), beside(440.0));
    assert_eq!(lies(&aside, 1_400.0), beside(700.0));
    assert_eq!(aside.lies("page", 1_400.0, Front::Keeps(660.0)), beside(400.0));
    aside.drag("inbox", 5_000.0, 1_400.0, Front::Keeps(660.0));
    assert_eq!(aside.wanted["inbox"], 740.0);
    aside.drag("inbox", 10.0, 1_400.0, Front::Keeps(660.0));
    assert_eq!(aside.wanted["inbox"], 340.0);
    aside.reset_width("inbox");
    assert_eq!(aside, Aside::default());
    // A file may say anything.
    aside.wanted.insert("inbox".into(), f32::NAN);
    assert_eq!(lies(&aside, 1_400.0), beside(400.0));
}

#[test]
fn a_page_gets_narrower_and_is_never_covered() {
    let aside = Aside::default();
    let page = Front::Narrows(440.0);
    let lies = |room| aside.lies("inbox", room, page);
    for (room, width) in [(1_400.0, 400.0), (800.0, 360.0), (780.0, 340.0), (500.0, 340.0)] {
        assert_eq!(lies(room), Lies { width, is_over: false }, "{room}");
    }
    assert_eq!((page.has_room(780.0), page.has_room(779.0)), (true, false));
    assert_eq!(lies(200.0).width, 200.0);
}
