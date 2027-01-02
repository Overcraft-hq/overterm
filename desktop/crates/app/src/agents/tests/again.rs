//! Agents of the last time, that go on in the same panes: the app is quit and opened
//! again in the same made-up home.

use std::fs;

use overterm_layout::Session;
use overterm_platform::Platform;
use overterm_window::commands::{NewClaudeTab, NewCodexTab};
use tempfile::TempDir;

use super::starting::{Rig, furnished, zsh};
use super::*;
use crate::APP;

const OWN: &str = "0f1e2d3c-0000-4000-8000-000000000001";

/// As Claude Code does: what it is called by while it runs is in a file of its number, and
/// what was said in a log of its folder. Its words are there once it has its own
/// name, and it isn't bash any more: a look at a process that runs the same program as at
/// the last one doesn't read its words anew. `~/quiet`: nobody has asked it anything yet;
/// `~/gone`: it finds no conversation. A shell reads for it: that one goes on with it
/// after it was stopped.
fn claude() -> String {
    format!(
        r#"#!/bin/bash
if [ -e ~/gone ] && [ "$1" = --resume ]; then echo "No conversation found"; exit 1; fi
mkdir -p ~/.claude/sessions
echo "{{\"pid\": $$, \"sessionId\": \"{OWN}\"}}" > ~/.claude/sessions/$$.json
folder=~/.claude/projects/$(pwd -P | sed 's/[^a-zA-Z0-9]/-/g')
[ -e ~/quiet ] || {{ mkdir -p "$folder"; echo '{{}}' > "$folder/{OWN}.jsonl"; }}
printf '%s\0' "$@" > ~/claude.making
exec -a claude /usr/bin/awk 'BEGIN {{ system("mv ~/claude.making ~/claude.words; read line") }}'
"#
    )
}

const CODEX: &str = r#"#!/bin/bash
printf '%s\0' "$@" > ~/codex.making
exec -a codex /usr/bin/awk 'BEGIN { system("mv ~/codex.making ~/codex.words"); getline < "-" }'
"#;

/// The app as it is started in the home below `root`, with what was left there.
pub(super) fn opened(root: &TempDir, cx: &mut TestAppContext) -> Rig {
    opened_with(root, "", cx)
}

/// `files` are what his shell reads as it starts, besides where the agents are.
pub(super) fn opened_with(root: &TempDir, files: &str, cx: &mut TestAppContext) -> Rig {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut launch = crate::isolated();
    launch.platform = Platform::isolated_in(APP, root.path()).unwrap();
    launch.shell = Some(zsh().into());
    let editing = cx.update(|cx| Editing::isolated_in(launch, cx));
    let home = furnished(&editing, zsh(), files);
    for (name, text) in [("claude", claude()), ("codex", CODEX.to_owned())] {
        fs::write(home.join("bin").join(name), text).unwrap();
    }
    let left = cx.update(|cx| editing.session.update(cx, |it, cx| it.left(cx)));
    let first = match left.into_iter().next() {
        Some(session) => First::Session(Box::new(session)),
        None => First::Terminal(None),
    };
    let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
    window.update(cx, |_, window, _| window.activate_window()).unwrap();
    cx.run_until_parked();
    Rig { editing, window, home }
}

fn file(rig: &Rig) -> Session {
    let support = rig.editing.launch.platform.folders().path(Folder::Support).to_owned();
    serde_json::from_slice(&fs::read(support.join("session.json")).unwrap()).unwrap()
}

pub(super) fn quits(rig: &Rig, cx: &mut TestAppContext) -> Session {
    cx.update(|cx| rig.editing.session.update(cx, |it, cx| it.quits(cx)));
    let _ = rig.window.update(cx, |_, window, _| window.remove_window());
    cx.run_until_parked();
    file(rig)
}

