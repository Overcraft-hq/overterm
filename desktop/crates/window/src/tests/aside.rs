//! The place at the right of the window.

use gpui::{TestAppContext, point, px, size};

use super::support::{BOARDS, RIGHT, Scripted, Stage};
use crate::About;
use crate::commands::{NextColumn, PreviousColumn};

/// A terminal and a view beside it have room here, whatever the system's font:
/// eighty letters aren't as wide on each.
const WIDE: f32 = 1_800.0;

fn stage(cx: &mut TestAppContext) -> Stage {
    let host = Scripted::colored(true);
    host.boards.set(&RIGHT);
    let mut stage = Stage::with(host, cx, 1);
    stage.host.told.borrow_mut().clear();
    wide(WIDE, &mut stage);
    stage
}

fn wide(width: f32, stage: &mut Stage) {
    stage.cx.simulate_resize(size(px(width), px(700.0)));
    stage.cx.run_until_parked();
}

fn at_right(stage: &mut Stage) -> Option<&'static str> {
    stage.cx.run_until_parked();
    stage.read(|it, _| it.shown_aside().map(|it| it.about().id))
}

/// Where the tab's panes end, and how the place lies.
fn lies(stage: &mut Stage) -> (f32, Option<(f32, bool)>) {
    let root = stage.window.clone();
    stage.cx.update(|window, cx| {
        let it = root.read(cx);
        let lies = it.aside_lies(window, cx).map(|it| (it.1.width, it.1.is_over));
        (f32::from(it.area.get().right()), lies)
    })
}

// With Shift a keyboard says the sign, not the digit under it.
const INBOX: &str = if cfg!(target_os = "macos") { "alt-cmd-2" } else { "ctrl-@" };
const CHANGES: &str = if cfg!(target_os = "macos") { "alt-cmd-3" } else { "ctrl-#" };

#[gpui::test]
fn one_takes_the_place_and_gives_it_back(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    let told = |stage: &mut Stage| std::mem::take(&mut *stage.host.told.borrow_mut());
    stage.note("/work/shop/a.rs");
    assert_eq!((at_right(&mut stage), told(&mut stage)), (None, vec!["one shop a.rs".into()]));
    stage.cx.simulate_keystrokes(INBOX);
    assert_eq!((at_right(&mut stage), stage.keyboard()), (Some("inbox"), "inbox"));
    assert_eq!(told(&mut stage), ["inbox shop a.rs", "inbox shown"]);
    stage.cx.simulate_keystrokes(CHANGES);
    assert_eq!((at_right(&mut stage), stage.keyboard()), (Some("changes"), "changes"));
    // The one under it reads nothing.
    assert_eq!(told(&mut stage), ["inbox gone", "changes shop a.rs", "changes shown"]);
    // From inside the key closes it. The person looked at that one, not at the
    // other: the keyboard is the tab's.
    stage.cx.simulate_keystrokes(CHANGES);
    assert_eq!((at_right(&mut stage), stage.keyboard()), (Some("inbox"), "tab"));
    // As the view's own × does.
    stage.update(|it, window, cx| it.close_aside("inbox", window, cx));
    assert_eq!((at_right(&mut stage), stage.keyboard()), (None, "tab"));
    // And a feature brings its view without the keyboard; one that isn't there
    // is none.
    stage.update(|it, window, cx| it.show_aside("changes", window, cx));
    assert_eq!((at_right(&mut stage), stage.keyboard()), (Some("changes"), "tab"));
    stage.update(|it, window, cx| it.show_aside("one", window, cx));
    assert_eq!(at_right(&mut stage), Some("changes"));
    let kept = stage.host.aside.borrow().stands.clone();
    assert_eq!(kept, ["changes"]);
}

/// Its button in the strip, by the pointer.
#[gpui::test]
fn each_has_a_button_at_the_strips_end(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    let button = |id: &'static str, stage: &mut Stage| {
        let at = stage.cx.debug_bounds(id).unwrap_or_else(|| panic!("no button {id}"));
        stage.click(at.center());
        at_right(stage)
    };
    assert_eq!(button("aside inbox", &mut stage), Some("inbox"));
    assert_eq!(stage.keyboard(), "tab");
    assert_eq!(button("aside changes", &mut stage), Some("changes"));
    assert_eq!(button("aside changes", &mut stage), Some("inbox"));
    assert_eq!(button("aside inbox", &mut stage), None);
}

