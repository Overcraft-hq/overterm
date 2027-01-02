use std::fs;

use futures::channel::mpsc::unbounded;
use gpui::{TestAppContext, WindowHandle};
use overterm_editor::Servers;
use overterm_layout::{FilePlace, SavedTab};
use overterm_terminal::Launch;
use tempfile::TempDir;

use super::*;
use crate::APP;
use crate::agents::Given;
use crate::editing::{Asked, Editing};
use crate::host::{First, document_of, workspace};

fn platform(root: &TempDir) -> Platform {
    Platform::isolated_in(APP, root.path()).unwrap()
}

fn folder(root: &TempDir) -> PathBuf {
    platform(root).folders().path(Folder::Support).to_owned()
}

fn read(root: &TempDir) -> Session {
    serde_json::from_slice(&fs::read(folder(root).join(FILE)).unwrap()).unwrap()
}

fn texts(root: &TempDir) -> Vec<String> {
    let files = fs::read_dir(folder(root).join(TEXTS)).unwrap();
    files.map(|it| it.unwrap().file_name().into_string().unwrap()).collect()
}

/// The disk as it is at this moment: what a run finds that is started after one
/// was killed.
fn killed(root: &TempDir) -> TempDir {
    let copy = tempfile::tempdir().unwrap();
    let to = folder(&copy);
    fs::create_dir_all(to.join(TEXTS)).unwrap();
    fs::copy(folder(root).join(FILE), to.join(FILE)).unwrap();
    for text in texts(root) {
        fs::copy(folder(root).join(TEXTS).join(&text), to.join(TEXTS).join(&text)).unwrap();
    }
    copy
}

fn session(texts: &[&str]) -> Session {
    let tab = |it: &&str| SavedTab { scrollback: Some((*it).to_owned()), ..SavedTab::default() };
    Session { tabs: texts.iter().map(tab).collect(), ..Session::default() }
}

fn due(pane: PaneId, text: Option<&'static str>) -> Due {
    Due { pane, prints: 1, lines: 2000, read: Box::new(move || text.map(Into::into)) }
}

fn begun(root: &TempDir) -> (Mutex<Disk>, Left) {
    let (disk, left) = Disk::open(&platform(root));
    (Mutex::new(disk), left)
}

#[test]
fn a_text_is_kept_masked_and_without_its_blanks() {
    let root = tempfile::tempdir().unwrap();
    let (disk, left) = begun(&root);
    assert_eq!((left.session, left.texts.len()), (Session::default(), 0));
    let panes: Vec<PaneId> = (0..3).map(|_| PaneId::new()).collect();
    let printed = "\x1b[1mhello\x1b[0m   \nPASSWORD=hunter2\n\n\n";
    let copies = copy(
        vec![
            due(panes[0], Some(printed)),
            due(panes[1], Some(" \n\x1b[0m\n")),
            due(panes[2], None),
        ],
        &disk,
    );
    let name = copies[0].1.name.clone().unwrap();
    assert_eq!(copies[1], (panes[1], Copy { name: None, prints: 1 }), "nothing to keep");
    assert_eq!(copies.len(), 2, "and nothing known of the third");
    let text = fs::read_to_string(folder(&root).join(TEXTS).join(&name)).unwrap();
    assert!(text.starts_with("\x1b[1mhello\x1b[0m\nPASSWORD="), "{text:?}");
    assert!(!text.contains("hunter2") && !text.ends_with('\n'), "{text:?}");
    lock(&disk).write(session(&[&name]));
    drop(disk);
    let (_, left) = begun(&root);
    assert_eq!(left.session, session(&[&name]));
    assert_eq!(
        (left.texts[&name].clone(), left.note.as_str()),
        (text, "restored from the last session")
    );
}

