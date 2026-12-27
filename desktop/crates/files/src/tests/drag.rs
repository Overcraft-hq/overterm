//! Rows dragged with the pointer, and what comes of it on the disk.

use std::fs;
use std::path::{Path, PathBuf};

use gpui::{
    ExternalPaths, FileDropEvent, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, Pixels, PlatformInput, Point, TestAppContext, point, px,
};

use super::panel::{Stage, stage};

/// What copies, as the systems have it.
fn copying() -> Modifiers {
    let is_mac = cfg!(target_os = "macos");
    Modifiers { alt: is_mac, control: !is_mac, ..Default::default() }
}

impl Stage {
    fn take(&mut self, row: usize) {
        let position = self.place_of(row);
        self.cx.simulate_event(MouseDownEvent {
            position,
            button: MouseButton::Left,
            click_count: 1,
            ..Default::default()
        });
        self.carry(position + point(px(6.), px(0.)), Modifiers::default());
    }

    fn carry(&mut self, position: Point<Pixels>, modifiers: Modifiers) {
        let pressed_button = Some(MouseButton::Left);
        self.cx.simulate_event(MouseMoveEvent { position, pressed_button, modifiers });
    }

    fn let_go(&mut self, position: Point<Pixels>, modifiers: Modifiers) {
        self.carry(position, modifiers);
        self.cx.simulate_event(MouseUpEvent {
            position,
            modifiers,
            button: MouseButton::Left,
            click_count: 1,
        });
        self.cx.run_until_parked();
    }

    fn drag(&mut self, [from, to]: [usize; 2], held: Modifiers) {
        self.take(from);
        let to = self.place_of(to);
        self.let_go(to, held);
    }

    fn failed(&mut self) -> Option<String> {
        self.files(|it, _, _| it.failed.clone())
    }

    fn selected(&mut self) -> Option<PathBuf> {
        self.files(|it, _, _| it.tree.selection().map(Path::to_owned))
    }

    /// As another program drops something.
    fn drop_from_outside(&mut self, paths: &[PathBuf], row: usize) {
        let (position, paths) =
            (self.place_of(row), ExternalPaths(paths.iter().cloned().collect()));
        for event in
            [FileDropEvent::Entered { position, paths }, FileDropEvent::Submit { position }]
        {
            self.cx.update(|window, cx| {
                window.dispatch_event(PlatformInput::FileDrop(event), cx);
            });
        }
        self.cx.run_until_parked();
    }
}

#[gpui::test]
fn a_row_moves_into_a_folder(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["lib/deep/x", "src/main", "readme", "todo"]);
    stage.until_rows(&["lib", "src", "readme", "todo"]);
    let top = stage.folder.path().to_owned();
    stage.drag([3, 1], Modifiers::default());
    // The folder was closed and stays so; no press on the row opened a tab.
    stage.until_rows(&["lib", "src", "readme"]);
    assert_eq!(stage.selected(), Some(top.join("src")));
    assert!(top.join("src/todo").exists() && stage.tabs().len() == 1);
    let readme = top.join("readme");
    stage.window(|it, window, cx| drop(it.open_file(&readme, window, cx)));
    let tabs = stage.tabs().len();
    stage.drag([2, 1], Modifiers::default());
    // Its tab goes with it, and the tree shows what is in front.
    let moved = top.join("src/readme");
    stage.until("its new place", |it| {
        it.window(|it, _, cx| it.front_item().map(|it| it.file(cx))) == Some(moved.clone())
    });
    assert_eq!(stage.tabs().len(), tabs);
    // A folder, into one that is open.
    stage.until_rows(&["lib", "src", " main", " readme", " todo"]);
    stage.drag([0, 1], Modifiers::default());
    stage.until_rows(&["src", " lib", " main", " readme", " todo"]);
    assert_eq!(stage.selected(), Some(top.join("src/lib")));
    assert!(top.join("src/lib/deep/x").exists());
    // And out of it again, onto the header.
    stage.take(1);
    let header = stage.place_of(0) - point(px(0.), px(30.));
    stage.let_go(header, Modifiers::default());
    stage.until_rows(&["lib", "src", " main", " readme", " todo"]);
    assert_eq!(stage.failed(), None);
}

#[gpui::test]
fn with_its_key_held_it_is_copied(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main", "readme"]);
    stage.until_rows(&["src", "readme"]);
    let top = stage.folder.path().to_owned();
    stage.drag([1, 0], copying());
    stage.until("the copy", |_| top.join("src/readme").exists());
    stage.until("it is through", |it| it.files(|it, _, _| it.copying.is_empty()));
    assert_eq!(stage.rows(), ["src", "readme"]);
}

