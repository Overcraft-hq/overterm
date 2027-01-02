//! A tab whose programs are stopped, as the window has it.

use gpui::{TestAppContext, point, px};
use overterm_layout::{Direction, TabId};

use super::support::Stage;
use crate::suspending::Suspension;

fn menu_of(stage: &mut Stage, tab: TabId) -> Vec<String> {
    let at = stage.name_of(tab);
    stage.update(|it, window, cx| it.tab_menu(tab, at, window, cx));
    stage.menu()
}

fn suspended(stage: &mut Stage) -> Vec<TabId> {
    stage.cx.run_until_parked();
    stage.read(|it, _| it.suspended())
}

#[gpui::test]
fn nobody_hears_what_is_typed_over_it(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    let pane = stage.pane_id(ids[1]);
    stage.update(|it, window, cx| {
        it.split(pane, Some(Direction::Right), window, cx);
        it.go_to_pane(pane, window, cx);
    });
    assert!(menu_of(&mut stage, ids[1]).contains(&"Suspend Tab".to_owned()));
    stage.choose("Suspend Tab");
    assert_eq!(suspended(&mut stage), [ids[1]]);
    assert_eq!(*stage.host.suspended.borrow(), [(true, 2)]);
    let terminal = stage.pane(ids[1]);
    let written = |stage: &mut Stage| stage.cx.update(|_, cx| terminal.read(cx).written());
    let typed = |stage: &mut Stage| {
        let now = stage.read(|it, _| it.panes[&pane].suspension);
        now == Suspension::There { typed: true }
    };
    assert!(!typed(&mut stage));
    stage.cx.simulate_input("rm -rf build");
    stage.cx.simulate_keystrokes("enter");
    assert!(typed(&mut stage));
    assert_eq!(written(&mut stage), b"");
    // The window's own keys go on, and a press on it is nobody's.
    let area = stage.read(|it, _| it.area.get());
    stage.click(area.origin + point(px(60.0), px(120.0)));
    let has = stage.cx.update(|window, cx| window.focused(cx));
    assert_eq!(has, stage.read(|it, _| Some(it.panes[&pane].focus.clone())));
    assert_eq!((written(&mut stage), suspended(&mut stage)), (vec![], vec![ids[1]]));
    // The button by the keyboard: the terminal has that then.
    stage.cx.simulate_keystrokes("tab enter");
    stage
        .cx
        .simulate_event(gpui::KeyUpEvent { keystroke: gpui::Keystroke::parse("enter").unwrap() });
    assert_eq!(suspended(&mut stage), []);
    assert_eq!(*stage.host.suspended.borrow(), [(true, 2), (false, 2)]);
    stage.cx.simulate_keystrokes("x");
    assert_eq!(written(&mut stage), b"x");
}

/// What a write to a cluster or a disk would leave half done: then nothing is,
/// and the window says why.
#[gpui::test]
fn why_it_isnt_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let why = "A terraform write: stopped, it holds its state’s lock.";
    stage.host.stays_up.replace(Some(why.into()));
    stage.update(|it, window, cx| it.toggle_suspended(window, cx));
    let said = ("“tab 1” isn’t suspended".to_owned(), why.to_owned());
    assert_eq!((stage.question(), suspended(&mut stage)), (Some(said), vec![]));
    stage.answer("OK");
    let tab = stage.ids()[0];
    let written = stage.pane(tab);
    stage.cx.simulate_keystrokes("x");
    assert_eq!(stage.cx.update(|_, cx| written.read(cx).written()), b"x");
}

/// They are named and asked about once; the chip has the way back for each.
#[gpui::test]
fn the_others_are_suspended(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    let island = stage.island(&ids[2..3], "shop");
    stage.update(|it, window, cx| it.stash(island, window, cx));
    menu_of(&mut stage, ids[0]);
    stage.choose("Suspend Other Tabs…");
    let (asks, says) = stage.question().unwrap();
    assert_eq!(asks, "Suspend 2 tabs?");
    assert!(says.ends_with(": “tab 2”, “tab 4”."), "{says}");
    stage.answer("Suspend 2 Tabs");
    // Not the one that was put away: what runs there is meant to go on.
    assert_eq!(suspended(&mut stage), [ids[1], ids[3]]);
    assert!(menu_of(&mut stage, ids[0]).contains(&"(Suspend Other Tabs…)".to_owned()));
    stage.cx.simulate_keystrokes("escape");
    stage.update(|it, window, cx| it.suspended_menu(point(px(500.0), px(30.0)), window, cx));
    assert_eq!(stage.menu(), ["Resume “tab 2”", "Resume “tab 4”", "-", "Resume All"]);
    stage.choose("Resume “tab 2”");
    assert_eq!((stage.selected(), suspended(&mut stage)), ("tab 2".into(), vec![ids[3]]));
    // A line for all of a group's tabs isn't kept for it.
    let island = stage.island(&[ids[1], ids[3]], "both");
    let held = stage.read(|it, _| it.reach(island).held.iter().map(|it| it.1).collect::<Vec<_>>());
    assert_eq!(held, ["it is suspended"]);
}

/// One pane of a split, and the tab's Resume is for that one.
#[gpui::test]
fn one_pane_alone(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let pane = stage.pane_id(tab);
    stage.update(|it, window, cx| {
        it.split(pane, Some(Direction::Right), window, cx);
        it.suspend_pane(pane, window, cx);
    });
    assert_eq!(suspended(&mut stage), [tab]);
    let stopped = |stage: &mut Stage| {
        stage.read(|it, _| it.panes.values().filter(|it| it.is_suspended()).count())
    };
    assert_eq!(stopped(&mut stage), 1);
    assert!(stage.read(|it, _| it.panes[&pane].is_suspended()));
    stage.update(|it, window, cx| it.resume(tab, window, cx));
    assert_eq!(stopped(&mut stage), 0);
    assert_eq!(*stage.host.suspended.borrow(), [(true, 1), (false, 1)]);
}