#[cfg(unix)]
#[test]
fn nobody_else_reads_them() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = tempfile::tempdir().unwrap();
    let (disk, _) = begun(&root);
    let name = copy(vec![due(PaneId::new(), Some("a"))], &disk)[0].1.name.clone().unwrap();
    lock(&disk).write(session(&[&name]));
    for file in [folder(&root).join(FILE), folder(&root).join(TEXTS).join(name)] {
        let mode = fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o077, 0, "{}", file.display());
    }
}

#[test]
fn a_text_goes_with_the_last_that_names_it() {
    let root = tempfile::tempdir().unwrap();
    let (disk, _) = begun(&root);
    let copies = copy((0..3).map(|_| due(PaneId::new(), Some("text"))).collect(), &disk);
    let names: Vec<String> = copies.into_iter().map(|it| it.1.name.unwrap()).collect();
    lock(&disk).write(session(&[&names[0], &names[1]]));
    lock(&disk).write(session(&[&names[1]]));
    assert!(!texts(&root).contains(&names[0]));
    // One that no session came to name goes as the next run starts.
    assert!(texts(&root).contains(&names[2]));
    drop(disk);
    let _next = begun(&root);
    assert_eq!(texts(&root), [names[1].clone()]);
}

#[test]
fn a_session_that_cannot_be_read_is_set_aside() {
    let root = tempfile::tempdir().unwrap();
    platform(&root).folders().make(Folder::Support).unwrap();
    fs::write(folder(&root).join(FILE), "{\"tabs\": [").unwrap();
    let (disk, left) = begun(&root);
    assert_eq!(left.session, Session::default());
    lock(&disk).write(session(&["a"]));
    let names = fs::read_dir(folder(&root)).unwrap().flatten().map(|it| it.file_name());
    let aside = names.filter_map(|it| it.into_string().ok()).find(|it| it.contains("unreadable"));
    let aside = fs::read_to_string(folder(&root).join(aside.unwrap())).unwrap();
    assert_eq!((aside.as_str(), read(&root)), ("{\"tabs\": [", session(&["a"])));
    // What it may name stays too.
    let text = folder(&root).join(TEXTS).join("older.txt");
    fs::write(&text, "text").unwrap();
    lock(&disk).end(Session::default());
    assert!(text.exists());
}

/// Two apps at once: the second has nothing of the first's, and leaves it.
#[test]
fn one_app_at_a_time_has_it() {
    let root = tempfile::tempdir().unwrap();
    let (first, _) = begun(&root);
    lock(&first).write(session(&["a"]));
    let (second, left) = begun(&root);
    assert_eq!(left.session, Session::default());
    lock(&second).write(session(&["b"]));
    assert!(copy(vec![due(PaneId::new(), Some("text"))], &second).is_empty());
    let text = folder(&root).join(TEXTS).join("a");
    fs::write(&text, "text").unwrap();
    lock(&second).end(session(&["b"]));
    assert_eq!((read(&root), text.exists()), (session(&["a"]), true));
    drop((first, second));
    assert_eq!(begun(&root).1.session, session(&["a"]));
}

/// Quit, and started again before the first is done: it waits a moment.
#[test]
fn one_that_is_leaving_is_waited_for() {
    let root = tempfile::tempdir().unwrap();
    let (first, _) = begun(&root);
    // Its last word written already, so that only letting go of the lock is
    // timed, not a write's sync on a busy disk.
    lock(&first).write(session(&["b"]));
    let leaves = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(100));
        lock(&first).end(session(&["b"]));
    });
    assert_eq!(begun(&root).1.session, session(&["b"]));
    leaves.join().unwrap();
}

/// A name is a file's in our folder, whatever the session says.
#[test]
fn a_name_is_no_path() {
    let root = tempfile::tempdir().unwrap();
    let (disk, _) = begun(&root);
    let other = folder(&root).join("other.txt");
    fs::write(&other, "not ours").unwrap();
    let names = ["../other.txt", "..", "", "a/b", other.to_str().unwrap()];
    for name in names {
        assert_eq!(lock(&disk).text(name), None, "{name}");
    }
    lock(&disk).write(session(&names));
    lock(&disk).write(session(&[]));
    assert!(other.exists());
}