#[gpui::test]
fn nothing_is_replaced(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/readme", "readme"]);
    let top = stage.folder.path().to_owned();
    fs::write(top.join("readme"), "mine").unwrap();
    fs::write(top.join("src/readme"), "its").unwrap();
    stage.until_rows(&["src", "readme"]);
    let asked = |stage: &mut Stage| {
        stage.until("a question", |it| it.cx.has_pending_prompt());
        stage.cx.pending_prompt().unwrap()
    };
    stage.drag([1, 0], Modifiers::default());
    let (question, detail) = asked(&mut stage);
    assert_eq!(question, "“readme” is already in “src”");
    assert_eq!(detail, "Keep Both moves it there as “readme copy”. Nothing is replaced.");
    stage.cx.simulate_prompt_answer("Cancel");
    stage.cx.run_until_parked();
    assert_eq!(fs::read_to_string(top.join("readme")).unwrap(), "mine");
    stage.drag([1, 0], Modifiers::default());
    asked(&mut stage);
    // Somebody takes the name while it is asked: asked again.
    fs::write(top.join("src/readme copy"), "another's").unwrap();
    stage.cx.simulate_prompt_answer("Keep Both");
    let (_, detail) = asked(&mut stage);
    assert_eq!(detail, "Keep Both moves it there as “readme copy 2”. Nothing is replaced.");
    stage.cx.simulate_prompt_answer("Keep Both");
    stage.until_rows(&["src"]);
    for (name, holds) in
        [("readme", "its"), ("readme copy", "another's"), ("readme copy 2", "mine")]
    {
        assert_eq!(fs::read_to_string(top.join("src").join(name)).unwrap(), holds, "{name}");
    }
}

#[gpui::test]
fn what_cant_be_is_said(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["a/b/c", "a/file"]);
    let top = stage.folder.path().to_owned();
    stage.until_rows(&["a"]);
    for row in [0, 1] {
        stage.click(row, 1);
    }
    stage.until_rows(&["a", " b", "  c", " file"]);
    // Let go on its own row, or in its own folder: nothing, and nothing is said.
    for from_to in [[0, 0], [1, 1], [3, 0]] {
        stage.drag(from_to, Modifiers::default());
        assert_eq!((stage.failed(), stage.cx.has_pending_prompt()), (None, false));
    }
    stage.drag([0, 1], Modifiers::default());
    assert_eq!(stage.failed().as_deref(), Some("A folder can't go into itself."));
    // A file's row takes nothing.
    stage.drag([2, 3], Modifiers::default());
    // Another program's file from elsewhere.
    let elsewhere = tempfile::tempdir().unwrap();
    let other = elsewhere.path().join("other");
    fs::write(&other, "").unwrap();
    stage.drop_from_outside(std::slice::from_ref(&other), 1);
    let why = "Only a file of this checkout can be moved or copied here, and only into it.";
    assert_eq!(stage.failed().as_deref(), Some(why));
    // Its tab would write it under the old name.
    let file = top.join("a/file");
    stage.window(|it, window, cx| drop(it.open_file(&file, window, cx)));
    stage.window(|it, _, _| super::panel::leave_unsaved(it));
    stage.drag([3, 1], Modifiers::default());
    let why = "“file” has unsaved changes: save them first.";
    assert_eq!(stage.failed().as_deref(), Some(why));
    assert!(file.exists() && other.exists() && top.join("a/b/c").exists());
}

/// It is the system's from the window's edge on, which doesn't say what is held: asked
/// when it comes back.
#[gpui::test]
fn past_the_edge_it_is_for_another_program(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["src/main", "readme", "todo"]);
    stage.until_rows(&["src", "readme", "todo"]);
    let top = stage.folder.path().to_owned();
    stage.take(1);
    let dragged = |stage: &mut Stage| stage.files(|it, _, _| it.dragged.clone());
    assert_eq!(dragged(&mut stage), Some(top.join("readme")));
    stage.carry(point(px(-20.), px(100.)), Modifiers::default());
    assert_eq!(dragged(&mut stage), None);
    let src = stage.place_of(0);
    stage.let_go(src, Modifiers::default());
    let (question, _) = stage.cx.pending_prompt().unwrap();
    assert_eq!(question, "Move or copy “readme” into “src”?");
    stage.cx.simulate_prompt_answer("Copy");
    stage.until("the copy", |_| top.join("src/readme").exists());
    assert!(top.join("readme").exists());
    // Several, from a list that shows this folder too.
    stage.drop_from_outside(&[top.join("readme"), top.join("todo")], 0);
    let (question, _) = stage.cx.pending_prompt().unwrap();
    assert_eq!(question, "Move or copy “readme” and another into “src”?");
    stage.cx.simulate_prompt_answer("Cancel");
    stage.cx.run_until_parked();
    assert_eq!(stage.rows(), ["src", "readme", "todo"]);
}

#[gpui::test]
fn on_a_terminal_its_path_is_typed(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &["readme"]);
    stage.until_rows(&["readme"]);
    let written = |stage: &mut Stage| {
        let terminal = stage.window(|it, _, _| it.front_terminal().cloned()).unwrap();
        let written = terminal.update(&mut stage.cx, |it, _| it.written());
        String::from_utf8_lossy(&written).into_owned()
    };
    let before = written(&mut stage);
    stage.take(0);
    stage.let_go(point(px(700.), px(300.)), Modifiers::default());
    stage.until("its path", |it| written(it).len() > before.len());
    let typed = written(&mut stage);
    // As the shell of this system wants it, in quotation marks or not.
    let name = typed.trim_end_matches([' ', '"', '\'']);
    assert!(name.ends_with("readme"), "{typed:?}");
    assert!(!typed.contains('\r'));
}
