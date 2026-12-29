//! A program called terraform that waits, in a real shell's pane.

use std::fs;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex};
use std::time::Instant;

use gpui::{TestAppContext, VisualTestContext, WindowHandle};
use overterm_window::Workspace;

use super::*;
use crate::editing::Editing;
use crate::host::{First, workspace};

pub fn until(
    what: &str,
    cx: &mut TestAppContext,
    mut is_so: impl FnMut(&mut TestAppContext) -> bool,
) {
    let begun = Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed().as_secs() < 30, "never: {what}");
        cx.executor().advance_clock(Duration::from_millis(50));
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub fn types(line: &str, window: WindowHandle<Workspace>, cx: &mut TestAppContext) {
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_input(line);
    inside.simulate_keystrokes("enter");
}

/// A program of that name, which waits for its input whatever its words are.
pub fn waits_as(name: &Path) {
    fs::copy("/usr/bin/awk", name).unwrap();
    // macOS kills a copy of a program of its own, unless it is signed again.
    if cfg!(target_os = "macos") {
        let mut signs = std::process::Command::new("/usr/bin/codesign");
        let signed = signs.args(["--force", "--sign", "-"]).arg(name).output().unwrap();
        assert!(signed.status.success(), "{signed:?}");
    }
}

#[gpui::test]
fn a_write_in_a_pane_is_named_and_can_be_let_end(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/bash".into());
    cx.update(|cx| register(&editing.terraforms, &editing.panes, cx));
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("envs/prod");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir(folder.path().join(".git")).unwrap();
    waits_as(&root.join("terraform"));
    let first = First::Terminal(Some(root));
    let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
    let is_free = |cx: &mut TestAppContext| {
        window.update(cx, |it, _, cx| !it.free_terminals(cx).is_empty()).unwrap()
    };
    let asks = |cx: &mut TestAppContext| {
        cx.update(overterm_window::quit);
        until("a question", cx, |cx| cx.has_pending_prompt());
        cx.pending_prompt().unwrap()
    };
    until("a prompt", cx, is_free);

    // One that only reads is nobody's loss.
    types("./terraform plan", window, cx);
    until("it runs", cx, |cx| !is_free(cx));
    assert_eq!(asks(cx).0, "Quit Overterm?");
    cx.simulate_prompt_answer("Cancel");
    // One that comes before the shell has given the program the terminal is nobody's:
    // again, as a person does.
    let mut looks = 0;
    until("a prompt again", cx, |cx| {
        if !is_free(cx) && looks % 20 == 0 {
            VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("ctrl-c");
        }
        looks += 1;
        is_free(cx)
    });

    types("./terraform apply", window, cx);
    until("it runs", cx, |cx| !is_free(cx));
    // In a test it sends only to what it knows it has started.
    cx.update(|cx| editing.panes.update(cx, |it, cx| it.tell(cx)));
    cx.run_until_parked();
    std::thread::sleep(Duration::from_millis(200));
    assert!(!is_free(cx), "it still runs");
    assert_eq!(asks(cx).0, "Quit Overterm?");
    cx.simulate_prompt_answer("Quit");
    until("what would be lost", cx, |cx| cx.has_pending_prompt());
    let (title, detail) = cx.pending_prompt().unwrap();
    assert!(title.starts_with("terraform apply is running in envs/prod ("), "{title}");
    assert!(detail.starts_with("Quitting kills it at once"), "{detail}");
    cx.simulate_prompt_answer("Interrupt");
    until("it has ended", cx, |cx| cx.has_pending_prompt());
    let (title, _) = cx.pending_prompt().unwrap();
    assert!(title.starts_with("terraform apply has ended in envs/prod ("), "{title}");
    cx.simulate_prompt_answer("Cancel");
    until("the shell is there", cx, is_free);
}

/// For so long the test's disk doesn't answer.
const HELD: Duration = Duration::from_secs(25);

