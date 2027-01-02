//! The sheet as an agent's proposal opens it.

use overterm_tasks::Proposer;
use overterm_tasks::proposal::Proposed;

use super::*;

pub(super) fn proposer() -> Proposer {
    Proposer { agent: "Claude Code".into(), pane: "one".into(), checkout: "/r/shop-fix".into() }
}

pub(super) fn proposed(text: &str, is_isolated: bool) -> Proposed {
    Proposed {
        branch: "fix/cart".into(),
        base: "release/2".into(),
        agent: Agent::Codex,
        text: text.into(),
        by: "Claude Code".into(),
        tab: "api".into(),
        is_isolated,
    }
}

pub(super) fn long() -> String {
    let lines: Vec<String> = (1..=60).map(|at| format!("  {at}. a step of it")).collect();
    format!("Do all of it:\n{}", lines.join("\n"))
}

impl<'a> Stage<'a> {
    fn proposes(proposed: Proposed, cx: &'a mut TestAppContext) -> Self {
        let mut stage = Self::new(cx);
        stage.cx.simulate_resize(size(px(700.0), px(1400.0)));
        stage.sheet.update(stage.cx, |it, cx| it.propose(proposed, proposer(), cx));
        stage.until("git knows the base", |it| it.resolves == Some(true));
        stage
    }

    /// Long enough for a text that is all in sight.
    fn looks(&mut self) {
        self.cx.executor().advance_clock(Duration::from_secs(1));
        self.cx.run_until_parked();
    }

    fn shows(&mut self, what: &'static str) -> bool {
        self.cx.debug_bounds(what).is_some()
    }
}

#[gpui::test]
fn it_is_filled_in_and_made_only_by_create(cx: &mut TestAppContext) {
    let mut stage = Stage::proposes(proposed("Fix {{branch}}", false), cx);
    assert!(stage.shows("who proposed it") && stage.shows("proposed text"));
    assert!(!stage.shows("text"), "the words are the agent's: nobody types in them");
    stage.looks();
    assert_eq!(stage.lacks(), None);
    // Typed to a terminal a moment ago.
    stage.cx.simulate_keystrokes("enter");
    assert!(
        stage.said.borrow().is_empty()
            && stage.sheet.read_with(stage.cx, |it, _| it.step.is_none())
    );
    stage.clicks("create");
    let (made, request) = stage.made();
    assert!(made.worktree.ends_with("shop-wt-fix-cart"));
    assert_eq!((&*request.base, request.agent), ("release/2", Some(Agent::Codex)));
    assert_eq!(request.text, "Fix {{branch}}", "as it was read");
    assert_eq!(request.origin, Some(Origin { proposer: proposer(), changed: Vec::new() }));
    // All that is the person's own begins as it does for him.
    assert_eq!((request.preset, request.context, request.layout), (None, None, None));
    assert_eq!((request.container, request.comparison), (None, None));
    assert!(request.arguments.is_empty() && !request.is_isolated && !request.setup.ports.is_on);
}

/// Create waits until its end was in sight, and so does changing it.
#[gpui::test]
fn a_long_text_is_read_to_its_end_first(cx: &mut TestAppContext) {
    let mut stage = Stage::proposes(proposed(&long(), false), cx);
    stage.looks();
    let held = "Read the task’s text to its end first";
    assert_eq!(stage.lacks().as_deref(), Some(held));
    stage.clicks("create");
    stage.clicks("edit the words");
    assert!(stage.shows("proposed text") && stage.said.borrow().is_empty());
    // A shell is sent nothing.
    stage.clicks("start Shell only");
    assert_eq!(stage.lacks(), None);
    stage.clicks("start Codex");
    assert_eq!(stage.lacks().as_deref(), Some(held));
    stage.sheet.update(stage.cx, |it, cx| it.reads_to_the_end(cx));
    stage.cx.run_until_parked();
    assert!(stage.lacks().is_some(), "it has only just come in sight");
    stage.looks();
    assert_eq!(stage.lacks(), None);

    stage.clicks("edit the words");
    stage.cx.simulate_input(" And test it.");
    stage.clicks("branch");
    stage.cx.simulate_input("2");
    stage.clicks("create");
    let (_, request) = stage.made();
    assert_eq!(request.text, format!("{} And test it.", long()));
    assert_eq!(request.origin.unwrap().changed, ["the branch", "the task's text"]);
}

/// Scrolled out of the sheet, its end is in nobody's sight.
#[gpui::test]
fn what_the_sheet_itself_hides_is_not_read(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.simulate_resize(size(px(700.0), px(300.0)));
    stage.cx.run_until_parked();
    stage.sheet.update(stage.cx, |it, cx| it.propose(proposed("Fix it", false), proposer(), cx));
    stage.until("git knows the base", |it| it.resolves == Some(true));
    stage.looks();
    assert!(stage.lacks().is_some());
    stage.cx.simulate_resize(size(px(700.0), px(1400.0)));
    stage.cx.run_until_parked();
    stage.looks();
    assert_eq!(stage.lacks(), None);
}

/// It begins as held as who proposed it, and says so where it is made weaker.
#[gpui::test]
fn it_says_when_its_agent_is_held_less(cx: &mut TestAppContext) {
    let mut stage = Stage::proposes(proposed("Fix it", true), cx);
    assert!(stage.sheet.read_with(stage.cx, |it, _| it.is_isolated));
    assert!(!stage.shows("weaker"));
    stage.clicks("isolation");
    assert!(stage.shows("weaker"));
    stage.clicks("isolation");
    assert!(!stage.shows("weaker"));
    // Words that turn the sandbox off.
    stage.clicks("arguments");
    stage.cx.simulate_input("--yolo");
    stage.cx.run_until_parked();
    assert!(stage.shows("weaker"));
    // One that can't be held here at all.
    stage.clicks("start Claude");
    assert!(stage.shows("weaker"));
    stage.clicks("start Shell only");
    assert!(!stage.shows("weaker"), "no agent runs there");
    stage.looks();
    stage.clicks("start Codex");
    stage.clicks("try several");
    stage.clicks("try Claude");
    assert!(stage.shows("weaker"), "one of them can't be");
}

/// A preset that he picks is his: its words are filled in as they always are.
#[gpui::test]
fn what_he_picks_goes_by_its_own_rules(cx: &mut TestAppContext) {
    let mut stage = Stage::proposes(proposed("Fix it", false), cx);
    stage.clicks("preset 1");
    stage.until("git knows it", |it| it.resolves == Some(true));
    assert!(stage.shows("text") && !stage.shows("proposed text"));
    stage.looks();
    stage.clicks("create");
    let (_, request) = stage.made();
    assert_eq!(request.text, "Fix it on fix/cart.\nIt comes from release/2.");
    assert_eq!(request.preset.as_deref(), Some("Bug fix"));
    assert_eq!(request.origin.unwrap().changed, ["the task's text"]);
}
