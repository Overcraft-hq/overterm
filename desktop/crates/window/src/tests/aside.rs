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

/// Where the tab's panes end, and how wide the place is.
fn lies(stage: &mut Stage) -> (f32, Option<f32>) {
    let root = stage.window.clone();
    stage.cx.update(|window, cx| {
        let it = root.read(cx);
        (f32::from(it.area.get().right()), it.aside_width(window, cx).map(|it| it.1))
    })
}

/// The panel in the sidebar, the page, the view at the right.
fn shown(stage: &mut Stage) -> [Option<&'static str>; 3] {
    let right = at_right(stage);
    stage.read(|it, _| [it.shown_panel().map(|it| it.about().id), it.page, right])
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

/// The view first, down to its least, then the terminal: one is never over the other.
#[gpui::test]
fn a_terminal_gets_narrower_after_the_view(cx: &mut TestAppContext) {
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
    assert_eq!(lies(&mut stage), (whole - 410.0, Some(400.0)));
    assert!((80..alone).contains(&beside), "{beside} of {alone}");
    let (mut before, mut was_narrow) = (400.0, false);
    for width in (480..1_700).rev().step_by(20) {
        wide(width as f32, &mut stage);
        let columns = columns(&mut stage);
        let (end, Some(view)) = lies(&mut stage) else { panic!() };
        // To the pixel: a view a column's width wide may end in a fraction of one.
        let wanted = width as f32 - 20.0 - view;
        assert!((end - wanted).abs() <= 0.5, "at {width}: {end}, not {wanted}");
        assert!(view <= before, "at {width}: {view}, before {before}");
        // It has its eighty columns until the view can't give any more.
        assert!(columns >= 80 || view <= 340.0, "at {width}: {columns} beside {view}");
        was_narrow |= columns < 80 && view == 340.0;
        before = view;
    }
    assert!(was_narrow && before < 340.0);
    // Nothing was closed by that: as wide as before, all is as before.
    wide(WIDE, &mut stage);
    assert_eq!((columns(&mut stage), lies(&mut stage).1), (beside, Some(400.0)));
}

/// Where there is no room for the sidebar's panel, the terminal and the view, the one of the
/// two that came last closes the other.
#[gpui::test]
fn a_panel_and_a_view_close_each_other(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    let inbox = |stage: &mut Stage| {
        stage.update(|it, window, cx| it.show_aside("inbox", window, cx));
    };
    wide(1_100.0, &mut stage);
    inbox(&mut stage);
    assert_eq!(shown(&mut stage), [Some("one"), None, Some("inbox")]);
    // By the window's edge none closes.
    wide(900.0, &mut stage);
    assert_eq!(shown(&mut stage), [Some("one"), None, Some("inbox")]);
    stage.update(|it, window, cx| it.close_aside("inbox", window, cx));
    // From inside the panel: the keyboard isn't left in what is gone.
    stage.cx.dispatch_action(NextColumn);
    stage.cx.dispatch_action(NextColumn);
    stage.update(|it, window, cx| it.focus_sidebar(window, cx));
    inbox(&mut stage);
    assert_eq!(shown(&mut stage), [None, None, Some("inbox")]);
    assert_eq!(stage.keyboard(), "tab");
    // The rail is there still, and its icon brings the panel.
    assert_eq!(stage.read(|it, _| it.has_sidebar()), (true, true));
    stage.update(|it, window, cx| it.press_icon("one", window, cx));
    assert_eq!(shown(&mut stage), [Some("one"), None, None]);
    // With room for all three none closes.
    wide(WIDE, &mut stage);
    inbox(&mut stage);
    assert_eq!(shown(&mut stage), [Some("one"), None, Some("inbox")]);
}

/// A view the sidebar's panel opened for one of its rows keeps the panel beside it, however
/// tight: its row says what the view shows. Another panel's ask closes it as ever.
#[gpui::test]
fn a_panel_stays_beside_the_view_it_opened(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    wide(900.0, &mut stage);
    assert_eq!(shown(&mut stage), [Some("one"), None, None]);
    stage.update(|it, window, cx| it.show_aside_from("two", "inbox", window, cx));
    assert_eq!(shown(&mut stage), [None, None, Some("inbox")]);
    stage.update(|it, window, cx| it.press_icon("one", window, cx));
    assert_eq!(shown(&mut stage), [Some("one"), None, None]);
    stage.update(|it, window, cx| it.show_aside_from("one", "inbox", window, cx));
    assert_eq!(shown(&mut stage), [Some("one"), None, Some("inbox")]);
}

/// A page and a view: where there is no room for both, the one that came last stays.
#[gpui::test]
fn a_page_is_never_covered(cx: &mut TestAppContext) {
    static BOTH: [About; 3] = [BOARDS[2], RIGHT[1], RIGHT[2]];
    let host = Scripted::colored(true);
    host.boards.set(&BOTH);
    let mut stage = Stage::with(host, cx, 1);
    let page = |stage: &mut Stage| {
        stage.update(|it, window, cx| it.show_page("page", window, cx).unwrap());
    };
    let inbox = |stage: &mut Stage| {
        stage.update(|it, window, cx| it.show_aside("inbox", window, cx));
    };
    wide(1_100.0, &mut stage);
    page(&mut stage);
    inbox(&mut stage);
    assert_eq!(shown(&mut stage), [None, Some("page"), Some("inbox")]);
    assert_eq!(lies(&mut stage).1, Some(400.0));
    // Made narrower both stay, side by side.
    wide(900.0, &mut stage);
    assert_eq!(shown(&mut stage), [None, Some("page"), Some("inbox")]);
    wide(700.0, &mut stage);
    assert_eq!(shown(&mut stage), [None, Some("page"), Some("inbox")]);
    assert_eq!(lies(&mut stage).1, Some(308.0));
    stage.update(|it, window, cx| it.close_aside("inbox", window, cx));
    inbox(&mut stage);
    assert_eq!(shown(&mut stage), [None, None, Some("inbox")]);
    page(&mut stage);
    assert_eq!(shown(&mut stage), [None, Some("page"), None]);
    assert_eq!(stage.keyboard(), "page");
}

#[gpui::test]
fn its_edge_is_dragged(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.update(|it, window, cx| it.show_aside("inbox", window, cx));
    let width = |stage: &mut Stage| {
        stage.cx.run_until_parked();
        lies(stage).1.unwrap()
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