/// Each tab's agent, as the file has it.
fn kept(session: &Session) -> Vec<Option<(String, Option<String>, bool)>> {
    let of = |it: &overterm_layout::SavedTab| {
        let agent = it.pane_agents.clone()?.remove(0)?;
        Some((agent.agent, agent.session, agent.is_new))
    };
    session.tabs.iter().map(of).collect()
}

fn agent(name: &str, session: Option<&str>) -> Option<(String, Option<String>, bool)> {
    Some((name.to_owned(), session.map(str::to_owned), false))
}

/// The line was typed, and its program runs.
pub(super) fn runs(rig: &Rig, cx: &mut TestAppContext) {
    until(cx, "it is over with that", |cx| {
        let pane = rig.front(cx).entity_id();
        rig.editing.agents.read_with(cx, |it, _| it.started.get(&pane).is_some_and(Started::runs))
    });
}

fn selects(rig: &Rig, at: usize, cx: &mut TestAppContext) {
    let go = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        let tab = it.tabs().iter().nth(at).unwrap().id;
        it.go_to(tab, window, cx);
    };
    rig.window.update(cx, go).unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn each_goes_on_with_its_own_conversation(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    rig.does(NewCodexTab, cx);
    rig.words("codex", cx);
    runs(&rig, cx);
    rig.does(NewClaudeTab, cx);
    rig.words("claude", cx);
    runs(&rig, cx);
    let all = vec![None, agent("codex", None), agent("claude", Some(OWN))];
    assert_eq!(kept(&quits(&rig, cx)), all);

    // Quit at once, before the second tab was looked at: it is still to go on.
    let rig = opened(&root, cx);
    assert_eq!(kept(&quits(&rig, cx)), all);

    let rig = opened(&root, cx);
    let words = rig.words("claude", cx);
    assert_eq!(words[..2], ["--resume", OWN]);
    assert!(words.contains(&"--disallowedTools".to_owned()), "guarded anew: {words:?}");
    assert!(!rig.home.join("codex.words").exists(), "nobody looked at it yet");
    selects(&rig, 1, cx);
    assert_eq!(rig.words("codex", cx)[..2], ["resume", "--last"]);
    runs(&rig, cx);
    // One that has ended isn't started the next time.
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "it is over", |cx| {
        let pane = rig.front(cx).entity_id();
        rig.editing.agents.read_with(cx, |it, _| !it.started.contains_key(&pane))
    });
    assert_eq!(kept(&quits(&rig, cx)), [None, None, agent("claude", Some(OWN))]);
}

/// The app may stay without a window, and its last one is what comes back.
#[gpui::test]
fn the_last_window_says_it_as_it_goes(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    rig.does(NewClaudeTab, cx);
    rig.words("claude", cx);
    runs(&rig, cx);
    rig.window.update(cx, |it, window, cx| it.close_window(window, cx)).unwrap();
    until(cx, "it asks first", |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Close Window");
    until(cx, "it is closed", |cx| cx.windows().is_empty());
    assert_eq!(kept(&file(&rig)).get(1), Some(&agent("claude", Some(OWN))));
}

/// An app that is killed has said it a second after.
#[gpui::test]
fn it_is_written_as_it_runs(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    rig.does(NewClaudeTab, cx);
    rig.words("claude", cx);
    until(cx, "it is in the file", |cx| {
        cx.executor().advance_clock(Duration::from_secs(1));
        kept(&file(&rig)).get(1) == Some(&agent("claude", Some(OWN)))
    });
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "it is gone from there", |cx| {
        cx.executor().advance_clock(Duration::from_secs(1));
        kept(&file(&rig)) == [None, None]
    });
}

