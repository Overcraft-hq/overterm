//! The strip over a selection, and what a selection is handed over with.

use gpui::{Pixels, Point, TestAppContext, point, px};
use overterm_agents::brief::Came;
use overterm_layout::TabId;

use super::support::Stage;
use crate::commands::{AskSelection, command};

/// The middle of the row that is typed into, so far from its left end.
fn at(stage: &mut Stage, tab: TabId, x: f32) -> Point<Pixels> {
    let pane = stage.pane(tab);
    let row = stage.cx.update(|_, cx| pane.read(cx).typing_places(cx)[0]);
    point(row.left() + px(x), row.center().y)
}

fn drag(stage: &mut Stage, tab: TabId) {
    let (from, to) = (at(stage, tab, 2.0), at(stage, tab, 300.0));
    stage.press(from, 1);
    stage.cx.simulate_mouse_move(to, gpui::MouseButton::Left, gpui::Modifiers::none());
    assert!(stage.cx.debug_bounds("ask an agent").is_none(), "while it is dragged");
    stage.release(to, 1);
    stage.cx.run_until_parked();
}

fn presses(stage: &mut Stage, name: &'static str) {
    let place = stage.cx.debug_bounds(name).unwrap_or_else(|| panic!("no {name}"));
    stage.click(place.center());
    stage.cx.run_until_parked();
}

/// Two commands, the second of which failed, and the text of its on the last row.
const RAN: &str = "\x1b]133;A\x07$ \x1b]133;B\x07ls\r\n\x1b]133;C;cmdline_url=ls\x07a.rs\r\n\
                   \x1b]133;D;0\x07\x1b]133;A\x07$ \x1b]133;B\x07make\r\n\
                   \x1b]133;C;cmdline_url=make\x07error: `x`";

#[gpui::test]
fn the_strip_is_there_until_something_is_done(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    stage.feed(tab, RAN);
    assert!(stage.cx.debug_bounds("ask an agent").is_none());
    drag(&mut stage, tab);
    presses(&mut stage, "copy it fenced");
    let pane = stage.pane(tab);
    let copied = stage.update(|it, _, cx| it.copied(cx));
    assert_eq!(copied.as_deref(), Some("```\nerror: `x`\n```"));
    assert!(stage.cx.debug_bounds("ask an agent").is_none());
    // The text is still selected, and the keyboard is where it was.
    let is_selected = |stage: &mut Stage| {
        stage.cx.update(|window, cx| {
            let it = pane.read(cx);
            (it.selected_text().is_some(), gpui::Focusable::focus_handle(it, cx).is_focused(window))
        })
    };
    assert_eq!(is_selected(&mut stage), (true, true));
    // The next press takes it away with the selection.
    drag(&mut stage, tab);
    assert!(stage.cx.debug_bounds("ask an agent").is_some());
    let beside = at(&mut stage, tab, 500.0);
    stage.click(beside);
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("ask an agent").is_none());
    // Without a selection there is nothing to stand over.
    drag(&mut stage, tab);
    stage.feed(tab, "\x1b[2J\x1b[H\x1bc");
    assert!(stage.cx.debug_bounds("ask an agent").is_none());
}

#[gpui::test]
fn it_goes_with_the_command_that_printed_it(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let tab = stage.ids()[0];
    stage.feed(tab, RAN);
    drag(&mut stage, tab);
    presses(&mut stage, "ask an agent");
    let asked = |stage: &Stage| stage.host.briefs.take().pop();
    let brief = asked(&stage).unwrap();
    assert_eq!(brief.text, "error: `x`");
    // It runs still.
    assert_eq!(brief.came, Some(Came { line: "make".into(), exit: None }));
    stage.feed(tab, "\r\n\x1b]133;D;2\x07\x1b]133;A\x07$ \x1b]133;B\x07");
    stage.update(|it, window, cx| it.ask_about_selection(window, cx));
    let came = asked(&stage).unwrap().came;
    assert_eq!(came, Some(Came { line: "make".into(), exit: Some(2) }));
    // Of all of it, what was first.
    let pane = stage.pane(tab);
    stage.cx.update(|_, cx| pane.update(cx, |it, cx| it.select_all(cx)));
    stage.cx.dispatch_action(AskSelection);
    let came = asked(&stage).unwrap().came;
    assert_eq!(came, Some(Came { line: "ls".into(), exit: Some(0) }));
}

#[gpui::test]
fn with_nothing_selected_the_key_says_what_it_is_for(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    stage.cx.dispatch_action(AskSelection);
    stage.cx.run_until_parked();
    assert!(stage.host.briefs.borrow().is_empty());
    let words = stage.read(|it, _| it.corner_words()).unwrap();
    assert!(words.starts_with("Select some text"), "{words}");
    assert_eq!(command::<AskSelection>().elsewhere(), Some("ctrl-shift-d"));
}

/// Agents of the window: the tab in front first, and not the pane that asks.
#[gpui::test]
fn who_can_be_asked(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    for tab in &ids[..2] {
        stage.feed(*tab, "\x1b]133;C;cmdline_url=claude\x07");
    }
    stage.cx.executor().advance_clock(std::time::Duration::from_secs(1));
    stage.cx.run_until_parked();
    let (first, second) = (stage.pane_id(ids[0]), stage.pane_id(ids[1]));
    let agents = |stage: &mut Stage| {
        stage.read(|it, _| {
            it.agents_to_ask(it.front()).into_iter().map(|it| it.0).collect::<Vec<_>>()
        })
    };
    assert_eq!(agents(&mut stage), [first, second]);
    stage.update(|it, window, cx| it.go_to(ids[0], window, cx));
    assert_eq!(agents(&mut stage), [second]);
    // Beside it in its tab.
    stage.update(|it, window, cx| it.go_to(ids[1], window, cx));
    stage.cx.dispatch_action(crate::commands::SplitRight);
    stage.cx.run_until_parked();
    assert_eq!(agents(&mut stage), [second, first]);
}

/// A panel that takes text has a button in the strip, and is handed what is selected.
#[gpui::test]
fn a_panel_takes_what_is_selected(cx: &mut TestAppContext) {
    let host = super::support::Scripted::colored(true);
    host.boards.set(&super::support::BOARDS);
    let mut stage = Stage::with(host, cx, 1);
    let tab = stage.ids()[0];
    stage.feed(tab, RAN);
    drag(&mut stage, tab);
    stage.host.told.borrow_mut().clear();
    presses(&mut stage, "keep it");
    assert_eq!(*stage.host.told.borrow(), ["two keeps error: `x` of make"]);
    assert!(stage.cx.debug_bounds("keep it").is_none());
}

/// What Terraform keeps secret is kept in no file.
#[gpui::test]
fn no_panel_takes_terraforms_secrets(cx: &mut TestAppContext) {
    let host = super::support::Scripted::colored(true);
    host.boards.set(&super::support::BOARDS);
    let mut stage = Stage::with(host, cx, 1);
    let tab = stage.ids()[0];
    stage.feed(tab, &RAN.replace("cmdline_url=make", "cmdline_url=terraform%20output%20password"));
    drag(&mut stage, tab);
    assert!(stage.cx.debug_bounds("copy it").is_some());
    assert!(stage.cx.debug_bounds("keep it").is_none());
}