#[test]
fn how_old_a_text_is() {
    let at = |it: &str| it.parse::<ZonedDateTime>().unwrap();
    let now = at("2026-03-04T15:30[Europe/Istanbul]");
    let said = |it: &str| {
        let saved = SystemTime::try_from(at(it)).unwrap();
        lost(&now, saved).split_once(": Overterm").unwrap().0.to_owned()
    };
    assert_eq!(said("2026-03-04T09:05[Europe/Istanbul]"), "restored from 09:05");
    assert_eq!(said("2026-03-03T23:59[Europe/Istanbul]"), "restored from 3 March, 23:59");
}

/// An app with a folder of its own, that finds what an earlier run left there.
fn app(root: &TempDir, cx: &mut TestAppContext) -> Editing {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.platform = platform(root);
    editing.launch.shell = Some("/bin/sh".into());
    editing.settings = cx.update(|cx| Settings::open(&editing.launch.platform, cx));
    editing.panes = cx.update(|cx| Panes::new(&editing.launch.platform, cx));
    editing.agents = cx.update(|cx| {
        let judge = editing.terraform.read(cx).judge().clone();
        let Editing {
            launch,
            settings,
            terraforms,
            panes,
            reads,
            clusters,
            docker,
            databases,
            apis,
            ..
        } = &editing;
        let clusters = overterm_kubernetes::Asker::new(clusters, cx);
        let reserved = &crate::tasks::Reserved::open(&launch.platform);
        let given = Given {
            terraforms,
            judge,
            panes,
            activity: reads,
            clusters,
            docker,
            databases,
            apis,
            reserved,
        };
        Agents::new(launch, settings, given, cx)
    });
    editing.session = cx.update(|cx| {
        let Editing { launch, settings, agents, panes, .. } = &editing;
        Keeper::open(&launch.platform, settings, agents, panes, cx)
    });
    editing
}

fn open(editing: &Editing, first: First, cx: &mut TestAppContext) -> WindowHandle<Workspace> {
    let window = cx.add_window(|window, cx| workspace(editing, first, window, cx));
    cx.run_until_parked();
    window
}

fn reopened(editing: &Editing, cx: &mut TestAppContext) -> Vec<WindowHandle<Workspace>> {
    let left = cx.update(|cx| editing.session.update(cx, |it, cx| it.left(cx)));
    left.into_iter().map(|it| open(editing, First::Session(Box::new(it)), cx)).collect()
}

fn pass(time: Duration, cx: &mut TestAppContext) {
    cx.executor().advance_clock(time);
    cx.run_until_parked();
}

#[cfg(unix)]
fn quit(editing: Editing, cx: &mut TestAppContext) {
    cx.update(|cx| editing.session.update(cx, |it, cx| it.quits(cx)));
}

