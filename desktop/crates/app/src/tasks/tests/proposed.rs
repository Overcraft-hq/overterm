//! A second agent that the first one proposes (`task_start`), from its call to what the new
//! one reads.

use std::thread::JoinHandle;

use overterm_window::WordIs;
use serde_json::json;

use super::*;
use crate::agents::tests::Agent as Client;

const HELD: &str = "Tasks held — Allow Again";

/// The made-up agent, which writes down what it finds the bridge by first.
fn telling() -> String {
    AGENT.replacen("pwd >", "env > ~/claude.env\npwd >", 1)
}

/// A script is its shell to whoever looks: under its own name it is an agent. No shell runs
/// under that: of one that was looked at before it took the name the old words are known.
const NAMED: &str = r#"#!/bin/bash
exec -a claude /usr/bin/awk 'BEGIN { system("/bin/sh ~/claude.sh") }'
"#;

fn short() -> serde_json::Value {
    json!({"branch": "fix/cart", "task": "Fix the cart\u{1b}[8m's total."})
}

impl Rig {
    /// With an agent in its tab, whose tools are on.
    fn proposing(cx: &mut TestAppContext) -> (Self, Client) {
        let rig = Self::new(cx);
        std::fs::write(rig.home.join("claude.sh"), telling()).unwrap();
        std::fs::write(rig.home.join("bin/claude"), NAMED).unwrap();
        std::fs::write(rig.home.join("pastes"), "").unwrap();
        let client = rig.runs_claude(cx);
        rig.sets_proposing(true, cx);
        (rig, client)
    }

    fn sets_proposing(&self, is_on: bool, cx: &mut TestAppContext) {
        let value = Some(Value::Bool(is_on));
        self.editing.settings.update(cx, |it, cx| it.set("agents.startTasks", value, cx));
        cx.run_until_parked();
    }

    /// In the tab in front.
    fn runs_claude(&self, cx: &mut TestAppContext) -> Client {
        let _ = std::fs::remove_file(self.home.join("claude.where"));
        let pane = self.reads(cx, |it| it.front_terminal().unwrap().clone());
        until(cx, "a prompt", |cx| pane.read_with(cx, |it, _| it.text().contains('$')));
        let mut inside = self.inside(cx);
        inside.simulate_input("claude");
        inside.simulate_keystrokes("enter");
        until(cx, "the agent runs", |_| self.has("claude.where"));
        Client::of(&self.home.join("claude.env"))
    }

    fn card(&self, cx: &mut TestAppContext) -> Option<(String, Vec<String>)> {
        let pane = self.reads(cx, |it| it.tabs().selected().unwrap().focused);
        self.editing.agents.read_with(cx, |it, cx| it.asked_over(pane, cx))
    }

    fn proposes(
        &self,
        client: &Client,
        what: serde_json::Value,
        cx: &mut TestAppContext,
    ) -> JoinHandle<String> {
        let call = client.calls("task_start", what);
        until(cx, "the card", |cx| call.is_finished() || self.card(cx).is_some());
        if call.is_finished() {
            panic!("it was refused: {}", call.join().unwrap());
        }
        call
    }

    fn presses(&self, button: &'static str, cx: &mut TestAppContext) {
        cx.executor().advance_clock(Duration::from_secs(2));
        cx.run_until_parked();
        let mut inside = self.inside(cx);
        let at = inside.debug_bounds(button).unwrap_or_else(|| panic!("no {button}")).center();
        inside.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    }

    fn proposed_sheet(&self, cx: &mut TestAppContext) {
        self.inside(cx).simulate_resize(gpui::size(gpui::px(1000.0), gpui::px(1500.0)));
        self.presses("answer-1", cx);
        until(cx, "the sheet", |cx| self.reads(cx, Workspace::has_sheet));
        cx.run_until_parked();
    }

    fn worktrees(&self) -> usize {
        let all = std::fs::read_dir(&self.home).unwrap().flatten();
        all.filter(|it| it.file_name().to_string_lossy().starts_with("shop-wt")).count()
    }
}

fn ends(call: JoinHandle<String>, cx: &mut TestAppContext) -> String {
    until(cx, "an answer", |_| call.is_finished());
    call.join().unwrap()
}

#[gpui::test]
fn a_shell_proposes_nothing(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    rig.sets_proposing(true, cx);
    let mut inside = rig.inside(cx);
    inside.simulate_input("env > ~/making; mv ~/making ~/shell.env");
    inside.simulate_keystrokes("enter");
    until(cx, "what it was given", |_| rig.has("shell.env"));
    let client = Client::of(&rig.home.join("shell.env"));
    assert_eq!(ends(client.calls("task_start", short()), cx), proposal::NO_AGENT);
    assert!(rig.card(cx).is_none());
}

