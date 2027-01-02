//! Tabs of the app's from one window to another: a shell that runs, a file with
//! what isn't saved of it.

use overterm_layout::Goes;
use overterm_window::commands::MoveTabOut;

use super::*;

/// The window that opened for what the first gave up.
fn moved(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> WindowHandle<Workspace> {
    let before = cx.windows();
    VisualTestContext::from_window(window.into(), cx).dispatch_action(MoveTabOut);
    cx.run_until_parked();
    let new: Vec<_> = cx.windows().into_iter().filter(|it| !before.contains(it)).collect();
    assert_eq!(new.len(), 1, "a window for the tab");
    new[0].downcast().unwrap()
}

#[cfg(unix)]
pub(crate) fn until(
    cx: &mut TestAppContext,
    what: &str,
    mut is_so: impl FnMut(&mut TestAppContext) -> bool,
) {
    use std::time::Duration;
    let begun = std::time::Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed() < Duration::from_secs(30), "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
    }
}

#[cfg(unix)]
#[gpui::test]
fn a_shell_goes_on_where_it_goes(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    let window = cx.add_window(|window, cx| workspace(&editing, First::Terminal(None), window, cx));
    cx.run_until_parked();
    let text = |window: WindowHandle<Workspace>, cx: &mut TestAppContext| {
        let text = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
            it.front_terminal().unwrap().read(cx).text()
        };
        window.update(cx, text).unwrap()
    };
    let types = |window: WindowHandle<Workspace>, line: &str, cx: &mut TestAppContext| {
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.simulate_input(line);
        inside.simulate_keystrokes("enter");
    };
    window.update(cx, |_, window, _| window.activate_window()).unwrap();
    types(window, "kept=42; echo rea''dy", cx);
    until(cx, "the shell answers", |cx| text(window, cx).contains("ready"));
    // The first tab goes, and another stays.
    let first = window.update(cx, |it, _, _| it.tabs().selected_id().unwrap()).unwrap();
    VisualTestContext::from_window(window.into(), cx)
        .dispatch_action(overterm_window::commands::NewTab);
    window.update(cx, |it, window, cx| it.go_to(first, window, cx)).unwrap();
    let new = moved(window, cx);
    assert_eq!((tabs(window, cx).len(), tabs(new, cx).len()), (1, 1));
    // What was printed is there, and it is the same shell.
    assert!(text(new, cx).contains("ready"));
    new.update(cx, |_, window, _| window.activate_window()).unwrap();
    types(new, "echo got $kept", cx);
    until(cx, "the same shell answers there", |cx| text(new, cx).contains("got 42"));
    // It lives on when the window it was in is gone.
    window.update(cx, |_, window, _| window.remove_window()).unwrap();
    cx.run_until_parked();
    types(new, "echo still $kept", cx);
    until(cx, "and goes on", |cx| text(new, cx).contains("still 42"));
}

#[gpui::test]
fn a_file_keeps_what_isnt_saved(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let [a, b, c] = ["a.rs", "b.rs", "c.rs"].map(|name| folder.path().join(name));
    for file in [&a, &b, &c] {
        std::fs::write(file, "one\ntwo\n").unwrap();
    }
    let window = open(a.clone(), cx);
    window.update(cx, |it, window, cx| drop(it.open_file(&b, window, cx))).unwrap();
    cx.run_until_parked();
    let text = editor(window, cx);
    is_read(&text, cx);
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_input("new ");
    inside.simulate_keystrokes("down");
    let document = front(window, cx);
    let new = moved(window, cx);
    assert!(!cx.has_pending_prompt(), "nothing is closed, so nobody is asked");
    assert_eq!((tabs(window, cx), tabs(new, cx)), (vec!["a.rs".into()], vec!["b.rs".into()]));
    assert_eq!((front(new, cx), editor(new, cx)), (document, text.clone()));
    let said = |cx: &mut TestAppContext| {
        text.read_with(cx, |it, cx| {
            (it.text().to_string(), it.is_unsaved(), it.selections(cx)[0].end)
        })
    };
    assert_eq!(said(cx), ("new one\ntwo\n".into(), true, 11));
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "one\ntwo\n");
    // Its keys are the new window's.
    let mut there = VisualTestContext::from_window(new.into(), cx);
    there.simulate_input("!");
    there.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-s" } else { "ctrl-s" });
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&b).unwrap(), "new one\ntwo!\n");
    // A place in another file is opened there, once, and not in the first too.
    text.update(cx, |_, cx| cx.emit(EditorEvent::GoTo(place(&c, 1, 0..3))));
    cx.run_until_parked();
    assert_eq!((tabs(window, cx).len(), tabs(new, cx)), (1, vec!["b.rs".into(), "c.rs".into()]));
    // The last of the first window's: that goes with it.
    let last = window.update(cx, |it, _, _| it.tabs().selected_id().unwrap()).unwrap();
    window.update(cx, |it, window, cx| it.move_to(Goes::Tab(last), new, window, cx)).unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 1);
    assert_eq!(tabs(new, cx), ["b.rs", "c.rs", "a.rs"]);
}

