//! Ask an Agent from the key to the agent's own input.

#[cfg(unix)]
use overterm_agents::brief::Brief;
use overterm_window::commands::AskSelection;

use super::*;

/// What a page asks about, whole in the sheet.
#[cfg(unix)]
fn asks_about(rig: &Rig, text: &str, question: &str, cx: &mut TestAppContext) {
    let brief = Brief { text: text.into(), question: question.into(), ..Brief::default() };
    rig.window.update(cx, |it, window, cx| it.ask_agent(brief, window, cx)).unwrap();
    until(cx, "the sheet", |cx| rig.reads(cx, Workspace::has_sheet));
}

#[cfg(unix)]
fn said(rig: &Rig) -> Option<String> {
    std::fs::read_to_string(rig.home.join("claude.said")).ok()
}

#[cfg(unix)]
#[gpui::test]
fn it_goes_to_one_that_is_started_for_it_and_then_to_that(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::write(rig.home.join("pastes"), "").unwrap();
    asks_about(&rig, "error: x\npassword=hunter22hunter", "Why?", cx);
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "it is told", |_| said(&rig).is_some());
    let whole = said(&rig).unwrap();
    assert!(whole.contains("Why?\n\nerror: x\npassword="), "{whole:?}");
    assert!(whole.contains("[200~") && !whole.contains("hunter22"), "{whole:?}");
    assert_eq!(rig.reads(cx, |it| it.tabs().iter().count()), 2);
    // From the other tab it is there to be asked, and the person stays where he was.
    let first = rig.reads(cx, |it| it.tabs().iter().next().unwrap().id);
    rig.window.update(cx, |it, window, cx| it.go_to(first, window, cx)).unwrap();
    let agents = rig.reads(cx, |it| it.agents_to_ask(it.front()));
    assert_eq!(agents.len(), 1, "{agents:?}");
}

#[gpui::test]
fn the_key_takes_what_is_selected_and_its_command(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    rig.inside(cx).dispatch_action(AskSelection);
    cx.run_until_parked();
    // Nothing is selected: that is said, and no sheet opens.
    assert!(!rig.reads(cx, Workspace::has_sheet));
    assert!(rig.reads(cx, |it| it.corner_words()).unwrap().contains("Select some text"));
    pane.update(cx, |it, cx| it.select_all(cx));
    until(cx, "there is text", |cx| {
        pane.update(cx, |it, cx| it.select_all(cx));
        pane.read_with(cx, |it, _| it.selected_text().is_some_and(|it| !it.trim().is_empty()))
    });
    rig.inside(cx).dispatch_action(AskSelection);
    until(cx, "the sheet", |cx| rig.reads(cx, Workspace::has_sheet));
}