/// Off it is no tool, and a No starts nothing and holds.
#[gpui::test]
fn a_card_asks_first_and_a_no_holds(cx: &mut TestAppContext) {
    let (rig, client) = Rig::proposing(cx);
    assert!(client.tools().contains(&"task_start".to_owned()));
    rig.sets_proposing(false, cx);
    assert!(!client.tools().contains(&"task_start".to_owned()));
    assert_eq!(ends(client.calls("task_start", short()), cx), proposal::OFF);
    rig.sets_proposing(true, cx);
    // What is the person's to choose is refused, not passed over.
    let mut more = short();
    more["isolation"] = json!("none");
    let why = ends(client.calls("task_start", more), cx);
    assert!(why.contains("isolation") && rig.card(cx).is_none(), "{why}");

    let call = rig.proposes(&client, short(), cx);
    let (words, answers) = rig.card(cx).unwrap();
    assert!(words.starts_with("Claude Code proposes a task on fix/cart"), "{words}");
    assert_eq!(answers, [proposal::NOT_NOW, proposal::BUTTON]);
    // It goes to the terminal, as all that is typed.
    cx.executor().advance_clock(Duration::from_secs(2));
    rig.inside(cx).simulate_keystrokes("enter");
    cx.run_until_parked();
    assert!(rig.card(cx).is_some() && !call.is_finished());
    let another = json!({"branch": "fix/other", "task": "Something else"});
    assert_eq!(ends(client.calls("task_start", another), cx), proposal::WAITING);
    rig.presses("answer-0", cx);
    assert_eq!(ends(call, cx), proposal::DECLINED);
    assert!(!rig.reads(cx, Workspace::has_sheet) && rig.worktrees() == 0);
    rig.editing.agents.read_with(cx, |it, _| it.skips(Duration::from_secs(120)));
    let again = ends(client.calls("task_start", short()), cx);
    assert!(again != proposal::DECLINED && rig.card(cx).is_none(), "{again}");
}

/// Three in a row, and no more are asked until the person says so on the pane's bar.
#[gpui::test]
fn after_three_the_person_allows_it_again(cx: &mut TestAppContext) {
    let (rig, client) = Rig::proposing(cx);
    let what = |at: usize| json!({"branch": format!("fix/{at}"), "task": format!("Fix {at}")});
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    let word = |cx: &mut TestAppContext| {
        let says = rig.editing.agents.read_with(cx, |it, _| it.says_of(&pane));
        says.bar.into_iter().find(|it| it.word == HELD)
    };
    for at in 1..=3 {
        assert!(word(cx).is_none());
        let call = rig.proposes(&client, what(at), cx);
        rig.presses("answer-0", cx);
        assert_eq!(ends(call, cx), proposal::DECLINED);
        rig.editing.agents.read_with(cx, |it, _| it.skips(Duration::from_secs(120)));
    }
    let word = word(cx).expect("it is said");
    assert_eq!(word.is, WordIs::Pressed);
    let held = ends(client.calls("task_start", what(4)), cx);
    assert!(held.contains("Allow Again") && rig.card(cx).is_none(), "{held}");
    let host = rig.editing.clone();
    cx.update(|cx| overterm_window::Host::word_pressed(&host, &pane, &word, cx));
    let call = rig.proposes(&client, what(4), cx);
    rig.presses("answer-0", cx);
    assert_eq!(ends(call, cx), proposal::DECLINED);
}

