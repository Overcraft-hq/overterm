//! A real shell with what it starts: Tab Info finds that in the tab, also when
//! it has left it; and all of it is stopped with the tab and goes on with it.

use std::time::Duration;

use overterm_activity::context::TabId as Tab;
use overterm_activity::tab::TabRuns;

use super::moving::until;
use super::*;

/// A program of ours for the shell to start: one of the system's own doesn't
/// tell a Mac what is in its environment.
#[test]
#[ignore = "another test starts it"]
fn waits_a_while() {
    std::thread::sleep(Duration::from_secs(30));
}

#[gpui::test]
fn what_runs_in_a_tab_is_found(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    let window = cx.add_window(|window, cx| workspace(&editing, First::Terminal(None), window, cx));
    cx.run_until_parked();
    window.update(cx, |_, window, _| window.activate_window()).unwrap();
    let own = std::env::current_exe().unwrap();
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    let waits = "--exact host::tests::info::waits_a_while --ignored";
    // The second's parent is over at once.
    let line = format!("own='{}'; \"$own\" {waits} & ", own.display());
    let line = line + &format!("(nohup \"$own\" {waits} >/dev/null 2>&1 & echo it is $! .)");
    inside.simulate_input(&line);
    inside.simulate_keystrokes("enter");
    let text = |cx: &mut TestAppContext| {
        let text = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
            it.front_terminal().unwrap().read(cx).text().replace('\n', "")
        };
        window.update(cx, text).unwrap()
    };
    let number = |cx: &mut TestAppContext| -> Option<u32> {
        let text = text(cx);
        let after = text.rsplit_once("it is ")?.1;
        after.split_once(" .")?.0.parse().ok()
    };
    until(cx, "the shell answers", |cx| number(cx).is_some());
    let left = number(cx).unwrap();

    let readings = editing.panes.read_with(cx, |it, _| it.readings().clone());
    assert!(readings.read_with(cx, |it, _| it.sampler().latest().is_none()), "nobody looked");
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(overterm_window::commands::TabInfo);
    let tab = window.update(cx, |it, _, _| it.tabs().selected_id().unwrap()).unwrap();
    let runs = |cx: &mut TestAppContext| {
        let latest = readings.read_with(cx, |it, _| it.sampler().latest())?;
        TabRuns::of(Tab(tab.number()), &latest)
    };
    let found = |cx: &mut TestAppContext| {
        let lines = runs(cx).map(|mut it| it.panes.remove(0).lines).unwrap_or_default();
        lines.iter().any(|it| it.has_left && it.id.pid == left)
    };
    until(cx, "the one that left is found", found);
    let lines = runs(cx).unwrap().panes.remove(0).lines;
    assert!(lines[0].is_shell && lines[0].depth == 0, "{lines:?}");
    assert!(lines.iter().any(|it| !it.has_left && it.depth == 1), "{lines:?}");
    // Away with it by the same key, and with that nobody looks.
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(overterm_window::commands::TabInfo);
    inside.simulate_input(&format!("kill %1 {left}; echo en''ded"));
    inside.simulate_keystrokes("enter");
    until(cx, "both are ended", |cx| text(cx).contains("ended"));
}

/// In a tab of its own, in the folder, once; and nobody pressed Return.
#[gpui::test]
fn a_line_is_typed_and_not_run(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "a").unwrap();
    let window = open_of(&editing, file, cx);
    let line = "echo ran; pwd";
    let types = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        type_in(it, folder.path().to_owned(), line, false, window, cx);
        window.activate_window();
    };
    window.update(cx, types).unwrap();
    let text = |cx: &mut TestAppContext| {
        cx.executor().advance_clock(MOMENT);
        let text = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
            it.front_terminal().unwrap().read(cx).text()
        };
        window.update(cx, text).unwrap()
    };
    until(cx, "it is typed", |cx| text(cx).contains(line));
    assert_eq!(text(cx).matches("echo ran").count(), 1);
    assert_eq!(tabs(window, cx).len(), 2);
    VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("enter");
    until(cx, "it runs when one says so", |cx| {
        let text = text(cx);
        let name = folder.path().file_name().unwrap().to_str().unwrap();
        text.lines().any(|it| it.trim_end() == "ran") && text.replace('\n', "").contains(name)
    });
    // What was said yes to already runs at once.
    let runs = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
        type_in(it, folder.path().to_owned(), "echo at once", true, window, cx);
    };
    window.update(cx, runs).unwrap();
    until(cx, "it runs", |cx| text(cx).lines().any(|it| it.trim_end() == "at once"));
}

