//! Agents that are to be isolated, and what is said of one that isn't.

use overterm_agents::start::Conversation;
use overterm_settings::value::Value;
use overterm_window::commands::NewClaudeTab;

use super::again::{opened, quits, runs};
use super::starting::{Rig, zsh};
use super::*;

const TOLD: &str = "The user asked for this agent to be isolated";

fn asks(rig: &Rig, cx: &mut TestAppContext) -> Option<(String, String)> {
    let asks =
        |it: &mut Workspace| it.question().map(|it| (it.title.to_string(), it.words.to_string()));
    rig.window.update(cx, |it, _, _| asks(it)).unwrap()
}

fn answers(rig: &Rig, answer: usize, cx: &mut TestAppContext) {
    rig.window.update(cx, |it, window, cx| it.answer(Some(answer), window, cx)).unwrap();
    cx.run_until_parked();
}

/// Nobody can say what an agent is held from there, on no system.
fn breaks_the_checkout(rig: &Rig) {
    std::fs::write(rig.home.join(".git"), "nonsense").unwrap();
}

fn starts(rig: &Rig, agent: overterm_activity::agent::Agent, cx: &mut TestAppContext) {
    let pane = rig.front(cx);
    rig.editing
        .agents
        .update(cx, |it, cx| it.start(&pane, agent, Conversation::New, way_of(true, None), cx));
    cx.run_until_parked();
}

/// What the pane's agent hears of itself beside its tools.
fn told(rig: &Rig, cx: &mut TestAppContext) -> Option<String> {
    let pane = rig.front(cx).entity_id();
    rig.editing.agents.read_with(cx, |it, _| it.known.told(&it.names[&pane]))
}

fn labels(rig: &Rig, cx: &mut TestAppContext) -> Vec<String> {
    rig.bar(cx).into_iter().map(|it| it.word.to_string()).collect()
}

#[gpui::test]
fn one_that_cant_be_is_refused_until_he_says_so(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", "", cx);
    breaks_the_checkout(&rig);
    starts(&rig, overterm_activity::agent::Agent::Claude, cx);
    until(cx, "it asks", |cx| asks(&rig, cx).is_some());
    let (title, words) = asks(&rig, cx).unwrap();
    assert_eq!(title, "Claude Code can’t be isolated here.");
    assert!(words.starts_with("It isn’t started: "), "{words}");
    assert!(words.ends_with(" Its commands could do what you can."), "{words}");
    // He doesn't want it then. The bar says why it isn't there, and a press asks again.
    answers(&rig, 1, cx);
    assert!(asks(&rig, cx).is_none() && !rig.home.join("claude.words").exists());
    let word = rig.bar(cx).remove(0);
    assert_eq!(word.word, "Claude Code wasn’t started");
    assert!(word.says.starts_with("It is to be isolated, and can’t be: "), "{word:?}");
    rig.presses_the_word(cx);
    assert_eq!(asks(&rig, cx).unwrap().0, title);
    answers(&rig, 0, cx);
    rig.words("claude", cx);
    until(cx, "it is over with that", |cx| labels(&rig, cx) == ["Not isolated"]);
    assert!(told(&rig, cx).unwrap().starts_with(TOLD));
    // For as long as it lives.
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "it is over", |cx| labels(&rig, cx).is_empty());
    assert_eq!(told(&rig, cx), None);
    // It was for that one start.
    starts(&rig, overterm_activity::agent::Agent::Claude, cx);
    until(cx, "it asks again", |cx| asks(&rig, cx).is_some());
    assert!(!rig.home.join("claude.words").exists());
}

/// He allowed what he read, and nothing else that came in between.
#[gpui::test]
fn another_reason_is_asked_about_anew(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", "", cx);
    breaks_the_checkout(&rig);
    starts(&rig, overterm_activity::agent::Agent::Claude, cx);
    until(cx, "it asks", |cx| asks(&rig, cx).is_some());
    let read = asks(&rig, cx).unwrap().1;
    let pane = rig.front(cx);
    rig.editing.settings.update(cx, |it, cx| {
        it.set("agents.claudeArguments", Some(Value::String("--settings his.json".into())), cx);
    });
    // It is written beside the interface, and holds from then on.
    until(cx, "it holds", |cx| {
        rig.editing.settings.read_with(cx, |it, _| it.is_set("agents.claudeArguments"))
    });
    answers(&rig, 0, cx);
    until(cx, "it asks anew", |cx| asks(&rig, cx).is_some_and(|it| it.1 != read));
    let words = asks(&rig, cx).unwrap().1;
    assert!(words.contains("your own words for Claude have --settings"), "{words}");
    assert!(!rig.home.join("claude.words").exists());
    assert_eq!(pane, rig.front(cx));
}

