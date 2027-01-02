//! Which terminals in front a line can be put into.

use std::path::Path;

use gpui::{AppContext as _, Empty, TestAppContext};
use overterm_layout::{Direction, PaneId};

use super::support::Stage;
use crate::commands::ZoomPane;

const PROMPT: &str = "\x1b]133;A\x07$ \x1b]133;B\x07";

/// A folder of this machine as a shell names it, on any system.
const HERE: &str = if cfg!(windows) { "/C:/work/app" } else { "/work/app" };

fn feed(stage: &mut Stage, pane: PaneId, bytes: &str) {
    let terminal = stage.read(|it, _| it.panes[&pane].terminal().unwrap().clone());
    stage.cx.update(|window, cx| {
        terminal.update(cx, |it, cx| it.feed(bytes.as_bytes(), window, cx));
    });
    stage.cx.run_until_parked();
}

/// The panes, as they would be asked.
fn free(stage: &mut Stage) -> Vec<PaneId> {
    stage.cx.run_until_parked();
    stage.read(|it, cx| {
        let free = it.free_terminals(cx);
        let here = if cfg!(windows) { "C:/work/app" } else { "/work/app" };
        assert!(free.iter().all(|(_, its)| its == Path::new(here)), "{free:?}");
        free.iter().map(|(terminal, _)| it.pane_of(terminal).unwrap()).collect()
    })
}

#[gpui::test]
fn what_isnt_known_of_one_is_a_no(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    let pane = stage.pane_id(tab);
    assert_eq!(free(&mut stage), [], "no shell has said anything");
    feed(&mut stage, pane, PROMPT);
    assert_eq!(free(&mut stage), [], "not where it is");
    feed(&mut stage, pane, &format!("\x1b]7;file://localhost{HERE}\x07"));
    assert_eq!(free(&mut stage), [pane]);

    // Over ssh, with the same folder there.
    feed(&mut stage, pane, &format!("\x1b]7;file://another.example{HERE}\x07"));
    assert_eq!(free(&mut stage), []);
    feed(&mut stage, pane, &format!("\x1b]7;file://localhost{HERE}\x07"));
    assert_eq!(free(&mut stage), [pane]);

    // An agent, whose own screen looks like a prompt.
    feed(&mut stage, pane, &format!("claude\r\n\x1b]133;C;cmdline_url=claude\x07{PROMPT}"));
    assert_eq!(free(&mut stage), []);
    feed(&mut stage, pane, &format!("\r\n\x1b]133;D;0\x07{PROMPT}"));
    assert_eq!(free(&mut stage), [pane]);

    // Somebody asks the person something about it.
    stage.update(|it, window, cx| {
        let view = cx.new(|_| Empty);
        assert!(it.show_over(pane, view.into(), window, cx));
    });
    assert_eq!(free(&mut stage), []);
    stage.update(|it, window, cx| it.hide_over(pane, window, cx));
    assert_eq!(free(&mut stage), [pane]);

    // Stopped: it would hear it later.
    stage.update(|it, window, cx| it.toggle_suspended(window, cx));
    assert_eq!(free(&mut stage), []);
    stage.update(|it, window, cx| it.toggle_suspended(window, cx));
    assert_eq!(free(&mut stage), [pane]);
}

#[gpui::test]
fn those_that_are_seen_and_the_one_with_the_keyboard_first(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    let waits = format!("\x1b]7;file://localhost{HERE}\x07{PROMPT}");
    let (behind, left) = (stage.pane_id(ids[0]), stage.pane_id(ids[1]));
    feed(&mut stage, behind, &waits);
    feed(&mut stage, left, &waits);
    stage.update(|it, window, cx| it.go_to(ids[1], window, cx));
    stage.update(|it, window, cx| it.split(left, Some(Direction::Right), window, cx));
    let right = stage.pane_id(ids[1]);
    assert_ne!(right, left);
    // The one with the keyboard isn't at a prompt: the other is seen beside it.
    assert_eq!(free(&mut stage), [left]);
    feed(&mut stage, right, &waits);
    assert_eq!(free(&mut stage), [right, left]);
    stage.update(|it, window, cx| it.go_to_pane(left, window, cx));
    assert_eq!(free(&mut stage), [left, right]);
    stage.update(|it, window, cx| it.go_to_pane(right, window, cx));
    stage.cx.dispatch_action(ZoomPane);
    assert_eq!(free(&mut stage), [right], "alone on the screen");

    let terminal = stage.read(|it, _| it.panes[&left].terminal().unwrap().clone());
    stage.update(|it, window, cx| it.go_to_terminal(&terminal, window, cx));
    assert_eq!(stage.read(|it, _| it.front()), Some(left));
    stage.cx.simulate_keystrokes("x");
    assert!(stage.cx.update(|_, cx| terminal.read(cx).written().ends_with(b"x")));
}
