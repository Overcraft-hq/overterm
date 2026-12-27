//! Save As: where the text goes, what is asked before, and what goes with it.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use futures::FutureExt as _;
use gpui::{Entity, Task, TestAppContext, VisualTestContext};

use super::changes::{dispatch, said};
use super::disk::{Files, asks, look};
use super::marks::{BEFORE, NAME, UNDO, committed, idle, marks};
use super::serving::{Bench, until};
use super::{of_file, of_text, select, shown};
use crate::{EditorEvent, EditorPane, Opener, Options, Others};

/// Begins it, and picks `path` in the dialog.
fn goes_to(path: &Path, cx: &mut VisualTestContext) {
    dispatch("file.saveAs", cx);
    assert!(cx.did_prompt_for_new_path());
    cx.simulate_new_path_selection(|_| Some(path.to_owned()));
    cx.run_until_parked();
}

fn save_to(pane: &Entity<EditorPane>, path: &Path, cx: &mut VisualTestContext) -> Task<bool> {
    let path = path.to_owned();
    let saved = cx.update(|window, cx| pane.update(cx, |pane, cx| pane.save_to(path, window, cx)));
    cx.run_until_parked();
    saved
}

fn file(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> PathBuf {
    pane.read_with(cx, |pane, _| pane.file().unwrap().to_owned())
}

fn language(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<&'static str> {
    pane.read_with(cx, |pane, _| pane.language().map(|one| one.id))
}

/// What the pane says of its file, as it comes.
fn heard(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<PathBuf>>> {
    let heard = Rc::new(RefCell::new(Vec::new()));
    let hears = heard.clone();
    cx.update(|_, cx| {
        cx.subscribe(pane, move |_, event, _| match event {
            EditorEvent::SavedAs(file) => hears.borrow_mut().push(file.clone()),
            EditorEvent::Saved => hears.borrow_mut().push("saved".into()),
            _ => {}
        })
        .detach();
    });
    heard
}

#[gpui::test]
fn the_text_and_what_was_undone_go_along(cx: &mut TestAppContext) {
    let files = Files::new();
    let old = files.write("a.txt", "def a():\n    pass\n");
    let new = files.folder.path().join("b.py");
    let (pane, cx) = of_file(&old, &files.platform, cx);
    let heard = heard(&pane, cx);
    assert_eq!(language(&pane, cx), None);
    cx.simulate_input("# ş");
    dispatch("file.saveAs", cx);
    // The folder and the name it has.
    cx.simulate_new_path_selection(|folder| {
        assert_eq!(folder, files.folder.path());
        Some(new.clone())
    });
    cx.run_until_parked();
    assert!(!cx.has_pending_prompt(), "there is nothing to lose");
    assert_eq!(fs::read_to_string(&old).unwrap(), "def a():\n    pass\n");
    assert_eq!(fs::read_to_string(&new).unwrap(), "# şdef a():\n    pass\n");
    assert_eq!((file(&pane, cx), language(&pane, cx)), (new.clone(), Some("python")));
    pane.read_with(cx, |pane, _| {
        assert_eq!((pane.name().as_ref(), pane.is_unsaved()), ("b.py", false));
    });
    assert_eq!(*heard.borrow(), [new.clone(), "saved".into()]);
    // What was written before is still taken back, and saved where it is now.
    cx.simulate_keystrokes(UNDO);
    assert_eq!(shown(&pane, cx), "|def a():\n    pass\n");
    assert!(pane.read_with(cx, |pane, _| pane.is_unsaved()));
    dispatch("file.save", cx);
    assert_eq!(fs::read_to_string(&new).unwrap(), "def a():\n    pass\n");
    // The old one is nobody's here any more, the new one is.
    fs::write(&old, "other\n").unwrap();
    look(&pane, cx);
    assert_eq!(shown(&pane, cx), "|def a():\n    pass\n");
    fs::write(&new, "def a():\n    pass\n\n").unwrap();
    look(&pane, cx);
    assert_eq!(shown(&pane, cx), "|def a():\n    pass\n\n");
}

/// Also when the system's dialog has asked: not each does.
#[gpui::test]
fn another_file_goes_only_when_the_person_says_so(cx: &mut TestAppContext) {
    let files = Files::new();
    let (old, new) = (files.write("a.rs", "a\n"), files.write("b.rs", "theirs\n"));
    let (pane, cx) = of_file(&old, &files.platform, cx);
    cx.simulate_input("x");
    goes_to(&new, cx);
    assert_eq!(cx.pending_prompt().unwrap().0, "Replace “b.rs”?");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&new).unwrap(), "theirs\n");
    assert_eq!(file(&pane, cx), old);
    assert!(pane.read_with(cx, |pane, _| pane.is_unsaved()));
    goes_to(&new, cx);
    cx.simulate_prompt_answer("Replace");
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&new).unwrap(), "xa\n");
    assert_eq!((file(&pane, cx), &*fs::read_to_string(&old).unwrap()), (new, "a\n"));
    // Nobody picks one.
    dispatch("file.saveAs", cx);
    cx.simulate_new_path_selection(|_| None);
    cx.run_until_parked();
    assert_eq!((cx.has_pending_prompt(), said(&pane, cx)), (false, None));
}

