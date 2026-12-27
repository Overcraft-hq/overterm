//! One of two windows is closed: that one, and nobody else is asked or touched.

use gpui::{IntoElement, Render, div};

use super::*;

/// Two windows with a file each.
struct Two {
    folder: tempfile::TempDir,
    windows: [WindowHandle<Workspace>; 2],
}

const NAMES: [&str; 2] = ["a.txt", "b.txt"];

impl Two {
    fn new(cx: &mut TestAppContext) -> Self {
        let folder = tempfile::tempdir().unwrap();
        NAMES.iter().for_each(|name| std::fs::write(folder.path().join(name), "one\n").unwrap());
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let editing = cx.update(Editing::isolated);
        let windows = NAMES.map(|name| open_of(&editing, folder.path().join(name), cx));
        for window in windows {
            is_read(&editor(window, cx), cx);
        }
        Self { folder, windows }
    }

    fn types(&self, at: usize, cx: &mut TestAppContext) {
        VisualTestContext::from_window(self.windows[at].into(), cx).simulate_input("new ");
        cx.run_until_parked();
    }

    fn written(&self, at: usize) -> String {
        std::fs::read_to_string(self.folder.path().join(NAMES[at])).unwrap()
    }

    /// Whether the window at `at` is the only one, or the only one beside `other`,
    /// with its file as it was.
    #[track_caller]
    fn is_left(&self, at: usize, is_unsaved: bool, cx: &mut TestAppContext) {
        let ids: Vec<_> = cx.windows().iter().map(AnyWindowHandle::window_id).collect();
        assert!(ids.contains(&self.windows[at].window_id()), "the wrong one is closed");
        assert!(!ids.contains(&self.windows[1 - at].window_id()), "it isn't closed");
        assert_eq!(tabs(self.windows[at], cx), [NAMES[at]]);
        let text = editor(self.windows[at], cx);
        let is = text.read_with(cx, |it, _| (it.text().to_string(), it.is_unsaved()));
        let text = if is_unsaved { "new one\n" } else { "one\n" };
        assert_eq!(is, (text.to_owned(), is_unsaved));
        assert_eq!(self.written(at), "one\n", "nobody saved it");
    }
}

/// Drawn, it has read everything of a window's: what GPUI goes by when it looks
/// for the window of something.
struct Reads(WindowHandle<Workspace>);

impl Render for Reads {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Ok(it) = self.0.read(cx) {
            for (_, item) in it.items() {
                let _ = (item.name(cx), item.is_unsaved(cx), item.stays(cx));
                let document = document_of(item).unwrap();
                let editor = document.read(cx).editor().cloned();
                let _ = editor.map(|it| it.focus_handle(cx));
            }
        }
        div()
    }
}