/// Control-Z gives the shell its terminal back, as an end does. It lives on, and is still one
/// that was to be isolated: when it has the terminal again, and the next time that the app
/// starts.
#[gpui::test]
fn one_that_was_stopped_is_still_what_it_was(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    breaks_the_checkout(&rig);
    starts(&rig, overterm_activity::agent::Agent::Claude, cx);
    until(cx, "it asks", |cx| asks(&rig, cx).is_some());
    answers(&rig, 0, cx);
    rig.words("claude", cx);
    until(cx, "it runs", |cx| labels(&rig, cx) == ["Not isolated"]);

    let line = |line: &str, cx: &mut TestAppContext| {
        rig.ready(cx);
        rig.inside(cx).simulate_input(line);
        rig.inside(cx).simulate_keystrokes("enter");
    };
    // The shell's own command says nothing of it, and nothing is said of the shell.
    rig.inside(cx).simulate_keystrokes("ctrl-z");
    until(cx, "it is stopped", |cx| labels(&rig, cx).is_empty());
    line("false; echo done > ~/done", cx);
    until(cx, "the shell goes on", |_| rig.home.join("done").exists());
    rig.ready(cx);
    assert_eq!((labels(&rig, cx), told(&rig, cx)), (Vec::new(), None));
    line("fg", cx);
    until(cx, "it is back", |cx| labels(&rig, cx) == ["Not isolated"]);
    assert!(told(&rig, cx).unwrap().starts_with(TOLD));

    rig.inside(cx).simulate_keystrokes("ctrl-z");
    until(cx, "it is stopped again", |cx| labels(&rig, cx).is_empty());
    let session = quits(&rig, cx);
    let kept = session.tabs[0].pane_agents.clone().unwrap().remove(0).unwrap();
    assert_eq!(kept.isolation.as_deref(), Some("sandbox"));
}

/// One of a menu's lines is enough to ask for it.
#[gpui::test]
fn a_tab_from_the_menu_is_held_or_asked_about(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", "", cx);
    let host = rig.editing.clone();
    let pane = rig.window.update(cx, |_, window, cx| {
        let claude = overterm_activity::agent::Agent::Claude;
        overterm_window::Host::new_agent(&host, claude, true, None, window, cx)
    });
    let pane = pane.unwrap().unwrap();
    let is_to_be = rig
        .editing
        .agents
        .read_with(cx, |it, _| it.started[&pane.entity_id()].isolated().map(str::to_owned));
    assert_eq!(is_to_be.as_deref(), Some("sandbox"));
    // What a task that it proposes begins with is no weaker.
    let is_known = rig.editing.agents.read_with(cx, |it, _| {
        let tag = &it.names[&pane.entity_id()];
        it.known.panes()[tag].is_isolated
    });
    assert!(is_known);
}

/// One that nobody asked it for says nothing of it.
#[gpui::test]
fn who_wasnt_to_be_isolated_is_told_nothing(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", "", cx);
    rig.does(NewClaudeTab, cx);
    rig.words("claude", cx);
    runs(&rig, cx);
    assert_eq!((labels(&rig, cx), told(&rig, cx)), (Vec::new(), None));
}

/// Both were seen to hold there. These are made up, and only their words are looked at.
#[cfg(target_os = "macos")]
#[gpui::test]
fn one_that_can_be_is_held(cx: &mut TestAppContext) {
    let rig = Rig::new(zsh(), "{}", "", cx);
    starts(&rig, overterm_activity::agent::Agent::Codex, cx);
    let words = rig.words("codex", cx);
    assert!(words.iter().any(|it| it.contains("permissions")), "{words:?}");
    until(cx, "it is over with that", |cx| labels(&rig, cx).contains(&"Isolated".to_owned()));
    assert_eq!((told(&rig, cx), asks(&rig, cx)), (None, None));

    let rig = Rig::new(zsh(), "{}", "", cx);
    starts(&rig, overterm_activity::agent::Agent::Claude, cx);
    let words = rig.words("claude", cx);
    assert!(words.iter().any(|it| it.contains("claude-sandbox-")), "{words:?}");
    until(cx, "it is over with that", |cx| labels(&rig, cx).contains(&"Isolated".to_owned()));
}

/// The next time it is to be isolated again, and Start Anyway isn't remembered.
#[gpui::test]
fn one_of_the_last_time_is_asked_about_alike(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    breaks_the_checkout(&rig);
    starts(&rig, overterm_activity::agent::Agent::Claude, cx);
    until(cx, "it asks", |cx| asks(&rig, cx).is_some());
    answers(&rig, 0, cx);
    rig.words("claude", cx);
    runs(&rig, cx);
    let how = |session: &overterm_layout::Session| {
        session.tabs[0].pane_agents.clone().unwrap().remove(0).unwrap().isolation
    };
    let session = quits(&rig, cx);
    assert_eq!(how(&session).as_deref(), Some("sandbox"));

    let rig = opened(&root, cx);
    until(cx, "it asks", |cx| asks(&rig, cx).is_some());
    assert!(!rig.home.join("claude.words").exists());
    // Whoever quits over that question is asked it the next time.
    let session = quits(&rig, cx);
    assert_eq!(how(&session).as_deref(), Some("sandbox"));

    // A way that isn't here is none, and isn't left out unsaid.
    let file = rig.editing.launch.platform.folders().path(Folder::Support).join("session.json");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, text.replace("\"sandbox\"", "\"jail\"")).unwrap();
    let rig = opened(&root, cx);
    until(cx, "it asks", |cx| asks(&rig, cx).is_some());
    let words = asks(&rig, cx).unwrap().1;
    assert!(words.contains("no such way to isolate"), "{words}");
    let session = quits(&rig, cx);
    assert_eq!(how(&session).as_deref(), Some("jail"));
}
