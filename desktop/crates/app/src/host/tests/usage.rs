//! A budget that an agent has passed: its tab says so, and whether to stop it is asked
//! where the person wants that, one question after the other.

use std::path::Path;
use std::time::Duration;

use jiff::{SignedDuration, Timestamp};
use overterm_platform::Folder;
use overterm_settings::value::Value;
use overterm_usage_view::USAGE;
use overterm_window::Question;
use serde_json::json;

use super::moving::until;
use super::*;

/// What Claude Code writes of a conversation that cost some fifty dollars.
fn spends(home: &Path, folder: &Path, session: &str) {
    let name = folder.to_string_lossy().replace(|it: char| !it.is_ascii_alphanumeric(), "-");
    let project = home.join(".claude/projects").join(name);
    std::fs::create_dir_all(&project).unwrap();
    let at = Timestamp::now().checked_sub(SignedDuration::from_secs(1)).unwrap();
    let usage = json!({"input_tokens": 1_000, "output_tokens": 2_000_000});
    let message = json!({"id": session, "model": "claude-opus-5", "usage": usage});
    let line = json!({"type": "assistant", "timestamp": at.to_string(), "cwd": folder,
        "sessionId": session, "message": message});
    std::fs::write(project.join(format!("{session}.jsonl")), format!("{line}\n")).unwrap();
}

fn asked(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> Option<Question> {
    window.update(cx, |it, _, _| it.question().cloned()).unwrap()
}

fn answers(window: WindowHandle<Workspace>, answer: usize, cx: &mut TestAppContext) {
    window.update(cx, |it, window, cx| it.answer(Some(answer), window, cx)).unwrap();
    cx.run_until_parked();
}

#[gpui::test]
fn a_task_past_its_budget_is_said_and_may_be_stopped(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    let home = editing.launch.platform.folders().make(Folder::Home).unwrap();
    let folders = ["shop", "site"].map(|name| {
        let folder = home.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        folder.canonicalize().unwrap()
    });
    let agent = home.join("claude");
    std::os::unix::fs::symlink(std::env::current_exe().unwrap(), &agent).unwrap();
    let first = First::Terminal(Some(folders[0].clone()));
    let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
    cx.run_until_parked();
    window.update(cx, |_, window, _| window.activate_window()).unwrap();
    for (at, folder) in folders.iter().enumerate() {
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        if at > 0 {
            window.update(&mut inside, |it, window, cx| it.new_tab(window, cx)).unwrap();
        }
        let line = format!(
            "cd '{}'; '{}' --exact --ignored host::tests::info::waits_a_while",
            folder.display(),
            agent.display()
        );
        inside.simulate_input(&line);
        inside.simulate_keystrokes("enter");
        spends(&home, folder, ["a1b2c3d4", "e5f60718"][at]);
    }
    let readings = editing.panes.read_with(cx, |it, _| it.readings().clone());
    until(cx, "both run", |cx| {
        let sampler = readings.read_with(cx, |it, _| it.sampler().clone());
        let census = sampler.census(Duration::ZERO);
        census.is_some_and(|it| it.panes.iter().filter(|it| it.agent.is_some()).count() == 2)
    });
    // Somebody else's question stands there: it isn't lost for this.
    let other = Question { title: "Another".into(), words: "".into(), answers: vec!["Yes".into()] };
    window.update(cx, |it, window, cx| it.ask_corner(other, |_, _, _, _| {}, window, cx)).unwrap();
    editing.settings.update(cx, |it, cx| {
        it.set("general.usageBudgetStop", Some(Value::Bool(true)), cx);
        it.set("general.usageTaskBudget", Some(Value::Int(5)), cx);
    });
    let marked = |cx: &mut TestAppContext| {
        let marked = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
            let notes = it.tabs().iter().filter_map(|it| it.activity.note());
            notes.map(str::to_owned).collect::<Vec<_>>()
        };
        window.update(cx, marked).unwrap()
    };
    until(cx, "both tabs say so", |cx| marked(cx).len() == 2);
    let says = marked(cx);
    assert!(says[0].starts_with("Claude session in shop: ≈ $"), "{says:?}");
    assert!(says[1].ends_with("past your $5.00 a task"), "{says:?}");
    assert_eq!(asked(window, cx).unwrap().title, "Another");
    answers(window, 0, cx);
    let mut titles = Vec::new();
    for answer in [1, 0] {
        until(cx, "it is asked", |cx| asked(window, cx).is_some());
        let question = asked(window, cx).unwrap();
        assert!(question.title.starts_with("Stop Claude Code in “"), "{question:?}");
        assert!(question.words.contains("not your bill"), "{question:?}");
        titles.push(question.words);
        answers(window, answer, cx);
    }
    assert_ne!(titles[0], titles[1], "each is asked about once");
    // Nothing is sent before Activity's own question.
    until(cx, "it asks once more", |cx| {
        window.update(cx, |it, _, cx| it.confirmation(cx).is_some()).unwrap()
    });
    let census = readings.read_with(cx, |it, _| it.sampler().clone()).census(Duration::ZERO);
    assert_eq!(census.unwrap().panes.iter().filter(|it| it.agent.is_some()).count(), 2);
    // A notice of it leads to the page, and a second one doesn't put it away.
    for _ in 0..2 {
        cx.update(crate::usage::show);
        cx.run_until_parked();
        let shown = window.update(cx, |it, _, _| it.shown_aside().map(|it| it.about().id));
        assert_eq!(shown.unwrap(), Some(USAGE.id));
    }
    editing.launch.processes.shutdown(Duration::from_millis(200));
}