/// The file it is already: that is a save, and like one it says when somebody
/// else wrote there.
#[gpui::test]
fn to_the_file_it_is(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a.rs", "a\n");
    let (pane, cx) = of_file(&path, &files.platform, cx);
    cx.simulate_input("x");
    goes_to(&path, cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(fs::read_to_string(&path).unwrap(), "xa\n");
    cx.simulate_input("y");
    files.write("a.rs", "theirs\n");
    let saved = save_to(&pane, &path, cx);
    assert_eq!(saved.now_or_never(), Some(false));
    assert_eq!((asks(&pane, cx), &*fs::read_to_string(&path).unwrap()), ("conflict", "theirs\n"));
}

/// It would be one file in two panes, and each would write over the other.
#[gpui::test]
fn not_to_one_that_is_open_elsewhere(cx: &mut TestAppContext) {
    let files = Files::new();
    let (old, new) = (files.write("a.rs", "a\n"), files.write("b.rs", "theirs\n"));
    let (pane, cx) = of_file(&old, &files.platform, cx);
    let (open, own) = (new.clone(), pane.entity_id());
    pane.update(cx, |pane, _| {
        pane.options.others = Others::new(move |file, asks, _| {
            assert_eq!(asks, own);
            file == open
        });
    });
    goes_to(&new, cx);
    let (title, why) = cx.pending_prompt().unwrap();
    assert_eq!(title, "“b.rs” could not be saved");
    assert!(why.starts_with("It is open in another tab"), "{why}");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!((file(&pane, cx), &*fs::read_to_string(&new).unwrap()), (old, "theirs\n"));
}

#[gpui::test]
fn a_folder_that_isnt_there(cx: &mut TestAppContext) {
    let files = Files::new();
    let old = files.write("a.rs", "a\n");
    let (pane, cx) = of_file(&old, &files.platform, cx);
    cx.simulate_input("x");
    let saved = save_to(&pane, &files.folder.path().join("not here").join("b.rs"), cx);
    assert_eq!(cx.pending_prompt().unwrap().0, "“b.rs” could not be saved");
    cx.simulate_prompt_answer("OK");
    cx.run_until_parked();
    assert_eq!((saved.now_or_never(), file(&pane, cx)), (Some(false), old.clone()));
    // It is as it was, and saves as before.
    assert!(pane.read_with(cx, |pane, _| pane.is_unsaved()));
    dispatch("file.save", cx);
    assert_eq!(fs::read_to_string(&old).unwrap(), "xa\n");
}

/// A link leads to the file it leads to, which is asked about and written; the
/// link stays one.
#[cfg(unix)]
#[gpui::test]
fn through_a_link(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let files = Files::new();
    let (old, behind) = (files.write("a.rs", "a\n"), files.write("b.rs", "theirs\n"));
    let link = files.folder.path().join("link.rs");
    std::os::unix::fs::symlink(&behind, &link).unwrap();
    let (pane, cx) = of_file(&old, &files.platform, cx);
    goes_to(&link, cx);
    assert_eq!(cx.pending_prompt().unwrap().0, "Replace “link.rs”?");
    cx.simulate_prompt_answer("Replace");
    cx.run_until_parked();
    assert_eq!(fs::read_to_string(&behind).unwrap(), "a\n");
    assert!(fs::symlink_metadata(&link).unwrap().file_type().is_symlink());
    assert_eq!(file(&pane, cx), link);
    // To where nothing may be made. (The machine's administrator may.)
    let closed = files.folder.path().join("closed");
    fs::create_dir(&closed).unwrap();
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o555)).unwrap();
    let may = fs::write(closed.join("probe"), "").is_ok();
    goes_to(&closed.join("c.rs"), cx);
    if !may {
        assert_eq!(cx.pending_prompt().unwrap().0, "“c.rs” could not be saved");
        cx.simulate_prompt_answer("OK");
        cx.run_until_parked();
        assert_eq!(file(&pane, cx), link);
    }
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o755)).unwrap();
}

/// Where the two names are one file, it gets the name; where they aren't, it
/// is another file. Neither asks.
#[gpui::test]
fn a_name_that_differs_only_in_capitals(cx: &mut TestAppContext) {
    let files = Files::new();
    let old = files.write("readme.md", "a\n");
    let new = files.folder.path().join("README.md");
    let is_one = new.exists();
    let (pane, cx) = of_file(&old, &files.platform, cx);
    cx.simulate_input("x");
    goes_to(&new, cx);
    assert!(!cx.has_pending_prompt());
    let mut names: Vec<_> = fs::read_dir(files.folder.path())
        .unwrap()
        .map(|file| file.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, if is_one { &["README.md"][..] } else { &["README.md", "readme.md"] });
    assert_eq!((file(&pane, cx), &*fs::read_to_string(&new).unwrap()), (new, "xa\n"));
}