/// A file that isn't there is made in the window it went to, and its tab has the
/// name it is saved by; what is folded in another stays folded.
#[gpui::test]
fn a_file_that_isnt_there_and_one_with_folds(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let [folded, new, other] = ["a.rs", "new.rs", "other.csv"].map(|name| folder.path().join(name));
    std::fs::write(&folded, "fn a() {\n    b\n}\n").unwrap();
    let window = open(folded.clone(), cx);
    is_read(&editor(window, cx), cx);
    let can_unfold = |window: WindowHandle<Workspace>, cx: &mut TestAppContext| {
        cx.run_until_parked();
        let unfold = overterm_editor::Command::named("editor.unfoldAll").unwrap().action();
        VisualTestContext::from_window(window.into(), cx)
            .update(|window, cx| window.is_action_available(&*unfold, cx))
    };
    let fold = overterm_editor::Command::named("editor.foldAll").unwrap().action();
    VisualTestContext::from_window(window.into(), cx)
        .update(|window, cx| window.dispatch_action(fold, cx));
    assert!(can_unfold(window, cx));
    let first = window.update(cx, |it, _, _| it.tabs().selected_id().unwrap()).unwrap();

    window.update(cx, |it, window, cx| drop(it.open_file(&new, window, cx))).unwrap();
    cx.run_until_parked();
    let missing = editor(window, cx);
    is_read(&missing, cx);
    let there = moved(window, cx);
    assert_eq!((tabs(there, cx), editor(there, cx)), (vec!["new.rs".into()], missing.clone()));
    assert!(!new.exists());
    let mut inside = VisualTestContext::from_window(there.into(), cx);
    inside.simulate_keystrokes("enter");
    inside.run_until_parked();
    inside.simulate_input("a,b");
    let saved = inside.update(|window, cx| {
        missing.update(cx, |editor, cx| editor.save_to(other.clone(), window, cx))
    });
    cx.run_until_parked();
    assert_eq!(futures::FutureExt::now_or_never(saved), Some(true));
    assert_eq!(std::fs::read_to_string(&new).unwrap(), "");
    assert_eq!(std::fs::read_to_string(&other).unwrap(), "a,b");
    assert_eq!(
        (tabs(window, cx), tabs(there, cx)),
        (vec!["a.rs".into()], vec!["other.csv".into()])
    );
    assert!(front(there, cx).read_with(cx, |it, _| it.has_both()));

    window.update(cx, |it, window, cx| it.move_to(Goes::Tab(first), there, window, cx)).unwrap();
    cx.run_until_parked();
    assert_eq!((cx.windows().len(), tabs(there, cx).len()), (1, 2));
    assert!(can_unfold(there, cx));
}

/// The one it came from is gone before the new one is there.
#[gpui::test]
fn a_window_with_nothing_to_take_doesnt_stay(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let files = ["a.rs", "b.rs"].map(|name| folder.path().join(name));
    files.iter().for_each(|file| std::fs::write(file, "one\n").unwrap());
    let window = open(files[0].clone(), cx);
    window.update(cx, |it, window, cx| drop(it.open_file(&files[1], window, cx))).unwrap();
    cx.run_until_parked();
    is_read(&editor(window, cx), cx);
    window
        .update(cx, |it, window, cx| {
            it.move_out(Goes::Tab(it.tabs().selected_id().unwrap()), window, cx);
            window.remove_window();
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(cx.windows().len(), 0);
}
