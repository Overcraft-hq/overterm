//! A real shell with what it starts: Tab Info finds that in the tab, also when
//! it has left it; and all of it is stopped with the tab and goes on with it.

use std::time::Duration;

use gpui::WindowVisibility;
use overterm_activity::context::TabId as Tab;
use overterm_activity::snapshot::Demand;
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

/// As an agent: it begins another program, and ends once it is told to.
#[cfg(unix)]
#[test]
#[ignore = "another test starts it"]
fn begins_another_and_waits_for_a_line() {
    use std::process::{Command, Stdio};
    let mut another = Command::new(std::env::current_exe().unwrap());
    another.args(["--exact", "host::tests::info::waits_a_while", "--ignored"]);
    another.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    // It ends by itself, after this one.
    drop(another.spawn().unwrap());
    eprintln!("it is there");
    std::io::stdin().read_line(&mut String::new()).unwrap();
}

/// The whole way: a real program with an agent's name ends in a pane, and what it began
/// is said on its tab with nobody looking at any page.
#[cfg(unix)]
#[gpui::test]
fn what_an_agent_leaves_is_said_on_its_tab(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    cx.update(|cx| editing.says_what_happens(cx));
    let window = cx.add_window(|window, cx| workspace(&editing, First::Terminal(None), window, cx));
    cx.run_until_parked();
    window.update(cx, |_, window, _| window.activate_window()).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let agent = folder.path().join("claude");
    std::os::unix::fs::symlink(std::env::current_exe().unwrap(), &agent).unwrap();
    // As a shell with its marks says it.
    let line = format!(
        "printf '\\033]133;C;cmdline_url=claude\\007'; '{}' --exact --nocapture --ignored \
         host::tests::info::begins_another_and_waits_for_a_line; printf '\\033]133;D;0\\007'",
        agent.display()
    );
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_input(&line);
    inside.simulate_keystrokes("enter");
    let text = |cx: &mut TestAppContext| {
        let text = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
            it.front_terminal().unwrap().read(cx).text()
        };
        window.update(cx, text).unwrap()
    };
    until(cx, "it runs", |cx| text(cx).contains("it is there"));
    let readings = editing.panes.read_with(cx, |it, _| it.readings().clone());
    until(cx, "it was read", |cx| {
        let latest = readings.read_with(cx, |it, _| it.sampler().latest());
        latest.is_some_and(|it| it.panes.iter().any(|it| it.agent.is_some()))
    });
    VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("enter");
    until(cx, "it is said", |cx| {
        let said = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
            let tab = it.tabs().selected_id()?;
            Some(format!("{:?}", it.attention(tab)?))
        };
        let said = window.update(cx, said).unwrap();
        said.is_some_and(|it| it.contains("Claude finished — left"))
    });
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
    // For the ports in its bar the tab in front is read, and no more than that.
    let latest = readings.read_with(cx, |it, _| it.sampler().latest());
    let whole = Demand::everything();
    assert!(latest.is_none_or(|it| !it.demand.covers(&whole)), "nobody looked at more");
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(overterm_window::commands::TabInfo);
    let tab = window.update(cx, |it, _, _| it.tabs().selected_id().unwrap()).unwrap();
    let runs = |cx: &mut TestAppContext| {
        let latest = readings.read_with(cx, |it, _| it.sampler().latest())?;
        TabRuns::of(Tab(tab.number()), &latest)
    };
    let found = |cx: &mut TestAppContext| {
        let lines = runs(cx).map(|mut it| it.panes.remove(0).lines).unwrap_or_default();
        // The shell too: a reading may come before the system said which one it is.
        lines.first().is_some_and(|it| it.is_shell)
            && lines.iter().any(|it| it.has_left && it.id.pid == left)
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
    let is_read =
        |cx: &mut TestAppContext| readings.read_with(cx, |it, _| it.sampler().is_running());
    assert!(is_read(cx));
    cx.simulate_window_visibility_change(window.into(), WindowVisibility::Hidden);
    until(cx, "nobody looks", |cx| !is_read(cx));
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

/// A tab is closed and gone, and what it started runs on: that is told of it, by
/// what the tab was called. It ends by itself: one run apart from the person's
/// app sends nothing to what isn't in a pane.
#[cfg(unix)]
#[gpui::test]
fn what_a_closed_tab_leaves_is_known_as_left_by_it(cx: &mut TestAppContext) {
    use overterm_activity::owner::{Owners, Place};
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    let window = cx.add_window(|window, cx| workspace(&editing, First::Terminal(None), window, cx));
    cx.run_until_parked();
    let pane = window.update(cx, |it, window, cx| {
        window.activate_window();
        it.new_tab(window, cx);
        it.front().unwrap()
    });
    cx.run_until_parked();
    let own = std::env::current_exe().unwrap();
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    let waits = "--exact host::tests::info::waits_a_while --ignored";
    let own = own.display();
    inside.simulate_input(&format!("(nohup '{own}' {waits} >/dev/null 2>&1 & echo it is $! .)"));
    inside.simulate_keystrokes("enter");
    let number = |cx: &mut TestAppContext| -> Option<u32> {
        let text = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
            it.front_terminal().unwrap().read(cx).text().replace('\n', "")
        };
        let text = window.update(cx, text).unwrap();
        text.rsplit_once("it is ")?.1.split_once(" .")?.0.parse().ok()
    };
    until(cx, "the shell answers", |cx| number(cx).is_some());
    let pid = number(cx).unwrap();
    let place = |cx: &mut TestAppContext| {
        let sampler =
            editing.panes.read_with(cx, |it, cx| it.readings().read(cx).sampler().clone());
        let snapshot = sampler.census(Duration::ZERO)?;
        let id = snapshot.table.with_pid(pid)?.id;
        let owners = Owners::of(&snapshot, &sampler.context());
        let owner = owners.get(id)?;
        Some((owner.place.clone(), owner.reason.clone().unwrap_or_default()))
    };
    until(cx, "it is the tab's", |cx| place(cx).is_some_and(|it| matches!(it.0, Place::Pane(_))));
    window.update(cx, |it, window, cx| it.pane_ended(pane.unwrap(), window, cx)).unwrap();
    until(cx, "it is left behind", |cx| {
        place(cx).is_some_and(|it| it.0 == Place::LeftBehind && it.1.contains("closed at"))
    });
    let (_, reason) = place(cx).unwrap();
    assert!(reason.starts_with("left by “"), "{reason}");
    assert!(!reason.contains("“”"), "{reason}");
}