/// Stopped in the middle of a job, and the job has the terminal still when it
/// goes on: the shell never saw it stop.
#[gpui::test]
fn a_tab_is_suspended_and_goes_on(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    let window = cx.add_window(|window, cx| workspace(&editing, First::Terminal(None), window, cx));
    cx.run_until_parked();
    window.update(cx, |_, window, _| window.activate_window()).unwrap();
    let types = |line: &str, cx: &mut TestAppContext| {
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.simulate_input(line);
        inside.simulate_keystrokes("enter");
    };
    let text = |cx: &mut TestAppContext| {
        let text = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
            it.front_terminal().unwrap().read(cx).text()
        };
        window.update(cx, text).unwrap()
    };
    let lines = |cx: &mut TestAppContext| text(cx).matches("tick").count();
    let presses = |cx: &mut TestAppContext| {
        VisualTestContext::from_window(window.into(), cx)
            .dispatch_action(overterm_window::commands::SuspendTab);
    };
    types("while :; do echo ti''ck; sleep 0.05; done", cx);
    until(cx, "it runs", |cx| lines(cx) > 2);
    let state = |cx: &mut TestAppContext| {
        let root = window.update(cx, |it, _, cx| it.front_terminal().unwrap().read(cx).root());
        let id = overterm_activity::system::id_of(root.unwrap().unwrap()).unwrap();
        overterm_activity::system::here().process(id.pid).unwrap().is_stopped()
    };
    assert!(!state(cx));
    presses(cx);
    until(cx, "its shell is stopped", state);
    until(cx, "the window knows", |cx| {
        window.update(cx, |it, _, _| it.is_front_suspended()).unwrap()
    });
    // What was printed before that is there, and no more comes.
    std::thread::sleep(Duration::from_millis(200));
    cx.run_until_parked();
    let before = text(cx);
    // Typed over it: nobody hears it, not later either.
    types("echo un''heard", cx);
    std::thread::sleep(Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(text(cx), before);
    presses(cx);
    until(cx, "its shell goes on", |cx| !state(cx));
    until(cx, "the job goes on", |cx| text(cx) != before);
    // Control-C is the job's, which has the terminal: then the shell is there.
    // A shell gives each program of its loop the terminal, and one that is pressed
    // between two of them is nobody's: again, as a person does.
    let mut looks = 0;
    until(cx, "the shell has its prompt", |cx| {
        let is_there = text(cx).trim_end().ends_with(['$', '#']);
        if !is_there && looks % 20 == 0 {
            VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("ctrl-c");
        }
        looks += 1;
        is_there
    });
    types("echo the sh''ell; jobs", cx);
    until(cx, "the shell answers", |cx| text(cx).contains("the shell"));
    let after = text(cx);
    assert!(!after.contains("unheard") && !after.contains("Stopped"), "{after}");

    // One that is closed while it is stopped ends all the same.
    presses(cx);
    until(cx, "it is stopped again", state);
    let root = window.update(cx, |it, _, cx| it.front_terminal().unwrap().read(cx).root());
    let root = root.unwrap().unwrap();
    window.update(cx, |_, window, _| window.remove_window()).unwrap();
    let is_there = overterm_platform::process::ProcessId::of;
    until(cx, "its shell is gone", |cx| {
        cx.update(|_| {});
        is_there(root.pid()) != Some(root)
    });
}