/// The disk that the write is on doesn't answer: the person is asked all the same, as often
/// as he quits, and no thread is left behind for each time.
#[gpui::test]
fn a_disk_that_doesnt_answer_keeps_nobody_from_being_asked(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/bash".into());
    let disk = Arc::new((Mutex::new(true), Condvar::new()));
    let times = Arc::new(AtomicUsize::new(0));
    let checkouts = Checkouts::new({
        let (disk, times) = (disk.clone(), times.clone());
        move |folder| {
            times.fetch_add(1, Ordering::SeqCst);
            // It does answer in the end, for whoever waits for it would hold up the test.
            let is_held = disk.0.lock().unwrap();
            drop(disk.1.wait_timeout_while(is_held, HELD, |it| *it).unwrap());
            checkout_of(folder, None)
        }
    });
    cx.update(|cx| register_with(checkouts, &editing.terraforms, &editing.panes, cx));
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("envs/prod");
    fs::create_dir_all(&root).unwrap();
    fs::create_dir(folder.path().join(".git")).unwrap();
    waits_as(&root.join("terraform"));
    let program = root.canonicalize().unwrap().join("terraform");
    let first = First::Terminal(Some(root));
    let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
    let is_free = |cx: &mut TestAppContext| {
        window.update(cx, |it, _, cx| !it.free_terminals(cx).is_empty()).unwrap()
    };
    until("a prompt", cx, is_free);
    types("./terraform apply", window, cx);
    // Not the shell's own copy of itself, which it is until it has begun.
    let system = system::here();
    until("it runs", cx, |_| {
        let named = |it: &str| Path::new(it) == program;
        let all = system.processes().unwrap().into_iter().map(|it| it.process);
        all.filter(|it| it.short_name == "terraform")
            .any(|it| system.identity(it.id).path.is_some_and(|it| named(&it)))
    });

    // What is asked about the write, and the app stays.
    let asks = |cx: &mut TestAppContext| {
        cx.update(overterm_window::quit);
        until("a question", cx, |cx| cx.has_pending_prompt());
        assert_eq!(cx.pending_prompt().unwrap().0, "Quit Overterm?");
        cx.simulate_prompt_answer("Quit");
        until("what would be lost", cx, |cx| cx.has_pending_prompt());
        let (title, _) = cx.pending_prompt().unwrap();
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        title
    };
    for _ in 0..3 {
        let title = asks(cx);
        assert!(title.starts_with("terraform apply is running in prod ("), "{title}");
    }
    assert_eq!(times.load(Ordering::SeqCst), 1, "one thread waits for the disk");
    *disk.0.lock().unwrap() = false;
    disk.1.notify_all();
    let title = asks(cx);
    assert!(title.starts_with("terraform apply is running in envs/prod ("), "{title}");
}

/// The app's own are in no pane, and about each the person is asked once.
#[test]
fn an_apply_goes_on_and_only_a_new_one_is_asked_about() {
    let ours = |root: &str, minutes: u64| Ours {
        root: root.to_owned(),
        age: Duration::from_secs(minutes * 60),
        outlives_the_app: true,
    };
    let found = || Found {
        applies: vec![
            ("apply:1".into(), ours("envs/prod", 12)),
            ("apply:2".into(), ours("dns", 1)),
        ],
        tests: vec![("test:net:5".into(), ours("net", 2))],
        ..Found::default()
    };
    let signals = || Arc::new(Signals::here(std::process::id(), || unreachable!(), true));
    assert_eq!(found().names().len(), 3);
    let all = found().names().into_keys().collect();
    let asks = found().asks(&all, Closing::App, signals()).unwrap();
    assert!(
        asks.title.starts_with("An apply has been running in envs/prod for 12 min, and 1 more")
    );
    assert!(asks.detail.contains("It goes on without Overterm"), "{}", asks.detail);
    assert!(asks.detail.contains("A test that makes real things"), "{}", asks.detail);
    let answers: Vec<_> = asks.answers.iter().map(|it| it.0.as_str()).collect();
    assert_eq!(answers, ["Quit Anyway", "Cancel"]);
    let new = BTreeSet::from(["apply:2".to_owned()]);
    let asks = found().asks(&new, Closing::App, signals()).unwrap();
    assert_eq!(asks.title, "An apply has been running in dns for 1 min.");
    // They are nothing to a window that isn't the last.
    assert!(found().asks(&all, Closing::Window, signals()).is_none());
}