/// What readings are told of the app now.
fn known(editing: &Editing, cx: &mut TestAppContext) -> overterm_activity::context::Context {
    editing.panes.update(cx, |it, cx| {
        it.tell(cx);
        (*it.readings().read(cx).sampler().context()).clone()
    })
}

/// A tab's checkout, its repository and its agent, each once it is known.
#[cfg(unix)]
#[gpui::test]
fn readings_know_what_a_tab_is_about(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/bash".into());
    let platform = editing.launch.platform.clone();
    let environment = platform.environment();
    let checkouts = crate::checkouts::Checkouts::new;
    editing.checkouts = Some(checkouts(&platform, &editing.launch.processes, environment));
    let folder = tempfile::tempdir().unwrap();
    let top = folder.path().canonicalize().unwrap().join("shop");
    std::fs::create_dir_all(top.join(".git")).unwrap();
    std::fs::write(top.join(".git/HEAD"), "ref: refs/heads/fix/cart\n").unwrap();
    // An agent only by its name.
    let agent = top.join("codex");
    std::fs::write(&agent, "#!/bin/sh\nread it\n").unwrap();
    std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
    let first = First::Terminal(Some(top.clone()));
    let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
    let tab = |cx: &mut TestAppContext| known(&editing, cx).tabs.remove(0);
    // Nothing of its shell's was heard yet: that comes with the executor's first turn.
    let unknown = tab(cx).unknown;
    assert!(unknown.agent && unknown.waiting, "its shell isn't there yet: {unknown:?}");
    until(cx, "its checkout is known", |cx| tab(cx).checkout.is_some());
    until(cx, "its shell says what it runs", |cx| !tab(cx).unknown.agent);
    let told = tab(cx);
    assert_eq!(told.checkout.as_deref(), top.to_str());
    assert_eq!(told.branch.as_deref(), Some("fix/cart"));
    assert_eq!(told.repository.as_deref(), Some("shop"));
    assert_eq!((told.agent, told.unknown.checkout), (None, false));
    assert_eq!(known(&editing, cx).checkouts, [told.checkout.unwrap()]);
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_input("./codex");
    inside.simulate_keystrokes("enter");
    let codex = overterm_activity::agent::Agent::Codex;
    until(cx, "its agent is known", |cx| tab(cx).agent == Some(codex));
    VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("enter");
    until(cx, "it has ended", |cx| tab(cx).agent.is_none());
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
    // So does every reading, by the process and its start.
    let root = window.update(cx, |it, _, cx| it.front_terminal().unwrap().read(cx).root());
    let root = overterm_activity::system::id_of(root.unwrap().unwrap()).unwrap();
    assert!(known(&editing, cx).stopped.contains(&root));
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
    assert_eq!(known(&editing, cx).stopped.len(), 0);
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
