//! A tab dragged out of the strip and onto a pane.

use gpui::{Pixels, Point, TestAppContext, point};
use overterm_layout::{Direction, PaneId, TabId, Zone};

use super::support::Stage;

/// So far into the panes of the tab in front, of their width and height.
fn over(stage: &mut Stage, x: f32, y: f32) -> Point<Pixels> {
    let area = stage.read(|it, _| it.area.get());
    area.origin + point(area.size.width * x, area.size.height * y)
}

/// Takes hold of a tab and carries it there.
fn carry(stage: &mut Stage, tab: TabId, to: (f32, f32)) {
    let from = stage.name_of(tab);
    stage.press(from, 1);
    stage.move_to(from + point(gpui::px(8.0), gpui::px(0.0)));
    let at = over(stage, to.0, to.1);
    stage.move_to(at);
}

fn chosen(stage: &mut Stage) -> Option<Zone> {
    stage.read(|it, _| it.dropping.as_ref().map(|it| it.zone()))
}

fn panes(stage: &mut Stage, tab: TabId) -> Vec<PaneId> {
    stage.read(|it, _| it.tabs.get(tab).unwrap().panes.leaves())
}

#[gpui::test]
fn a_running_tab_becomes_a_pane(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let [one, two] = stage.ids()[..] else { panic!() };
    let (first, second) = (stage.pane_id(one), stage.pane_id(two));
    let terminal = stage.pane(one);
    carry(&mut stage, one, (0.5, 0.2));
    // The tab one looked at is there to be dropped onto.
    assert_eq!((stage.selected(), chosen(&mut stage)), ("tab 2".into(), Some(Zone::Up)));
    // Over the pane's bar too, once it is there.
    let at = over(&mut stage, 0.5, 0.01);
    stage.move_to(at);
    assert_eq!(chosen(&mut stage), Some(Zone::Up));
    let at = over(&mut stage, 0.95, 0.5);
    stage.move_to(at);
    assert_eq!(chosen(&mut stage), Some(Zone::Right));
    assert_eq!(stage.titles().len(), 2, "nothing is done yet");
    let at = over(&mut stage, 0.05, 0.5);
    stage.move_to(at);
    stage.release(at, 1);
    assert_eq!(stage.ids(), [two]);
    assert_eq!(panes(&mut stage, two), [first, second]);
    // The same terminal, with the keyboard.
    stage.cx.simulate_keystrokes("x");
    assert!(stage.cx.update(|_, cx| terminal.read(cx).written().ends_with(b"x")));
    assert_eq!((stage.selected(), chosen(&mut stage)), ("tab 1".into(), None));
}

/// With all its panes, and a name given by hand is a pane's then.
#[gpui::test]
fn a_whole_tab_and_a_name(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.update(|it, window, cx| {
        it.change(ids[1], |tab| tab.custom_title = Some("server".into()), window, cx);
        let pane = it.tabs.get(ids[0]).unwrap().focused;
        it.go_to(ids[0], window, cx);
        it.split(pane, Some(Direction::Down), window, cx);
        it.go_to(ids[2], window, cx);
    });
    let server = stage.pane_id(ids[1]);
    carry(&mut stage, ids[1], (0.5, 0.5));
    assert_eq!(chosen(&mut stage), Some(Zone::Into));
    let at = over(&mut stage, 0.5, 0.5);
    stage.release(at, 1);
    assert_eq!(stage.read(|it, _| it.panes[&server].name.clone()).as_deref(), Some("server"));
    assert_eq!(panes(&mut stage, ids[2]).len(), 2);
    // Onto the lower half of the right one.
    let two = panes(&mut stage, ids[0]);
    carry(&mut stage, ids[0], (0.75, 0.95));
    let at = over(&mut stage, 0.75, 0.95);
    stage.release(at, 1);
    let all = panes(&mut stage, ids[2]);
    assert_eq!((stage.ids(), &all[2..]), (vec![ids[2]], &two[..]));
}

#[gpui::test]
fn it_can_be_thought_better_of(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let [one, two] = stage.ids()[..] else { panic!() };
    let terminal = stage.pane(two);
    // Back into the strip: a drag along that again.
    carry(&mut stage, one, (0.5, 0.5));
    let back = stage.name_of(one);
    stage.move_to(back);
    assert_eq!((stage.selected(), chosen(&mut stage)), ("tab 1".into(), None));
    stage.release(back, 1);
    assert_eq!(stage.ids(), [one, two]);
    // Esc, which the program doesn't hear of.
    stage.update(|it, window, cx| it.go_to(two, window, cx));
    carry(&mut stage, one, (0.5, 0.5));
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(chosen(&mut stage), None);
    let at = over(&mut stage, 0.5, 0.5);
    stage.move_to(at);
    stage.release(at, 1);
    assert_eq!((stage.ids(), stage.selected()), (vec![one, two], "tab 2".into()));
    assert!(!stage.cx.update(|_, cx| terminal.read(cx).written().contains(&0x1b)));
    // The tab in front has nothing else to be dropped onto.
    carry(&mut stage, two, (0.5, 0.5));
    assert_eq!(chosen(&mut stage), None);
    let at = over(&mut stage, 0.5, 0.5);
    stage.release(at, 1);
    assert_eq!(stage.ids().len(), 2);
}

/// Of one that is zoomed, the pane that is seen.
#[gpui::test]
fn onto_a_pane_that_is_alone(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let [one, two] = stage.ids()[..] else { panic!() };
    let (first, second) = (stage.pane_id(one), stage.pane_id(two));
    stage.update(|it, window, cx| {
        it.split(second, Some(Direction::Right), window, cx);
        it.go_to_pane(second, window, cx);
        it.tabs.get_mut(two).unwrap().toggle_zoom(second);
    });
    // On the right, where the other one is while both are seen.
    carry(&mut stage, one, (0.9, 0.5));
    let at = over(&mut stage, 0.9, 0.5);
    stage.release(at, 1);
    let all = panes(&mut stage, two);
    assert_eq!((all.len(), &all[..2]), (3, &[second, first][..]));
    assert!(stage.read(|it, _| it.tabs.get(two).unwrap().zoomed.is_none()));
}
