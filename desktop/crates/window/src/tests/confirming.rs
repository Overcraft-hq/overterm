//! What is asked over the window.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{Modifiers, TestAppContext, point, px};

use super::support::Stage;
use crate::Confirmation;

type Heard = Rc<RefCell<Vec<bool>>>;

fn asks() -> Confirmation {
    Confirmation {
        title: "Stop “vite” (pid 4242)?".into(),
        lines: vec!["Runs /opt/acme/bin/vite".into()],
        button: "Stop Process".into(),
        is_destructive: true,
        ..Confirmation::default()
    }
}

fn typed(name: &'static str) -> Confirmation {
    Confirmation { typed: Some(name.into()), ..asks() }
}

fn ask(stage: &mut Stage, asks: Confirmation) -> Heard {
    let heard = Heard::default();
    let hears = heard.clone();
    stage.update(|it, window, cx| {
        it.confirm(asks, move |yes, _, _| hears.borrow_mut().push(yes), window, cx);
    });
    draw(stage);
    heard
}

fn draw(stage: &mut Stage) {
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
}

fn press(stage: &mut Stage, what: &'static str) {
    draw(stage);
    let at = stage.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}"));
    stage.cx.simulate_click(at.center(), Modifiers::none());
    stage.cx.run_until_parked();
}

fn stands(stage: &mut Stage) -> bool {
    stage.read(|it, cx| it.confirmation(cx).is_some())
}

fn written(stage: &mut Stage) -> Vec<u8> {
    let id = stage.ids()[0];
    let pane = stage.pane(id);
    stage.cx.update(|_, cx| pane.read(cx).written().to_vec())
}

/// The field gets the letters, and the yes waits for all of them.
#[gpui::test]
fn a_name_is_typed_to_the_letter(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let heard = ask(&mut stage, typed("envs/prod"));
    press(&mut stage, "say yes");
    assert!(stands(&mut stage) && heard.borrow().is_empty());
    // That press took nothing from the field.
    stage.cx.simulate_input("envs/pro");
    stage.cx.simulate_keystrokes("enter");
    press(&mut stage, "say yes");
    assert!(stands(&mut stage) && heard.borrow().is_empty());
    // One letter too many isn't the name either.
    stage.cx.simulate_input("dd");
    press(&mut stage, "say yes");
    assert!(stands(&mut stage));
    stage.cx.simulate_keystrokes("backspace");
    press(&mut stage, "say yes");
    assert_eq!((heard.take(), stands(&mut stage)), (vec![true], false));
}

#[gpui::test]
fn return_is_a_yes_once_the_name_is_there(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let heard = ask(&mut stage, typed("57"));
    stage.cx.simulate_keystrokes("enter 5 enter");
    assert!(stands(&mut stage) && heard.borrow().is_empty());
    stage.cx.simulate_keystrokes("7 enter");
    assert_eq!((heard.take(), stands(&mut stage)), (vec![true], false));
}

#[gpui::test]
fn return_says_no_to_what_destroys(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let heard = ask(&mut stage, asks());
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(heard.take(), [false]);
    let heard = ask(&mut stage, Confirmation { is_destructive: false, ..asks() });
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(heard.take(), [true]);
    for asks in [asks(), typed("57")] {
        let heard = ask(&mut stage, asks);
        stage.cx.simulate_keystrokes("escape");
        assert_eq!(heard.take(), [false]);
    }
    let heard = ask(&mut stage, asks());
    press(&mut stage, "say yes");
    assert_eq!(heard.take(), [true]);
}

/// Neither a letter nor a key of the window's gets to what is behind it, and
/// the keyboard goes back there after.
#[gpui::test]
fn nothing_gets_behind_it(cx: &mut TestAppContext) {
    // One that the window answers itself.
    let island = if cfg!(target_os = "macos") { "ctrl-cmd-n" } else { "ctrl-shift-g n" };
    let islands = |stage: &mut Stage| stage.read(|it, _| it.tabs.groups().len());
    let mut stage = Stage::new(cx, 1);
    let before = written(&mut stage);
    for asks in [asks(), typed("57")] {
        ask(&mut stage, asks);
        stage.cx.simulate_keystrokes("a x");
        stage.cx.simulate_keystrokes(island);
        stage.click(point(px(500.0), px(560.0)));
        stage.cx.simulate_keystrokes("k");
        assert_eq!((written(&mut stage), islands(&mut stage)), (before.clone(), 0));
        assert!(stands(&mut stage));
        stage.cx.simulate_keystrokes("escape");
    }
    stage.cx.simulate_keystrokes("b");
    assert!(written(&mut stage).ends_with(b"b"));
    stage.cx.simulate_keystrokes(island);
    assert_eq!(islands(&mut stage), 1);
}

/// Something behind it takes the keyboard: it comes back.
#[gpui::test]
fn it_keeps_the_keyboard(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let heard = ask(&mut stage, typed("57"));
    stage.update(|it, window, cx| {
        it.new_tab(window, cx);
    });
    draw(&mut stage);
    stage.cx.simulate_keystrokes("5 7 enter");
    assert_eq!(heard.take(), [true]);
}

#[gpui::test]
fn a_box_is_ticked_first(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let agreement = Some("The state moves with it".into());
    let heard = ask(&mut stage, Confirmation { agreement, ..asks() });
    press(&mut stage, "say yes");
    assert!(heard.borrow().is_empty());
    press(&mut stage, "agree");
    press(&mut stage, "say yes");
    assert_eq!(heard.take(), [true]);
}

/// Nobody waits for ever for an answer.
#[gpui::test]
fn another_in_its_place_is_a_no(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let (first, second) = (ask(&mut stage, asks()), ask(&mut stage, typed("57")));
    assert_eq!((first.take(), second.borrow().len()), (vec![false], 0));
    stage.cx.simulate_keystrokes("5 7 enter");
    assert_eq!(second.take(), [true]);
}
