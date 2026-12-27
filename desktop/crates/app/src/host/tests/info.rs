//! Tab Info over a real shell: what it starts is in the tab, also when it has
//! left it.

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
