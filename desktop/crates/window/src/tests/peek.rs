//! Every tab at once.

use std::time::Duration;

use gpui::{Entity, TestAppContext, point, px, size};
use overterm_layout::{Direction, TabId};

use super::support::{Scripted, Stage};
use crate::peek::Peek;

const KEY: &str = if cfg!(target_os = "macos") { "cmd-shift-e" } else { "ctrl-shift-x o" };

fn peek(stage: &mut Stage) -> Option<Entity<Peek>> {
    stage.read(|it, _| it.peek.as_ref().map(|it| it.view.clone()))
}

fn at(stage: &mut Stage) -> TabId {
    let peek = peek(stage).unwrap();
    stage.read(|_, cx| peek.read(cx).at()).unwrap()
}

fn found(stage: &mut Stage) -> Vec<TabId> {
    let peek = peek(stage).unwrap();
    stage.read(|it, cx| peek.read(cx).found(it))
}

#[gpui::test]
fn a_tab_is_gone_to_by_the_keys(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    stage.cx.simulate_keystrokes(KEY);
    // Where one is, and from there in two rows of two.
    assert_eq!(at(&mut stage), ids[3]);
    stage.cx.simulate_keystrokes("up");
    assert_eq!(at(&mut stage), ids[1]);
    stage.cx.simulate_keystrokes("left down tab");
    assert_eq!(at(&mut stage), ids[3]);
    stage.cx.simulate_keystrokes("tab enter");
    assert_eq!((stage.selected(), peek(&mut stage).is_none()), ("tab 1".into(), true));
    // The terminal has the keyboard, and heard nothing of all that.
    let front = stage.pane(ids[0]);
    stage.cx.simulate_keystrokes("x");
    assert_eq!(stage.cx.update(|_, cx| front.read(cx).written()), b"x");
    // By number; the same key again; Esc.
    stage.cx.simulate_keystrokes(KEY);
    stage.cx.simulate_keystrokes("3");
    assert_eq!((stage.selected(), peek(&mut stage).is_none()), ("tab 3".into(), true));
    stage.cx.simulate_keystrokes(KEY);
    stage.cx.simulate_keystrokes(KEY);
    assert!(peek(&mut stage).is_none());
    stage.cx.simulate_keystrokes(KEY);
    stage.cx.simulate_keystrokes("escape");
    assert_eq!((stage.selected(), peek(&mut stage).is_none()), ("tab 3".into(), true));
}

/// Those that aren't found stay where they are, and the keys pass them.
#[gpui::test]
fn what_is_typed_finds(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    for (id, name) in ids.iter().zip(["server", "vite", "vitest"]) {
        stage.update(|it, window, cx| {
            it.change(*id, |tab| tab.custom_title = Some(name.into()), window, cx);
        });
    }
    stage.update(|it, window, cx| it.go_to(ids[0], window, cx));
    stage.cx.simulate_keystrokes(KEY);
    stage.cx.simulate_input("vit");
    assert_eq!((found(&mut stage), at(&mut stage)), (ids[1..].to_vec(), ids[1]));
    stage.cx.simulate_keystrokes("backspace backspace backspace");
    assert_eq!((found(&mut stage).len(), at(&mut stage)), (3, ids[1]));
    // Esc takes away what was typed, and then all of it.
    stage.cx.simulate_input("serv");
    assert_eq!(found(&mut stage), [ids[0]]);
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(found(&mut stage).len(), 3);
    // The first of those that are found.
    stage.cx.simulate_input("vitest");
    stage.cx.simulate_keystrokes("1");
    assert_eq!(stage.selected(), "vitest");
}

/// The cards by the pointer; and it is over with whatever else is done.
#[gpui::test]
fn a_card_is_pressed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    let area = stage.read(|it, _| it.area.get());
    let first = area.origin + point(area.size.width * 0.25, area.size.height * 0.3);
    stage.cx.simulate_keystrokes(KEY);
    stage.click(first);
    assert_eq!((stage.selected(), peek(&mut stage).is_none()), ("tab 1".into(), true));
    // Beside them.
    stage.cx.simulate_keystrokes(KEY);
    stage.click(area.origin + point(px(4.0), area.size.height - px(4.0)));
    assert_eq!((stage.selected(), peek(&mut stage).is_none()), ("tab 1".into(), true));
    // Another tab in the strip.
    stage.cx.simulate_keystrokes(KEY);
    let third = stage.name_of(ids[2]);
    stage.click(third);
    assert_eq!((stage.selected(), peek(&mut stage).is_none()), ("tab 3".into(), true));
    // One alone has nothing beside it.
    let mut alone = Stage::with(Scripted::colored(true), cx, 1);
    alone.cx.simulate_keystrokes(KEY);
    assert!(peek(&mut alone).is_none());
}