/// A tab that is closed and opened again has a shell, and nobody starts anything there.
#[gpui::test]
fn a_tab_opened_again_starts_no_agent(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    rig.sets(r#"{ "general.closeGrace": 0 }"#, cx);
    rig.does(NewClaudeTab, cx);
    rig.words("claude", cx);
    runs(&rig, cx);
    let gone = rig.front(cx).entity_id();
    let closes = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        let tab = it.tabs().selected_id().unwrap();
        it.close_tabs(vec![tab], window, cx);
    };
    rig.window.update(cx, closes).unwrap();
    cx.run_until_parked();
    until(cx, "it asks first", |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Close Tab");
    let is_over = |it: &mut Workspace| it.tabs().len() == 1 && it.tabs().closing().is_empty();
    until(cx, "it is over", |cx| rig.window.update(cx, |it, _, _| is_over(it)).unwrap());
    rig.does(ReopenTab, cx);
    assert_ne!(rig.front(cx).entity_id(), gone, "another terminal");
    rig.ready(cx);
    assert!(rig.editing.agents.read_with(cx, |it, _| it.started.is_empty()));
    assert!(!rig.home.join("claude.words").exists());
}

#[gpui::test]
fn one_that_was_asked_nothing_begins_anew(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    fs::write(rig.home.join("quiet"), "").unwrap();
    rig.does(NewClaudeTab, cx);
    rig.words("claude", cx);
    runs(&rig, cx);
    assert_eq!(kept(&quits(&rig, cx))[1], Some(("claude".to_owned(), None, true)));
    let rig = opened(&root, cx);
    assert!(!rig.words("claude", cx).iter().any(|it| it == "--resume" || it == "--continue"));
}

#[gpui::test]
fn a_conversation_that_is_gone_is_said(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    rig.does(NewClaudeTab, cx);
    rig.words("claude", cx);
    runs(&rig, cx);
    quits(&rig, cx);
    fs::write(rig.home.join("gone"), "").unwrap();
    let rig = opened(&root, cx);
    until(cx, "it says so", |cx| rig.bar(cx).first().is_some_and(|it| it.is == WordIs::Pressed));
    let word = rig.bar(cx).remove(0);
    assert_eq!(word.word, "Claude Code didn’t go on", "{}", word.says);
    let says = word.says;
    assert!(says.starts_with("It ended at once with 1: its conversation may be gone."), "{says}");
    assert!(says.ends_with(" Press to start a new one."), "{says}");
    rig.presses_the_word(cx);
    assert_ne!(rig.words("claude", cx)[0], "--resume");
}

#[gpui::test]
fn it_goes_on_only_in_its_folder(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    let folder = rig.home.join("work");
    fs::create_dir(&folder).unwrap();
    rig.ready(cx);
    rig.inside(cx).simulate_input("cd work");
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "it is there", |cx| {
        let pane = rig.front(cx);
        let is_there =
            |it: &mut Workspace| it.folder_of(&pane).is_some_and(|it| it.ends_with("work"));
        rig.window.update(cx, |it, _, _| is_there(it)).unwrap()
    });
    rig.does(NewClaudeTab, cx);
    rig.words("claude", cx);
    runs(&rig, cx);
    quits(&rig, cx);
    fs::remove_dir(&folder).unwrap();
    let rig = opened(&root, cx);
    until(cx, "it says so", |cx| !rig.bar(cx).is_empty() && rig.bar(cx)[0].is == WordIs::Pressed);
    let says = rig.bar(cx).remove(0).says;
    assert!(says.starts_with("The folder of its conversation isn’t there any more: "), "{says}");
    assert!(!rig.home.join("claude.words").exists());
}

#[gpui::test]
fn nothing_goes_on_where_nothing_is_to_come_back(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let rig = opened(&root, cx);
    rig.does(NewClaudeTab, cx);
    rig.words("claude", cx);
    runs(&rig, cx);
    quits(&rig, cx);
    let file = rig.editing.settings.read_with(cx, |it, _| it.file().to_owned());
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, r#"{ "general.restoreTabs": false }"#).unwrap();
    let rig = opened(&root, cx);
    rig.ready(cx);
    assert_eq!(rig.window.update(cx, |it, _, _| it.tabs().len()).unwrap(), 1);
    assert!(rig.editing.agents.read_with(cx, |it, _| it.started.is_empty()));
}
