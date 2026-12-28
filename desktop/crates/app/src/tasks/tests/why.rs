//! An agent that is asked about something of a checkout, as Terraform's page does it: by the
//! window's one sheet, and the same made-up agent.

use overterm_agents::brief::Brief;

use super::*;

const WHY: &str = "Error: no size\nwhere size = 1";

/// The sheet about `checkout`, with whom it may go to.
fn asks(rig: &Rig, checkout: &Path, cx: &mut TestAppContext) {
    let brief = Brief {
        text: WHY.into(),
        question: "Why?".into(),
        is_made: true,
        folder: Some(checkout.to_owned()),
        ..Brief::default()
    };
    rig.window.update(cx, |it, window, cx| it.ask_agent(brief, window, cx)).unwrap();
    until(cx, "the sheet", |cx| rig.reads(cx, Workspace::has_sheet));
    cx.run_until_parked();
}

fn has(rig: &Rig, selector: &'static str, cx: &mut TestAppContext) -> bool {
    rig.inside(cx).debug_bounds(selector).is_some()
}

#[gpui::test]
fn one_that_asks_something_is_shown_and_never_answered_for(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::write(rig.home.join("asks"), "").unwrap();
    let shop = rig.shop.clone();
    asks(&rig, &shop, cx);
    assert!(!has(&rig, "to 1", cx), "a shell is no agent");
    let first = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "it asks", |cx| {
        let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
        pane.read_with(cx, |it, _| it.text().contains("Esc to cancel"))
    });
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    assert_ne!(pane, first, "in a tab of its own");
    until(cx, "it is known for one", |cx| {
        rig.reads(cx, |it| it.pane_of(&pane).is_some_and(|it_is| it.has_agent(it_is)))
    });
    // The one in front is there to be asked too: a page asks, not that pane.
    asks(&rig, &shop, cx);
    assert!(has(&rig, "to 1", cx));
    rig.inside(cx).simulate_keystrokes("escape");
    assert!(!rig.home.join("claude.answer").exists());
    assert!(!pane.read_with(cx, |it, _| it.text().contains("no size")));
}

/// It gets all of it at once, in the checkout that it is about.
#[cfg(unix)]
#[gpui::test]
fn a_new_one_starts_in_that_checkout(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::write(rig.home.join("pastes"), "").unwrap();
    // A checkout inside another one is its own.
    git(&rig.home, &["init", "-q", "-b", "main"]);
    let other = rig.home.join("other");
    std::fs::create_dir(&other).unwrap();
    git(&other, &["init", "-q", "-b", "main"]);
    asks(&rig, &other, cx);
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "it has it", |_| rig.has("claude.said"));
    assert_eq!(rig.says("claude.said"), format!("\u{1b}[200~Why?\n\n{WHY}\u{1b}[201~\n"));
    assert_same(rig.says("claude.where").trim(), &other);
    assert_eq!(rig.reads(cx, |it| it.tabs().iter().count()), 2);
    // About the first checkout it isn't the one that is meant: another is started.
    std::fs::remove_file(rig.home.join("claude.said")).unwrap();
    let shop = rig.shop.clone();
    asks(&rig, &shop, cx);
    assert!(has(&rig, "to 1", cx), "the person may still say so");
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "another has it", |_| rig.has("claude.said"));
    assert_same(rig.says("claude.where").trim(), &shop);
    assert_eq!(rig.reads(cx, |it| it.tabs().iter().count()), 3);
}