/// None of them is told that its room is another: a program would lay out its
/// screen anew. And what it prints meanwhile is there.
#[gpui::test]
fn nothing_is_resized(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.update(|it, window, cx| {
        let pane = it.tabs.get(ids[1]).unwrap().focused;
        it.split(pane, Some(Direction::Right), window, cx);
    });
    for id in &ids {
        stage.update(|it, window, cx| it.go_to(*id, window, cx));
    }
    let sizes = |stage: &mut Stage| {
        let panes: Vec<_> = ids.iter().map(|id| stage.pane(*id)).collect();
        let grid = |cx: &gpui::App| panes.iter().map(|it| it.read(cx).grid()).collect::<Vec<_>>();
        stage.cx.update(|_, cx| grid(cx))
    };
    let before = sizes(&mut stage);
    stage.cx.simulate_keystrokes(KEY);
    let back = stage.pane(ids[0]);
    stage.feed(ids[0], "printed meanwhile\r\n");
    let is_other = |stage: &mut Stage| stage.cx.update(|_, cx| back.read(cx).is_other());
    assert!(is_other(&mut stage));
    stage.cx.executor().advance_clock(crate::peek::LOOKS);
    stage.cx.run_until_parked();
    assert!(!is_other(&mut stage), "it isn't drawn");
    stage.cx.simulate_resize(size(px(700.0), px(500.0)));
    stage.cx.run_until_parked();
    assert_eq!(sizes(&mut stage), before);
    // Then the one in front has the room that there is now.
    stage.cx.simulate_keystrokes("escape");
    assert_ne!(sizes(&mut stage)[2], before[2]);
}

/// Answered over the picture of its tab, where all of what it asks can be read.
#[gpui::test]
fn an_agent_is_answered_there(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let tab = stage.ids()[0];
    stage.feed(tab, "\x1b]133;C;cmdline_url=codex\x07");
    stage.cx.executor().advance_clock(Duration::from_secs(1));
    let ask = |lines: usize, stage: &mut Stage| {
        let command: String = (1..lines).map(|it| format!("  echo {it}\r\n")).collect();
        stage.feed(
            tab,
            &format!(
                "\x1b[2J\x1b[HWould you like to run the following command?\r\n\r\n  $ make test\r\n\
                 {command}\r\n› 1. Yes, proceed (y)\r\n  2. No, and tell Codex what to do \
                 differently (esc)\r\n\r\n  Press enter to confirm or esc to cancel\
                 \x1b]9;Codex asks\x07"
            ),
        );
    };
    let pass = |stage: &mut Stage| {
        for _ in 0..10 {
            stage.cx.executor().advance_clock(Duration::from_millis(100));
            stage.cx.run_until_parked();
        }
    };
    let press = |number: u8, stage: &mut Stage| {
        let name: &'static str = format!("peek choice {} {number}", tab.number()).leak();
        let at = stage.cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}")).center();
        stage.click(at);
        pass(stage);
    };
    let written = |stage: &mut Stage| {
        let pane = stage.pane(tab);
        stage.cx.update(|_, cx| String::from_utf8(pane.read(cx).written()).unwrap())
    };
    // More than there is room for: a no alone.
    ask(14, &mut stage);
    stage.update(|it, window, cx| it.toggle_peek(window, cx));
    pass(&mut stage);
    press(1, &mut stage);
    assert_eq!(written(&mut stage), "");
    assert!(stage.read(|it, _| it.peek.is_some()), "a press there goes nowhere");
    press(2, &mut stage);
    assert_eq!(written(&mut stage), "2");
    ask(1, &mut stage);
    pass(&mut stage);
    press(1, &mut stage);
    assert_eq!(written(&mut stage), "2\r");
    // It works: nothing is asked there any more.
    stage.feed(tab, "\x1b[2J\x1b[H\x1b]9;4;3;0\x07");
    pass(&mut stage);
    let name: &'static str = format!("peek choice {} 1", tab.number()).leak();
    assert_eq!(stage.cx.debug_bounds(name), None);
}

/// A card's picture is made anew when its own screen changed, and no other's is
/// for that.
#[gpui::test]
fn only_what_changed_is_drawn_anew(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    let panes: Vec<_> = ids.iter().map(|it| stage.pane_id(*it)).collect();
    stage.update(|it, window, cx| it.toggle_peek(window, cx));
    let drawn = |stage: &mut Stage| -> Vec<usize> {
        stage.cx.executor().advance_clock(crate::peek::LOOKS);
        stage.cx.run_until_parked();
        stage.read(|it, cx| {
            let peek = it.peek.as_ref().unwrap().view.read(cx);
            panes.iter().map(|it| peek.pictures.drawn(*it, cx)).collect()
        })
    };
    let before = drawn(&mut stage);
    assert_eq!(drawn(&mut stage), before, "nothing was printed");
    for round in 1..=3 {
        for line in 0..10 {
            stage.feed(ids[2], &format!("line {line}\r\n"));
        }
        let mut expected = before.clone();
        expected[2] += round;
        assert_eq!(drawn(&mut stage), expected);
    }
    // The cards are, when one of them has another name. Their pictures aren't.
    let last = drawn(&mut stage);
    stage.update(|it, window, cx| {
        it.tabs.get_mut(ids[0]).unwrap().custom_title = Some("server".into());
        it.settle(window, cx);
    });
    assert_eq!(drawn(&mut stage), last);
}