fn save_all_can(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> bool {
    cx.run_until_parked();
    VisualTestContext::from_window(window.into(), cx)
        .update(|window, cx| window.is_action_available(&overterm_window::commands::SaveAll, cx))
}

#[gpui::test]
fn the_one_that_is_closed_is_asked_about(cx: &mut TestAppContext) {
    for goes in [0, 1] {
        // With something unsaved in the one that stays nobody asks.
        let two = Two::new(cx);
        two.types(1 - goes, cx);
        close(two.windows[goes], cx);
        assert!(!cx.has_pending_prompt());
        two.is_left(1 - goes, true, cx);
        close(two.windows[1 - goes], cx);
        answer("Don’t Save", cx);
        assert_eq!(cx.windows().len(), 0);

        // With something unsaved in the one that goes: about that.
        let two = Two::new(cx);
        two.types(goes, cx);
        for says in ["Cancel", "Don’t Save"] {
            assert_eq!(cx.windows().len(), 2);
            close(two.windows[goes], cx);
            let question = cx.pending_prompt().unwrap().0;
            assert!(question.contains(NAMES[goes]), "{question}");
            answer(says, cx);
        }
        two.is_left(1 - goes, false, cx);
        assert_eq!(two.written(goes), "one\n");
        close(two.windows[1 - goes], cx);

        // And in both: the other keeps its own.
        let two = Two::new(cx);
        two.types(0, cx);
        two.types(1, cx);
        close(two.windows[goes], cx);
        answer("Save", cx);
        two.is_left(1 - goes, true, cx);
        assert_eq!(two.written(goes), "new one\n");
        close(two.windows[1 - goes], cx);
        answer("Don’t Save", cx);
    }
}

/// Whatever ends in something that can't be taken back happens in the window it
/// was asked in, also when another one was drawn since that read all of it. That
/// is how the next line that reads another window while drawing would do harm.
#[gpui::test]
fn whoever_read_it_last(cx: &mut TestAppContext) {
    let read = |of: WindowHandle<Workspace>, cx: &mut TestAppContext| {
        let reads = cx.add_window(|_, _| Reads(of));
        cx.run_until_parked();
        let id = reads.window_id();
        let taken = of.update(cx, |_, _, cx| cx.entity()).unwrap();
        let by = cx.update(|cx| {
            cx.with_window(taken.entity_id(), |window, _| window.window_handle().window_id())
        });
        assert_eq!(by, Some(id), "GPUI goes by that no more");
        reads
    };
    // The window's own, with a question first.
    let two = Two::new(cx);
    two.types(0, cx);
    let reads = read(two.windows[0], cx);
    close(two.windows[0], cx);
    answer("Save", cx);
    reads.update(cx, |_, window, _| window.remove_window()).unwrap();
    two.is_left(1, false, cx);
    assert_eq!(two.written(0), "new one\n");
    close(two.windows[1], cx);

    // A file's own word, as Vim's `:q`, and its last tab's window with it.
    let two = Two::new(cx);
    let reads = read(two.windows[0], cx);
    let text = editor(two.windows[0], cx);
    text.update(cx, |_, cx| cx.emit(EditorEvent::Close { discard: false }));
    cx.run_until_parked();
    reads.update(cx, |_, window, _| window.remove_window()).unwrap();
    two.is_left(1, false, cx);
    close(two.windows[1], cx);
}

/// A shell that ends takes its window with it, and asks nothing.
#[cfg(unix)]
#[gpui::test]
fn a_shell_ends_its_own_window(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    let open = |cx: &mut TestAppContext| {
        let first = First::Terminal(None);
        cx.add_window(|window, cx| workspace(&editing, first, window, cx))
    };
    let (first, second) = (open(cx), open(cx));
    let reads = cx.add_window(|_, _| Reads(first));
    cx.run_until_parked();
    first
        .update(cx, |it, _, cx| {
            let terminal = it.front_terminal().unwrap().clone();
            terminal.update(cx, |it, cx| it.type_text("exit 0\r", cx));
        })
        .unwrap();
    until(cx, |cx| {
        // Drawn after whatever the shell said last.
        let _ = reads.update(cx, |_, window, _| window.refresh());
        cx.run_until_parked();
        cx.windows().len() == 2
    });
    let left: Vec<_> = cx.windows().iter().map(AnyWindowHandle::window_id).collect();
    assert_eq!(left, [second.window_id(), reads.window_id()]);
}

/// What is unsaved in one is another's to save, and to know of.
#[gpui::test]
fn each_window_knows_of_the_others(cx: &mut TestAppContext) {
    let two = Two::new(cx);
    let [first, second] = two.windows;
    assert_eq!([first, second].map(|it| save_all_can(it, cx)), [false; 2]);
    two.types(1, cx);
    assert_eq!([first, second].map(|it| save_all_can(it, cx)), [true; 2]);
    VisualTestContext::from_window(first.into(), cx)
        .dispatch_action(overterm_window::commands::SaveAll);
    let text = editor(second, cx);
    let begun = std::time::Instant::now();
    while text.read_with(cx, |it, _| it.is_unsaved()) {
        assert!(begun.elapsed().as_secs() < 20);
        cx.run_until_parked();
    }
    assert_eq!(two.written(1), "new one\n");
    assert_eq!([first, second].map(|it| save_all_can(it, cx)), [false; 2]);
    // One that goes takes its own with it.
    two.types(1, cx);
    assert!(save_all_can(first, cx));
    close(second, cx);
    answer("Don’t Save", cx);
    assert!(!save_all_can(first, cx));
}