/// Filled in, and only Create makes anything; what comes of it proposes none itself.
#[gpui::test]
fn from_the_proposal_to_the_new_agents_words(cx: &mut TestAppContext) {
    let (rig, client) = Rig::proposing(cx);
    let first = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    let call = rig.proposes(&client, short(), cx);
    rig.proposed_sheet(cx);
    assert!(!call.is_finished() && rig.worktrees() == 0, "nothing is made yet");
    for part in ["who proposed it", "proposed text", "whose words"] {
        assert!(rig.inside(cx).debug_bounds(part).is_some(), "{part}");
    }
    rig.presses("edit the words", cx);
    rig.inside(cx).simulate_input(" Run the tests after.");
    let _ = std::fs::remove_file(rig.home.join("claude.where"));
    let _ = std::fs::remove_file(rig.home.join("claude.said"));
    rig.presses("create", cx);
    let told = ends(call, cx);
    let worktree = rig.home.join("shop-wt-fix-cart");
    assert!(told.contains("branch fix/cart in ") && told.contains("shop-wt-fix-cart"), "{told}");
    assert!(told.contains("the task's text") && !told.contains("Run the tests"), "{told}");
    until(cx, "it has its task", |_| rig.has("claude.said"));
    let said = rig.says("claude.said");
    let whose = "Proposed by Claude Code in another worktree and approved by the person:";
    assert!(said.contains(whose) && said.contains("Run the tests after."), "{said}");
    assert!(!said.contains("\u{1b}[8m") && said.contains("\\u{1B}[8m"), "{said}");
    until(cx, "it is kept", |_| !rig.editing.began.all().is_empty());
    let task = rig.editing.began.all().remove(0);
    let proposer = task.proposer.clone().unwrap();
    assert_eq!(proposer.agent, "Claude Code");
    assert_same(&proposer.checkout, &rig.shop);
    assert!(!task.text.contains("Proposed by"), "the record has the task alone");
    assert_eq!(rig.editing.began.proposed(&proposer.pane, Path::new("/none")), 1);

    // No chains.
    let second = Client::of(&rig.home.join("claude.env"));
    assert!(!second.tools().contains(&"task_start".to_owned()));
    let other = json!({"branch": "fix/more", "task": "Go on"});
    assert_eq!(ends(second.calls("task_start", other.clone()), cx), proposal::NO_CHAINS);
    // As the next start of the app has it, before any file says whose the worktree was.
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    let is_marked = |it: &Entity<TerminalPane>, cx: &mut TestAppContext| {
        rig.editing.agents.read_with(cx, |agents, _| agents.is_proposed(it))
    };
    assert!(is_marked(&pane, cx) && !is_marked(&first, cx));
    let session = rig.window.update(cx, |it, _, cx| it.session(|_| None, |_| None, |_| None, cx));
    let session = session.unwrap();
    let marks: Vec<_> = session.tabs.iter().map(|it| it.pane_started_by_agent.clone()).collect();
    assert_eq!(marks, [None, Some(vec![true])]);
    let next = First::Session(Box::new(session));
    let next = cx.add_window(|window, cx| workspace(&rig.editing, next, window, cx));
    cx.run_until_parked();
    let panes =
        next.update(cx, |it, _, _| it.terminals().map(|it| it.1.clone()).collect::<Vec<_>>());
    let marks: Vec<bool> = panes.unwrap().iter().map(|it| is_marked(it, cx)).collect();
    assert_eq!(marks.iter().filter(|it| **it).count(), 1);
    next.update(cx, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    // A tab that is opened there later has no mark of its own.
    rig.window
        .update(cx, |it, window, cx| {
            let after = it.tabs().selected_id();
            it.open_terminal(Some(worktree.clone()), Opening::Here, after, window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    let third = rig.runs_claude(cx);
    assert_same(rig.says("claude.where").trim(), &worktree);
    assert!(!third.tools().contains(&"task_start".to_owned()));
    assert_eq!(ends(third.calls("task_start", other), cx), proposal::NO_CHAINS);
}

/// What is no more as it was when the card was shown opens nothing.
#[gpui::test]
fn what_changed_while_the_card_waited_opens_nothing(cx: &mut TestAppContext) {
    let (rig, client) = Rig::proposing(cx);
    // The branch was made meanwhile.
    let call = rig.proposes(&client, short(), cx);
    git(&rig.shop, &["branch", "fix/cart"]);
    rig.presses("answer-1", cx);
    let why = ends(call, cx);
    assert!(why.contains("changed while the card waited"), "{why}");
    assert!(!rig.reads(cx, Workspace::has_sheet));
    // No more of it is wanted.
    let other = json!({"branch": "fix/other", "task": "Something else"});
    let call = rig.proposes(&client, other, cx);
    rig.sets_proposing(false, cx);
    rig.presses("answer-1", cx);
    let why = ends(call, cx);
    assert!(why.contains("turned off") && !rig.reads(cx, Workspace::has_sheet), "{why}");
    rig.sets_proposing(true, cx);
    // Another sheet stands there.
    let call = rig.proposes(&client, short(), cx);
    rig.inside(cx).dispatch_action(NewTaskCommand);
    until(cx, "his own sheet", |cx| rig.reads(cx, Workspace::has_sheet));
    let id = rig.editing.agents.read_with(cx, |it, _| it.bridge().upgrade().unwrap());
    let question = id.questions().remove(0);
    id.answer(question.id, &overterm_bridge::Reply::Yes(String::new())).unwrap();
    assert_eq!(ends(call, cx), TAKEN);
}

/// A sheet that was closed is a No.
#[gpui::test]
fn a_closed_sheet_is_a_no(cx: &mut TestAppContext) {
    let (rig, client) = Rig::proposing(cx);
    let call = rig.proposes(&client, short(), cx);
    rig.proposed_sheet(cx);
    rig.inside(cx).simulate_keystrokes("escape");
    assert_eq!(ends(call, cx), proposal::DECLINED);
    assert!(!rig.reads(cx, Workspace::has_sheet) && rig.worktrees() == 0);
}