#[gpui::test]
fn the_terminal_keeps_eighty_columns(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    let tab = stage.ids()[0];
    let pane = stage.pane(tab);
    let columns = |stage: &mut Stage| {
        stage.cx.run_until_parked();
        stage.cx.update(|_, cx| pane.read(cx).grid().cols)
    };
    let alone = columns(&mut stage);
    let whole = lies(&mut stage).0;
    stage.update(|it, window, cx| it.show_aside("inbox", window, cx));
    let beside = columns(&mut stage);
    assert_eq!(lies(&mut stage), (whole - 410.0, Some((400.0, false))));
    assert!((80..alone).contains(&beside), "{beside} of {alone}");
    // The window gets narrower: the view first, down to its least, and the
    // terminal never has less than it needs, while they are beside each other.
    let (mut before, mut was_over) = (400.0, false);
    for width in (600..1_700).rev().step_by(25) {
        wide(width as f32, &mut stage);
        let (_, Some((view, is_over))) = lies(&mut stage) else { panic!() };
        if is_over {
            was_over = true;
        } else {
            let columns = columns(&mut stage);
            assert!(!was_over && view <= before, "at {width}: {view}, before {before}");
            assert!(columns >= 80, "at {width}: {columns} beside {view}");
            before = view;
        }
    }
    assert!(was_over && before < 370.0);
    // Then it lies over the terminal, whose size is that of the window alone.
    let over = columns(&mut stage);
    stage.update(|it, window, cx| it.close_aside("inbox", window, cx));
    assert_eq!(columns(&mut stage), over);
    // A press on it is none on the terminal under it.
    stage.update(|it, window, cx| it.show_aside("inbox", window, cx));
    stage.cx.run_until_parked();
    let written = stage.cx.update(|_, cx| pane.read(cx).written().len());
    stage.click(point(px(560.0), px(300.0)));
    assert_eq!(stage.cx.update(|_, cx| pane.read(cx).written().len()), written);
}

/// A page beside a view gets narrower and has nothing over it. Where there is no room
/// for both the one that came last stays, and nothing is left under it.
#[gpui::test]
fn a_page_is_never_covered(cx: &mut TestAppContext) {
    static BOTH: [About; 3] = [BOARDS[2], RIGHT[1], RIGHT[2]];
    let host = Scripted::colored(true);
    host.boards.set(&BOTH);
    let mut stage = Stage::with(host, cx, 1);
    let shown = |stage: &mut Stage| {
        let right = at_right(stage);
        (stage.read(|it, _| it.page), right)
    };
    let page = |stage: &mut Stage| {
        stage.update(|it, window, cx| it.show_page("page", window, cx).unwrap());
    };
    let inbox = |stage: &mut Stage| {
        stage.update(|it, window, cx| it.show_aside("inbox", window, cx));
    };
    wide(1_100.0, &mut stage);
    page(&mut stage);
    inbox(&mut stage);
    assert_eq!(shown(&mut stage), (Some("page"), Some("inbox")));
    assert_eq!(lies(&mut stage).1, Some((400.0, false)));
    // A terminal has no room beside it any more where a page still has.
    wide(900.0, &mut stage);
    assert_eq!(shown(&mut stage), (Some("page"), Some("inbox")));
    assert!(lies(&mut stage).1.is_some_and(|it| !it.1));
    stage.update(|it, window, cx| it.set_page(None, window, cx));
    assert!(lies(&mut stage).1.is_some_and(|it| it.1));
    page(&mut stage);
    // Made narrower, both stay, and still nothing is covered.
    wide(700.0, &mut stage);
    assert_eq!(shown(&mut stage), (Some("page"), Some("inbox")));
    assert_eq!(lies(&mut stage).1, Some((340.0, false)));
    stage.update(|it, window, cx| it.close_aside("inbox", window, cx));
    inbox(&mut stage);
    assert_eq!(shown(&mut stage), (None, Some("inbox")));
    page(&mut stage);
    assert_eq!((shown(&mut stage), stage.keyboard()), ((Some("page"), None), "page"));
}

#[gpui::test]
fn its_edge_is_dragged(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.update(|it, window, cx| it.show_aside("inbox", window, cx));
    let width = |stage: &mut Stage| {
        stage.cx.run_until_parked();
        lies(stage).1.unwrap().0
    };
    let edge = |width: f32| point(px(WIDE - 10.0 - width - 5.0), px(300.0));
    assert_eq!(width(&mut stage), 400.0);
    stage.press(edge(400.0), 1);
    stage.move_to(edge(450.0));
    assert_eq!(width(&mut stage), 450.0);
    // Not before it is let go of.
    assert!(stage.host.aside.borrow().wanted.is_empty());
    stage.release(edge(450.0), 1);
    assert_eq!(stage.host.aside.borrow().wanted["inbox"], 450.0);
    stage.press(edge(450.0), 2);
    stage.release(edge(450.0), 2);
    assert_eq!(width(&mut stage), 400.0);
}

#[gpui::test]
fn the_keyboard_goes_round_the_columns(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    let next = |stage: &mut Stage| {
        stage.cx.dispatch_action(NextColumn);
        stage.keyboard()
    };
    assert_eq!([(); 3].map(|()| next(&mut stage)), ["one", "tab", "one"]);
    next(&mut stage);
    stage.update(|it, window, cx| it.show_aside("inbox", window, cx));
    assert_eq!([(); 4].map(|()| next(&mut stage)), ["inbox", "one", "tab", "inbox"]);
    stage.cx.dispatch_action(PreviousColumn);
    assert_eq!(stage.keyboard(), "tab");
}

/// As it was left; the keyboard is the tab's all the same.
#[gpui::test]
fn a_new_window_has_it_too(cx: &mut TestAppContext) {
    let host = Scripted::colored(true);
    host.boards.set(&RIGHT);
    host.aside.borrow_mut().show("inbox");
    let mut stage = Stage::with(host, cx, 1);
    assert_eq!((at_right(&mut stage), stage.keyboard()), (Some("inbox"), "tab"));
    assert!(stage.host.told.borrow().contains(&"inbox shown".to_owned()));
}