fn titles(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> Vec<String> {
    let names = |it: &mut Workspace| it.tabs().iter().map(|it| it.title().to_owned()).collect();
    window.update(cx, |it, _, _| names(it)).unwrap()
}

#[gpui::test]
fn windows_and_their_files_come_back(cx: &mut TestAppContext) {
    let (root, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let file = |name: &str| {
        let file = files.path().join(name);
        fs::write(&file, name).unwrap();
        file
    };
    let (a, b, c) = (file("a.txt"), file("b.txt"), file("c.txt"));
    let editing = app(&root, cx);
    let first = open(&editing, First::File(a), cx);
    let second = open(&editing, First::File(b), cx);
    first.update(cx, |it, window, cx| drop(it.open_file(&c, window, cx))).unwrap();
    pass(SOON, cx);
    let kept = read(&root);
    assert_eq!((kept.tabs.len(), kept.selected_index), (2, Some(1)));
    assert_eq!(kept.other_windows.len(), 1);

    let editing = app(&killed(&root), cx);
    let windows = reopened(&editing, cx);
    assert_eq!(titles(windows[0], cx), ["a.txt", "c.txt"]);
    assert_eq!(titles(windows[1], cx), ["b.txt"]);
    assert!(cx.update(|cx| editing.session.update(cx, |it, cx| it.left(cx))).is_empty(), "once");

    // One of two closed is gone; the last keeps what it has.
    let close = |window: WindowHandle<Workspace>, cx: &mut TestAppContext| {
        window.update(cx, |it, window, cx| it.close_window(window, cx)).unwrap();
        // Files that are saved go unasked.
        cx.run_until_parked();
    };
    close(second, cx);
    pass(SOON, cx);
    assert_eq!((read(&root).tabs.len(), read(&root).other_windows.len()), (2, 0));
    close(first, cx);
    pass(SOON, cx);
    assert_eq!(read(&root).tabs.len(), 2);
}

/// The caret, what is selected and what is on the screen: in a tab that was looked
/// at again and in one that wasn't.
#[gpui::test]
fn files_come_back_where_they_were(cx: &mut TestAppContext) {
    let (root, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let paths = ["a.txt", "b.txt"].map(|name| {
        let path = files.path().join(name);
        let text: String = (1..=500).map(|at| format!("line {at}\n")).collect();
        fs::write(&path, text).unwrap();
        path
    });
    let place = |window: WindowHandle<Workspace>, at: usize, cx: &mut TestAppContext| {
        let of = |it: &mut Workspace, cx: &mut Context<Workspace>| {
            let id = it.tabs().iter().nth(at).unwrap().focused;
            it.items().find(|it| it.0 == id).unwrap().1.place(cx)
        };
        window.update(cx, |it, _, cx| of(it, cx)).unwrap()
    };
    let editing = app(&root, cx);
    let window = open(&editing, First::File(paths[0].clone()), cx);
    window.update(cx, |it, window, cx| drop(it.open_file(&paths[1], window, cx))).unwrap();
    let begun = Instant::now();
    while place(window, 1, cx).is_none() {
        assert!(begun.elapsed().as_secs() < 20);
        cx.run_until_parked();
    }
    let was = |line| FilePlace { from: [line, 2], to: [line, 4], top: line - 3 };
    for (at, line) in [(0, 200), (1, 300)] {
        let goes = |it: &mut Workspace, window: &mut gpui::Window, cx: &mut Context<Workspace>| {
            let id = it.tabs().iter().nth(at).unwrap().focused;
            let item = it.items().find(|it| it.0 == id).unwrap().1.clone();
            item.go_back_to(was(line), window, cx);
        };
        window.update(cx, goes).unwrap();
    }
    cx.run_until_parked();
    // Nobody tells of it: twice a minute it is looked at.
    pass(PASS, cx);
    pass(SOON, cx);
    let kept = read(&root);
    assert_eq!([kept.tabs[0].place, kept.tabs[1].place], [Some(was(200)), Some(was(300))]);

    let editing = app(&killed(&root), cx);
    let window = reopened(&editing, cx)[0];
    // Before it is read, too, and before anybody looks at the tab.
    assert_eq!(place(window, 0, cx), Some(was(200)));
    let is_read = |it: &mut Workspace, cx: &mut Context<Workspace>| {
        it.items().all(|(_, it)| {
            let document = document_of(it).unwrap();
            let editor = document.read(cx).editor().cloned();
            editor.is_some_and(|it| !it.read(cx).is_reading())
        })
    };
    let begun = Instant::now();
    while !window.update(cx, |it, _, cx| is_read(it, cx)).unwrap() {
        assert!(begun.elapsed().as_secs() < 20);
        cx.run_until_parked();
    }
    cx.run_until_parked();
    assert_eq!([place(window, 0, cx), place(window, 1, cx)], [Some(was(200)), Some(was(300))]);
}

/// Each at its own place, the one in full screen there too.
#[gpui::test]
async fn windows_come_back_where_they_were(cx: &mut TestAppContext) {
    let (root, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let editing = app(&root, cx);
    let open = |name: &str, cx: &mut TestAppContext| {
        let file = files.path().join(name);
        fs::write(&file, name).unwrap();
        open(&editing, First::File(file), cx)
    };
    let (first, second) = (open("a.txt", cx), open("b.txt", cx));
    let sized =
        |window: WindowHandle<Workspace>, [width, height]: [f32; 2], cx: &TestAppContext| {
            let size = gpui::size(gpui::px(width), gpui::px(height));
            gpui::VisualTestContext::from_window(window.into(), cx).simulate_resize(size);
        };
    sized(first, [900., 700.], cx);
    sized(second, [600., 500.], cx);
    second.update(cx, |_, window, _| window.toggle_fullscreen()).unwrap();
    cx.run_until_parked();
    pass(SOON, cx);

    let editing = app(&killed(&root), cx);
    let left = cx.update(|cx| editing.session.update(cx, |it, cx| it.left(cx)));
    let mut again = Vec::new();
    for (first, place) in left.into_iter().map(crate::host::again) {
        let opened = cx.update(|cx| crate::host::open_window(editing.clone(), first, &place, cx));
        cx.run_until_parked();
        again.push(opened.await.unwrap());
    }
    let is = |window: WindowHandle<Workspace>, cx: &mut TestAppContext| {
        let is = |it: &mut Workspace, window: &mut gpui::Window, _: &mut Context<Workspace>| {
            let size = window.window_bounds().get_bounds().size;
            assert_eq!(it.place().unwrap().is_full_screen, window.is_fullscreen());
            (f32::from(size.width), f32::from(size.height), window.is_fullscreen())
        };
        window.update(cx, is).unwrap()
    };
    assert_eq!(is(again[0], cx), (900., 700., false));
    assert_eq!(is(again[1], cx), (600., 500., true));
}

/// As `main` starts and ends it: with the windows there were, or a terminal
/// when there were none, and the file it is given in the one in front.
#[gpui::test]
fn the_app_starts_with_what_was_open(cx: &mut TestAppContext) {
    let (root, files) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let file = |name: &str| {
        let file = files.path().join(name);
        fs::write(&file, name).unwrap();
        file
    };
    let start = |file: Option<PathBuf>, cx: &mut TestAppContext| {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let launch = Launch { platform: platform(&root), ..crate::isolated() };
        let nothing = overterm_platform::process::Environment::empty();
        let servers = Servers::new(&launch.platform, launch.processes.clone(), nothing);
        cx.update(|cx| {
            crate::open(launch, &Arc::new(servers), file.map(Asked::File), unbounded().1, cx)
        });
        cx.run_until_parked();
        let windows = cx.windows().into_iter().map(|it| it.downcast::<Workspace>().unwrap());
        windows.collect::<Vec<_>>()
    };
    let windows = start(Some(file("a.txt")), cx);
    assert_eq!(windows.len(), 1);
    assert_eq!(titles(windows[0], cx), ["a.txt"]);
    let b = file("b.txt");
    windows[0].update(cx, |it, window, cx| drop(it.open_file(&b, window, cx))).unwrap();
    // No second after the change: quitting has it all the same.
    cx.quit();

    let mut cx = cx.new_app();
    let windows = start(Some(file("c.txt")), &mut cx);
    assert_eq!(windows.len(), 1);
    assert_eq!(titles(windows[0], &mut cx), ["a.txt", "b.txt", "c.txt"]);
    // Its last window closed is the app quitting: it keeps what it has.
    windows[0].update(&mut cx, |it, window, cx| it.close_window(window, cx)).unwrap();
    cx.run_until_parked();
    assert!(cx.windows().is_empty());
    cx.quit();
    assert_eq!(read(&root).tabs.len(), 3);
}

#[cfg(unix)]
#[gpui::test]
fn what_was_printed_comes_back(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let editing = app(&root, cx);
    let window = open(&editing, First::Terminal(None), cx);
    let feed = |window: WindowHandle<Workspace>, text: &str, cx: &mut TestAppContext| {
        let feed = |it: &mut Workspace, window: &mut gpui::Window, cx: &mut Context<Workspace>| {
            let pane = it.front_terminal().unwrap().clone();
            pane.update(cx, |pane, cx| pane.feed(text.as_bytes(), window, cx));
        };
        window.update(cx, feed).unwrap();
        cx.run_until_parked();
    };
    let shown = |window: WindowHandle<Workspace>, cx: &mut TestAppContext| {
        let printed =
            window.update(cx, |it, _, cx| it.front_terminal().unwrap().read(cx).printed(2000));
        printed.unwrap()().unwrap()
    };
    feed(window, "\r\nthe first\r\n", cx);
    pass(PASS, cx);
    pass(SOON, cx);
    let kept = read(&root);
    assert!(kept.scrollback_saved_at.is_some() && kept.tabs[0].scrollback.is_some());

    // Killed: what it had at the last look.
    feed(window, "the second\r\n", cx);
    let after = killed(&root);
    let editing_after = app(&after, cx);
    let again = reopened(&editing_after, cx)[0];
    let text = shown(again, cx);
    assert!(text.contains("the first") && !text.contains("the second"), "{text:?}");
    assert!(text.contains("Overterm didn't quit cleanly"), "{text:?}");
    let old = read(&after).tabs[0].scrollback.clone().unwrap();
    pass(PASS, cx);
    pass(SOON, cx);
    let new = read(&after).tabs[0].scrollback.clone().unwrap();
    assert_ne!(old, new, "a file of this run's");
    assert_eq!(texts(&after), [new]);

    // Quit: everything.
    quit(editing, cx);
    assert_eq!(read(&root).scrollback_saved_at, None);
    let editing = app(&root, cx);
    let again = reopened(&editing, cx)[0];
    let text = shown(again, cx);
    let is_whole = text.contains("the second") && text.contains("restored from the last session");
    assert!(is_whole, "{text:?}");
}

/// `terraform output` says a password as it is, and no rule tells one from any
/// other word.
#[cfg(unix)]
#[gpui::test]
fn what_terraform_keeps_secret_is_kept_nowhere(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let editing = app(&root, cx);
    let window = open(&editing, First::Terminal(None), cx);
    let feed = |text: &str, cx: &mut TestAppContext| {
        let feed = |it: &mut Workspace, window: &mut gpui::Window, cx: &mut Context<Workspace>| {
            let pane = it.front_terminal().unwrap().clone();
            pane.update(cx, |pane, cx| pane.feed(text.as_bytes(), window, cx));
        };
        window.update(cx, feed).unwrap();
        cx.run_until_parked();
    };
    let everything = |root: &TempDir| -> String {
        let read = |it: &String| fs::read_to_string(folder(root).join(TEXTS).join(it)).unwrap();
        texts(root).iter().map(read).collect()
    };
    feed("\r\nbefore\r\n", cx);
    pass(PASS, cx);
    pass(SOON, cx);
    assert!(everything(&root).contains("before"));
    let pane = window.update(cx, |it, _, _| it.shells().next().unwrap().0).unwrap();

    feed("\x1b]133;C;cmdline_url=terraform%20output%20password\x07sesame\r\n", cx);
    // At once, not at the next look.
    pass(SOON, cx);
    assert_eq!((texts(&root).len(), read(&root).tabs[0].scrollback.clone()), (0, None));
    // Nor what was being copied when it began.
    let late = Copy { name: Some("late.txt".into()), prints: 9 };
    let not_kept =
        cx.update(|cx| editing.session.update(cx, |it, cx| it.take(vec![(pane, late)], cx)));
    assert_eq!(not_kept, ["late.txt"]);
    pass(PASS, cx);
    pass(SOON, cx);
    assert_eq!(texts(&root).len(), 0);
    quit(editing, cx);
    assert_eq!(texts(&root).len(), 0);
}

/// What quitting waits for, and a start.
/// `cargo test --release -p overterm-app -- --ignored --nocapture measure`
#[cfg(unix)]
#[gpui::test]
#[ignore = "run by hand, in release"]
fn measure_twenty_shells(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let editing = app(&root, cx);
    let window = open(&editing, First::Terminal(None), cx);
    let line = |line: usize| {
        format!(
            "\x1b[32mCompiling\x1b[0m a-crate-{line} v0.1.{line} \x1b[2m(/work/{line})\x1b[0m\r\n"
        )
    };
    let text: String = (0..3000).map(line).collect();
    let took = |what: &str, begun: std::time::Instant| {
        println!("{what}: {:.1} ms", begun.elapsed().as_secs_f64() * 1000.0);
    };
    window
        .update(cx, |it, window, cx| {
            for _ in 1..20 {
                it.new_tab(window, cx);
            }
            let shells: Vec<_> = it.shells().map(|it| it.1.clone()).collect();
            assert_eq!(shells.len(), 20);
            for shell in shells {
                shell.update(cx, |it, cx| it.feed(text.as_bytes(), window, cx));
            }
        })
        .unwrap();
    cx.run_until_parked();
    let begun = std::time::Instant::now();
    quit(editing, cx);
    took("quitting, with 20 shells that printed 2,000 lines", begun);
    let begun = std::time::Instant::now();
    let editing = app(&root, cx);
    took("reading them", begun);
    let begun = std::time::Instant::now();
    assert_eq!(titles(reopened(&editing, cx)[0], cx).len(), 20);
    took("opening them", begun);
}

#[cfg(unix)]
fn set(editing: &Editing, text: &str, cx: &mut TestAppContext) {
    fs::write(editing.settings.read_with(cx, |it, _| it.file().to_owned()), text).unwrap();
    editing.settings.update(cx, Settings::reload);
    let begun = Instant::now();
    let is_taken = |it: &Settings| it.value("general.scrollbackLines").unwrap().json() == "300";
    while !editing.settings.read_with(cx, |it, _| is_taken(it)) {
        assert!(begun.elapsed().as_secs() < 20);
        cx.run_until_parked();
    }
}

/// A person who doesn't want what was printed kept has it nowhere, the next time
/// nor now.
#[cfg(unix)]
#[gpui::test]
fn what_nobody_wants_kept_is_not(cx: &mut TestAppContext) {
    let root = tempfile::tempdir().unwrap();
    let editing = app(&root, cx);
    let window = open(&editing, First::Terminal(None), cx);
    let feed = |text: &str, cx: &mut TestAppContext| {
        let fed = window.update(cx, |it, window, cx| {
            let pane = it.front_terminal().unwrap().clone();
            pane.update(cx, |pane, cx| pane.feed(text.as_bytes(), window, cx));
        });
        fed.unwrap();
        cx.run_until_parked();
    };
    feed(&"a line\r\n".repeat(1000), cx);
    set(&editing, r#"{ "general.scrollbackLines": 300 }"#, cx);
    pass(PASS, cx);
    pass(SOON, cx);
    let [name] = &texts(&root)[..] else { panic!("{:?}", texts(&root)) };
    let text = fs::read_to_string(folder(&root).join(TEXTS).join(name)).unwrap();
    assert!((290..=300).contains(&text.lines().count()), "{}", text.lines().count());

    let off = r#"{ "general.scrollbackLines": 300, "general.restoreScrollback": false }"#;
    fs::write(editing.settings.read_with(cx, |it, _| it.file().to_owned()), off).unwrap();
    editing.settings.update(cx, Settings::reload);
    let begun = Instant::now();
    while !texts(&root).is_empty() {
        assert!(begun.elapsed().as_secs() < 20, "they are there still");
        pass(SOON, cx);
    }
    feed("more\r\n", cx);
    quit(editing, cx);
    assert_eq!(texts(&root), [""; 0]);
    assert_eq!((read(&root).tabs.len(), read(&root).tabs[0].scrollback.clone()), (1, None));

    // Nor the tabs, when those aren't wanted.
    let file = platform(&root).folders().path(Folder::Settings).join("settings.json");
    fs::write(file, r#"{ "general.restoreTabs": false }"#).unwrap();
    let editing = app(&root, cx);
    assert!(reopened(&editing, cx).is_empty());
}

/// Where the writer below is to write, which makes it one.
const WRITER: &str = "OVERTERM_TEST_SESSION_WRITER";

/// A session of a few hundred kilobytes, so that a kill falls inside a write
/// more often than between two; every tab says which round it is of.
fn round(round: usize) -> Session {
    let tab = |tab: usize| SavedTab {
        working_directory: Some(PathBuf::from(format!("/work/round-{round}/tab-{tab}"))),
        custom_title: Some(format!("{round} {}", "x".repeat(200))),
        ..SavedTab::default()
    };
    Session { tabs: (0..1000).map(tab).collect(), ..Session::default() }
}

/// Not a test of its own: the run that `a_session_written_when_killed_is_whole`
/// starts and kills, writing one session after another.
#[test]
fn writer_that_is_killed() {
    let Some(root) = std::env::var_os(WRITER) else { return };
    let platform = Platform::isolated_in(APP, Path::new(&root)).unwrap();
    let (mut disk, _) = Disk::open(&platform);
    // Until it is killed: a run left alone stops after a minute or so.
    for number in 0..10_000 {
        disk.write(round(number));
    }
}

/// The app killed while it writes (a forced quit, the machine going down):
/// the next run finds the session the last write left whole, or the one before
/// it — never part of one, never set aside as unreadable.
#[test]
fn a_session_written_when_killed_is_whole() {
    let root = tempfile::tempdir().unwrap();
    let me = std::env::current_exe().unwrap();
    let mut seen = HashSet::new();
    for kill in 0..20u64 {
        let mut writer = std::process::Command::new(&me)
            .args(["--exact", "session::tests::writer_that_is_killed", "--test-threads=1"])
            .env(WRITER, root.path())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_millis(150 + kill * 23 % 170));
        writer.kill().unwrap();
        writer.wait().unwrap();
        let file = folder(&root).join(FILE);
        let Ok(text) = fs::read(&file) else { continue };
        let session: Session = serde_json::from_slice(&text)
            .unwrap_or_else(|error| panic!("kill {kill}: a torn session.json: {error}"));
        let first = session.tabs[0].custom_title.clone().unwrap();
        let number: usize = first.split(' ').next().unwrap().parse().unwrap();
        assert_eq!(session, round(number), "kill {kill}: one round, whole");
        seen.insert(number);
    }
    assert!(seen.len() > 1, "the writer wrote: {seen:?}");
    let names: Vec<String> = fs::read_dir(folder(&root))
        .unwrap()
        .map(|it| it.unwrap().file_name().into_string().unwrap())
        .collect();
    assert!(!names.iter().any(|it| it.contains("unreadable")), "{names:?}");
    // What it was writing when it was killed is left, until it is old.
    let left: Vec<PathBuf> = names
        .iter()
        .filter(|it| it.starts_with(crate::kept::WRITING))
        .map(|it| folder(&root).join(it))
        .collect();
    println!(
        "20 kills: {} sessions found whole, {} writes left unfinished",
        seen.len(),
        left.len()
    );
    let long_ago = SystemTime::now() - ABANDONED - Duration::from_secs(1);
    for file in &left {
        File::options().write(true).open(file).unwrap().set_modified(long_ago).unwrap();
    }
    let (disk, left_session) = begun(&root);
    assert!(!left_session.session.tabs.is_empty());
    assert!(left.iter().all(|it| !it.exists()), "{left:?}");
    drop(disk);
}