#[gpui::test]
fn what_has_no_file_isnt_saved(cx: &mut TestAppContext) {
    let (pane, cx) = of_text("a", Options::default(), cx);
    dispatch("file.saveAs", cx);
    assert!(!cx.did_prompt_for_new_path());
    // Asked without the command, it says why.
    let saved = pane.update_in(cx, |pane, window, cx| pane.save_as(window, cx));
    assert_eq!(saved.now_or_never(), Some(false));
    assert_eq!(said(&pane, cx).as_deref(), Some("Nothing here to save"));
}

/// The old one is closed there before the new one is opened, and what was
/// said of the old one isn't said of the new one.
#[gpui::test]
fn the_server_is_told(cx: &mut TestAppContext) {
    let bench = Bench::new(&[]);
    let (pane, cx) = bench.open("a.go", "a bad one\n", bench.options(), cx);
    until("a problem", cx, |cx| pane.read_with(cx, |pane, _| pane.service.problems.len() == 1));
    let to = |name: &str| bench.folder.path().join("repo").join(name);
    let of = |method: &str| {
        let log = bench.log();
        let of = log.iter().filter(|line| line["method"] == method);
        let name = |line: &serde_json::Value| {
            let uri = line["params"]["textDocument"]["uri"].as_str().unwrap();
            uri.rsplit('/').next().unwrap().to_owned()
        };
        of.map(name).collect::<Vec<_>>()
    };
    let both = ["a.go", "b.go"];
    goes_to(&to("b.go"), cx);
    until("the new one is opened", cx, |_| of("textDocument/didOpen") == both);
    assert_eq!(of("textDocument/didClose"), both[..1]);
    until("its problem", cx, |cx| pane.read_with(cx, |pane, _| pane.service.problems.len() == 1));
    // A language without a server: the one there was is told that it's gone.
    goes_to(&to("c.txt"), cx);
    until("it is closed", cx, |_| of("textDocument/didClose") == both);
    assert_eq!(of("textDocument/didOpen"), both);
    pane.read_with(cx, |pane, _| {
        assert!(pane.service.problems.is_empty());
        assert_eq!(pane.server_words(), None);
    });
}

/// Git's marks are of the file it is now.
#[gpui::test]
fn the_marks_are_of_the_new_file(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    select(&pane, &[0..0], cx);
    cx.simulate_input("x");
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "~0..1");
    // One that git has with other lines.
    goes_to(&checkout.file("src/main.rs"), cx);
    cx.simulate_prompt_answer("Replace");
    cx.run_until_parked();
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "~0..1 +2..7");
    // One that git doesn't have yet.
    goes_to(&checkout.file("src/new.rs"), cx);
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "");
}

/// The menu names the program that files were opened in last, once there is one. What
/// opens it is the owner's.
#[gpui::test]
fn in_another_program(cx: &mut TestAppContext) {
    let files = Files::new();
    let path = files.write("a.txt", "one");
    let last = Rc::new(RefCell::new(None));
    let opener = Opener::new({
        let last = last.clone();
        move |_| last.borrow().map(Into::into)
    });
    let (pane, cx) = of_file(&path, &files.platform, cx);
    pane.update(cx, |pane, _| pane.options.opener = opener);
    let asked = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, cx| {
        let asked = asked.clone();
        let hear = move |_: Entity<EditorPane>, event: &EditorEvent, _: &mut gpui::App| {
            if let EditorEvent::OpenElsewhere { asks } = event {
                asked.borrow_mut().push(*asks);
            }
        };
        cx.subscribe(&pane, hear).detach();
    });
    let lines = |cx: &mut VisualTestContext| {
        dispatch("editor.showMenu", cx);
        let rows = pane.read_with(cx, |pane, _| pane.menu_rows()).unwrap();
        let rows = rows.into_iter().filter(|it| it.starts_with("Open "));
        rows.collect::<Vec<_>>()
    };
    assert_eq!(lines(cx), ["Open With…|"]);
    cx.simulate_keystrokes("escape");
    *last.borrow_mut() = Some("Zed");
    assert_eq!(lines(cx), ["Open in Zed|", "Open With…|"]);
    // To the first that begins so, and to the next.
    cx.simulate_keystrokes("o enter");
    assert_eq!(asked.take(), [false]);
    lines(cx);
    cx.simulate_keystrokes("o o enter");
    assert_eq!(asked.take(), [true]);
    // By its key, also where there was none: the owner asks then.
    dispatch("editor.openElsewhere", cx);
    assert_eq!(asked.take(), [false]);
}
