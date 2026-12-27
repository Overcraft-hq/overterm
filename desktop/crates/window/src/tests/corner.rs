//! What is said in the window's corner.

use std::time::Duration;

use gpui::{Pixels, Point, TestAppContext, point, px};
use overterm_layout::Rect;

use super::support::Stage;
use crate::{Corner, CornerId};

fn say(stage: &mut Stage, words: &str, opens: Option<&'static str>) -> CornerId {
    let words = words.to_owned();
    stage.update(|it, window, cx| {
        let corner = Corner {
            title: "api — Claude".into(),
            words: words.into(),
            open: opens.map(|_| "Open".into()),
        };
        it.show_corner(
            corner,
            move |it, window, cx| {
                it.open_file(opens.unwrap().as_ref(), window, cx);
            },
            window,
            cx,
        )
    })
}

fn place(stage: &mut Stage) -> Option<Rect> {
    // It is measured by one frame, and lies there in the next.
    for _ in 0..2 {
        stage.cx.update(|window, _| window.refresh());
        stage.cx.run_until_parked();
    }
    stage.read(|it, _| it.corner_place())
}

fn pass(seconds: u64, stage: &mut Stage) {
    stage.cx.executor().advance_clock(Duration::from_secs(seconds));
    stage.cx.run_until_parked();
}

/// So far from its upper right corner.
fn inside(place: Rect, left: f32, down: f32) -> Point<Pixels> {
    point(px(place.x + place.width - left), px(place.y + down))
}

#[gpui::test]
fn it_is_there_for_a_moment_and_the_newest_alone(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    assert_eq!(place(&mut stage), None);
    say(&mut stage, "one", None);
    pass(8, &mut stage);
    say(&mut stage, "two", None);
    pass(8, &mut stage);
    assert_eq!(stage.read(|it, _| it.corner_words()), Some("two".into()));
    pass(5, &mut stage);
    assert_eq!(place(&mut stage), None);
    // Not while the pointer is on it, and a little longer after that.
    say(&mut stage, "three", None);
    let at = inside(place(&mut stage).unwrap(), 150.0, 20.0);
    stage.move_to(at);
    pass(60, &mut stage);
    assert!(place(&mut stage).is_some());
    stage.move_to(point(px(20.0), px(400.0)));
    pass(2, &mut stage);
    assert!(place(&mut stage).is_some());
    pass(2, &mut stage);
    assert_eq!(place(&mut stage), None);
    // Or as somebody says.
    let four = say(&mut stage, "four", None);
    let five = say(&mut stage, "five", None);
    // Another says something by now: that stays.
    stage.update(|it, window, cx| it.hide_corner(four, window, cx));
    assert_eq!(stage.read(|it, _| it.corner_words()), Some("five".into()));
    stage.update(|it, window, cx| it.hide_corner(five, window, cx));
    assert_eq!(place(&mut stage), None);
}

#[gpui::test]
fn it_never_has_the_keyboard(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let id = stage.ids()[0];
    let pane = stage.pane(id);
    let typed = |stage: &mut Stage, key: &'static str| {
        stage.cx.simulate_keystrokes(key);
        stage.cx.update(|_, cx| pane.read(cx).written().ends_with(key.as_bytes()))
    };
    say(&mut stage, "May I run the tests?", Some("/work/a.rs"));
    assert!(typed(&mut stage, "a"));
    let at = place(&mut stage).unwrap();
    // On its words: nothing happens, and nothing under it hears of it.
    stage.click(inside(at, 200.0, 20.0));
    assert!(typed(&mut stage, "b") && place(&mut stage).is_some());
    // The ×.
    stage.click(inside(at, 21.0, 19.0));
    assert!(place(&mut stage).is_none() && typed(&mut stage, "c"));
    assert_eq!(stage.titles().len(), 1);
    say(&mut stage, "May I run the tests?", Some("/work/a.rs"));
    let at = place(&mut stage).unwrap();
    stage.click(inside(at, 62.0, 22.0));
    assert_eq!((stage.selected(), place(&mut stage)), ("a.rs".into(), None));
}

/// The cursor's row and the find bar stay free.
#[gpui::test]
fn it_lies_over_nothing_that_is_typed_into(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let id = stage.ids()[0];
    let pane = stage.pane(id);
    let clear = |stage: &mut Stage| {
        let place = place(stage).unwrap();
        let typed = stage.cx.update(|_, cx| pane.read(cx).typing_places(cx));
        for at in &typed {
            let (top, bottom): (f32, f32) = (at.top().into(), at.bottom().into());
            assert!(bottom <= place.y || top >= place.y + place.height, "{at:?} {place:?}");
        }
        (typed.len(), place.y)
    };
    // The prompt is in the first row.
    let first = say(&mut stage, "words", None);
    let (count, below) = clear(&mut stage);
    assert_eq!(count, 1);
    stage.update(|it, window, cx| it.hide_corner(first, window, cx));
    stage.feed(id, &"line\r\n".repeat(30));
    say(&mut stage, "words", None);
    let (_, top) = clear(&mut stage);
    assert!(top < below, "it isn't in the corner: {top}, {below}");
    // A find bar opens where it lies: it goes out of its way.
    stage.cx.dispatch_action(overterm_field::edit::Find);
    stage.cx.simulate_input("line");
    let (count, under) = clear(&mut stage);
    assert_eq!(count, 2);
    assert!(under > top);
    // And stays there when that is closed.
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(clear(&mut stage), (1, under));
}
