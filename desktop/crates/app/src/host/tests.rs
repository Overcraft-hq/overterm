use gpui::{AnyWindowHandle, TestAppContext, VisualTestContext};
use overterm_editor::{EditorPane, VimMemory};
use overterm_lsp::{Encoding, Position, Range};

use super::*;

/// A window with a file in it, of an app that knows nothing of the person's.
fn open(file: PathBuf, cx: &mut TestAppContext) -> WindowHandle<Workspace> {
    // Reading a file is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(Editing::isolated);
    let window = cx.add_window(|window, cx| workspace(&editing, First::File(file), window, cx));
    cx.run_until_parked();
    window
}

fn front(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> Entity<Document> {
    window.update(cx, |it, _, _| document_of(it.front_item().unwrap()).unwrap()).unwrap()
}

fn editor(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> Entity<EditorPane> {
    let document = front(window, cx);
    document.read_with(cx, |document, _| document.editor().cloned().unwrap())
}

fn tabs(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> Vec<String> {
    let names = |it: &mut Workspace| it.tabs().iter().map(|it| it.title().to_owned()).collect();
    window.update(cx, |it, _, _| names(it)).unwrap()
}

fn close(window: WindowHandle<Workspace>, cx: &mut TestAppContext) {
    window.update(cx, |it, window, cx| it.close_window(window, cx)).unwrap();
    cx.run_until_parked();
}

fn answer(answer: &str, cx: &mut TestAppContext) {
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer(answer);
    cx.run_until_parked();
}

fn is_read(editor: &Entity<EditorPane>, cx: &mut TestAppContext) {
    let begun = std::time::Instant::now();
    while editor.read_with(cx, |editor, _| editor.is_reading()) {
        assert!(begun.elapsed().as_secs() < 20);
        cx.run_until_parked();
    }
}

/// `:q` asks like any other way to close, and `:wq` has nothing to ask.
#[gpui::test]
fn vim_closes_the_tab(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.rs");
    std::fs::write(&file, "one\n").unwrap();
    let window = open(file.clone(), cx);
    let text = editor(window, cx);
    let any = AnyWindowHandle::from(window);
    let mut inside = VisualTestContext::from_window(any, cx);
    inside.update(|window, cx| {
        let memory = Some(VimMemory::default());
        text.update(cx, |editor, cx| editor.set_vim(memory, window, cx));
    });
    inside.simulate_keystrokes("x : q ! enter");
    answer("Cancel", cx);
    assert_eq!(tabs(window, cx), ["a.rs"]);
    VisualTestContext::from_window(any, cx).simulate_keystrokes(": w q enter");
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "ne\n");
    // It was the only one.
    assert_eq!(cx.windows().len(), 0);
}

fn place(path: &Path, line: u32, characters: std::ops::Range<u32>) -> Location {
    let at = |character| Position { line, character };
    let range = Range { start: at(characters.start), end: at(characters.end) };
    Location { path: path.into(), range, encoding: Encoding::default() }
}

/// A file is in one tab, whoever goes there.
#[gpui::test]
fn a_place_in_another_file_has_its_tab(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let (first, other) = (folder.path().join("a.rs"), folder.path().join("b.rs"));
    std::fs::write(&first, "one\n").unwrap();
    std::fs::write(&other, "one\nfn two() {}\n").unwrap();
    let window = open(first, cx);
    let from = editor(window, cx);
    let go = |cx: &mut TestAppContext| {
        from.update(cx, |_, cx| cx.emit(EditorEvent::GoTo(place(&other, 1, 3..6))));
        cx.run_until_parked();
        assert_eq!(tabs(window, cx), ["a.rs", "b.rs"]);
        editor(window, cx)
    };
    let is_there = |new: &Entity<EditorPane>, cx: &mut TestAppContext| {
        let selected = new.read_with(cx, |editor, cx| editor.selections(cx));
        assert_eq!(selected.first(), Some(&(7..10)));
    };
    let new = go(cx);
    is_read(&new, cx);
    is_there(&new, cx);
    let start = 0..0;
    new.update(cx, |editor, cx| editor.select(&[start], cx));
    assert_eq!(go(cx), new);
    is_there(&new, cx);
    // And in the window that has it, when that is another.
    let second = open(folder.path().join("a.rs"), cx);
    let from = editor(second, cx);
    from.update(cx, |_, cx| cx.emit(EditorEvent::GoTo(place(&other, 0, 0..1))));
    cx.run_until_parked();
    assert_eq!((tabs(second, cx).len(), tabs(window, cx).len()), (1, 2));
    let selected = new.read_with(cx, |editor, cx| editor.selections(cx));
    assert_eq!(selected.first(), Some(&(0..1)));
}

/// A tab that shows a file's preview turns to its text for a place in it, and
/// keeps what is unsaved there; a picture has no text to turn to.
#[gpui::test]
fn a_place_in_a_previewed_file_is_in_its_text(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let (text, drawing) = (folder.path().join("a.rs"), folder.path().join("b.svg"));
    let (model, picture) = (folder.path().join("c.obj"), folder.path().join("d.png"));
    std::fs::write(&text, "one\n").unwrap();
    std::fs::write(&drawing, "<svg xmlns='http://www.w3.org/2000/svg'\n width='3'/>").unwrap();
    std::fs::write(&model, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    std::fs::write(&picture, b"\x89PNG\r\n\x1a\n\0\0").unwrap();
    let window = open(text, cx);
    let from = editor(window, cx);
    let go = |path: &Path, cx: &mut TestAppContext| {
        from.update(cx, |_, cx| cx.emit(EditorEvent::GoTo(place(path, 1, 1..4))));
        cx.run_until_parked();
    };
    let show = |path: &Path, cx: &mut TestAppContext| {
        window.update(cx, |it, window, cx| it.open_file(path, window, cx)).unwrap();
        cx.run_until_parked();
    };
    let shown = |cx: &mut TestAppContext| {
        let document = front(window, cx);
        window
            .update(cx, |_, window, cx| {
                assert!(document.focus_handle(cx).is_focused(window));
                let document = document.read(cx);
                (document.shows_text(), document.editor().cloned())
            })
            .unwrap()
    };
    let is_there = |editor: &Entity<EditorPane>, begin, cx: &mut TestAppContext| {
        is_read(editor, cx);
        let selected = editor.read_with(cx, |editor, cx| editor.selections(cx));
        assert_eq!(selected.first(), Some(&(begin..begin + 3)));
    };

    // One whose text has something unsaved, behind its preview.
    show(&drawing, cx);
    let (_, there) = shown(cx);
    is_read(&there.unwrap(), cx);
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_input("x");
    inside.dispatch_action(crate::document::SwitchView);
    assert!(!shown(cx).0);
    go(&drawing, cx);
    let (is_text, there) = shown(cx);
    assert!(is_text);
    let there = there.unwrap();
    is_there(&there, 42, cx);
    assert!(there.read_with(cx, |editor, _| editor.is_unsaved()));

    // One that opened in its preview, and one that isn't open yet.
    show(&model, cx);
    let (is_text, none) = shown(cx);
    assert!(!is_text && none.is_none());
    go(&model, cx);
    let (is_text, there) = shown(cx);
    assert!(is_text);
    is_there(&there.unwrap(), 9, cx);
    assert_eq!(tabs(window, cx).len(), 3);
    let other = folder.path().join("e.obj");
    std::fs::copy(&model, &other).unwrap();
    go(&other, cx);
    assert_eq!(tabs(window, cx).len(), 4);
    let (is_text, there) = shown(cx);
    assert!(is_text);
    is_there(&there.unwrap(), 9, cx);

    show(&picture, cx);
    go(&picture, cx);
    let (is_text, none) = shown(cx);
    assert!(!is_text && none.is_none());
}

#[gpui::test]
fn a_window_with_something_unsaved_asks(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.rs");
    std::fs::write(&file, "one\n").unwrap();
    let window = open(file.clone(), cx);
    VisualTestContext::from_window(window.into(), cx).simulate_input("x");
    close(window, cx);
    answer("Cancel", cx);
    assert_eq!(cx.windows().len(), 1);
    // Quitting asks the same, and goes on only with a yes.
    cx.update(overterm_window::quit);
    cx.run_until_parked();
    answer("Cancel", cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\n");
    close(window, cx);
    answer("Save", cx);
    assert_eq!(cx.windows().len(), 0);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "xone\n");
}

#[gpui::test]
fn a_window_with_nothing_unsaved_closes(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.rs");
    std::fs::write(&file, "one\n").unwrap();
    let window = open(file, cx);
    close(window, cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(cx.windows().len(), 0);
}

/// Waits for something outside the test's clock.
#[cfg(unix)]
#[track_caller]
fn until(cx: &mut TestAppContext, mut is_so: impl FnMut(&mut TestAppContext) -> bool) {
    let begun = std::time::Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed().as_secs() < 20, "never");
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.executor().advance_clock(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
}

/// A shell of its own in each tab, in the folder of the one it was opened
/// from; one that ends by itself takes its tab with it, and asks nothing.
#[cfg(unix)]
#[gpui::test]
fn shells_in_tabs(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let real = folder.path().canonicalize().unwrap();
    cx.executor().allow_parking();
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    let window = cx.add_window(|window, cx| {
        workspace(&editing, First::Terminal(Some(real.clone())), window, cx)
    });
    let text = |cx: &mut TestAppContext| {
        window.update(cx, |it, _, cx| it.front_terminal().unwrap().read(cx).text()).unwrap()
    };
    let enter = |line: &str, cx: &mut TestAppContext| {
        window
            .update(cx, |it, _, cx| {
                let terminal = it.front_terminal().unwrap().clone();
                terminal.update(cx, |pane, cx| pane.type_text(&format!("{line}\r"), cx));
            })
            .unwrap();
    };
    window.update(cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
    until(cx, |cx| !text(cx).trim().is_empty());
    enter("pwd", cx);
    let wanted = real.file_name().unwrap().to_string_lossy().into_owned();
    until(cx, |cx| text(cx).contains(&wanted));
    // What runs in it is found, and named.
    enter("sleep 30", cx);
    until(cx, |cx| {
        let runs =
            window.update(cx, |it, _, cx| it.front_terminal().unwrap().read(cx).runs_something());
        runs.unwrap()()
    });
    window
        .update(cx, |it, window, cx| {
            let tab = it.tabs().selected_id().unwrap();
            it.close_tabs(vec![tab], window, cx);
        })
        .unwrap();
    until(cx, |cx| cx.has_pending_prompt());
    let (_, says) = cx.pending_prompt().unwrap();
    assert!(says.starts_with("Still running:"), "{says}");
    answer("End Now", cx);
    assert_eq!(tabs(window, cx).len(), 1);
    // It starts once it is seen for the first time.
    until(cx, |cx| !text(cx).trim().is_empty());
    enter("exit 0", cx);
    until(cx, |cx| cx.windows().is_empty());
    assert!(!cx.has_pending_prompt());
}

/// The rail has the files, a press on a row of theirs opens a tab, and the
/// sidebar is the next window's as it was left.
#[gpui::test]
fn the_sidebar_is_as_it_was_left(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(Editing::isolated);
    let open = |cx: &mut TestAppContext| {
        let (editing, first) = (editing.clone(), First::File(file.clone()));
        cx.add_window(move |window, cx| workspace(&editing, first, window, cx))
    };
    let shown = |window: WindowHandle<Workspace>, cx: &mut TestAppContext| {
        window.read_with(cx, |it, _| it.shown_panel().map(|it| it.about().id)).unwrap()
    };
    let window = open(cx);
    cx.run_until_parked();
    assert_eq!(shown(window, cx), Some("files"));
    window.update(cx, |it, window, cx| it.toggle_sidebar(window, cx)).unwrap();
    cx.run_until_parked();
    assert_eq!(shown(window, cx), None);
    let another = open(cx);
    assert_eq!(shown(another, cx), None);
    let kept = crate::kept::Kept::open(&editing.launch.platform);
    assert!(!kept.sidebar().is_open);
}
