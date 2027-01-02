//! A file followed through the system's own watching, while others write,
//! move and delete around it.

use std::cell::RefCell;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};
use overterm_platform::watch::Watchers;

use super::disk::{Files, asks, look};
use super::of_file;
use crate::{EditorPane, Look, Options};

/// A checkout `tree` with the file `src/deep/a` in it, as far as anyone can
/// tell who asks no git.
struct Tree {
    files: Files,
    top: PathBuf,
    file: PathBuf,
}

impl Tree {
    fn new() -> Self {
        let files = Files::new();
        let top = files.folder.path().canonicalize().unwrap().join("place/tree");
        fs::create_dir_all(top.join("src/deep")).unwrap();
        fs::write(top.join(".git"), "gitdir: elsewhere\n").unwrap();
        let file = top.join("src/deep/a");
        fs::write(&file, "one\n").unwrap();
        Self { files, top, file }
    }

    fn followed(&self) -> Vec<PathBuf> {
        self.files.platform.watchers().roots()
    }

    /// Opened, and followed from here on.
    fn open<'a>(
        &self,
        file: &Path,
        cx: &'a mut TestAppContext,
    ) -> (Entity<EditorPane>, &'a mut VisualTestContext) {
        let (pane, cx) = of_file(file, &self.files.platform, cx);
        // It looks once when the watching has begun, for what came before.
        until("followed", cx, |cx| heard(&pane, cx) >= 1);
        (pane, cx)
    }
}

#[track_caller]
fn until(what: &str, cx: &mut VisualTestContext, is_so: impl Fn(&mut VisualTestContext) -> bool) {
    let begun = Instant::now();
    loop {
        cx.run_until_parked();
        if is_so(cx) {
            return;
        }
        assert!(begun.elapsed() < Duration::from_secs(20), "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn heard(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> usize {
    pane.read_with(cx, |pane, _| pane.disk.heard)
}

/// After a folder above it went. Linux tells nobody who watches another: it is
/// found at the next look, as when its window is gone back to.
#[track_caller]
fn until_gone(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    if cfg!(target_os = "linux") {
        look(pane, cx);
    }
    until("gone", cx, |cx| asks(pane, cx) == "gone");
}

fn reads(text: &str, pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    until(text, cx, |cx| pane.read_with(cx, |pane, _| *pane.text() == text));
}

#[gpui::test]
fn a_change_is_heard_of(cx: &mut TestAppContext) {
    let tree = Tree::new();
    let (pane, cx) = tree.open(&tree.file, cx);
    let followed = if cfg!(windows) { &tree.top } else { tree.file.parent().unwrap() };
    assert_eq!(tree.followed(), [followed]);
    fs::write(&tree.file, "two\n").unwrap();
    reads("two\n", &pane, cx);
    // As others save: a new file in its place.
    let new = tree.top.join("src/deep/new");
    fs::write(&new, "three\n").unwrap();
    fs::rename(&new, &tree.file).unwrap();
    reads("three\n", &pane, cx);
}

/// One that isn't there is waited for.
#[gpui::test]
fn one_that_is_made_is_heard_of(cx: &mut TestAppContext) {
    let tree = Tree::new();
    let new = tree.file.with_file_name("new");
    let (pane, cx) = tree.open(&new, cx);
    fs::write(&new, "two\n").unwrap();
    reads("two\n", &pane, cx);
    // And followed from then on.
    fs::write(&new, "three\n").unwrap();
    reads("three\n", &pane, cx);
}

/// Saved elsewhere, it is that file which is followed, and the other no more.
#[gpui::test]
fn what_was_saved_elsewhere_is_heard_of(cx: &mut TestAppContext) {
    let tree = Tree::new();
    let (pane, cx) = tree.open(&tree.file, cx);
    let new = tree.files.folder.path().canonicalize().unwrap().join("other");
    fs::create_dir(&new).unwrap();
    let new = new.join("b");
    let before = heard(&pane, cx);
    let saved =
        cx.update(|window, cx| pane.update(cx, |pane, cx| pane.save_to(new.clone(), window, cx)));
    cx.run_until_parked();
    assert_eq!(futures::FutureExt::now_or_never(saved), Some(true));
    until("followed", cx, |cx| heard(&pane, cx) > before);
    assert_eq!(tree.followed(), [new.parent().unwrap()]);
    fs::write(&new, "two\n").unwrap();
    reads("two\n", &pane, cx);
}

/// A build beside it: thousands of files, and the interface does nothing.
#[gpui::test]
fn what_happens_to_other_files_wakes_nobody(cx: &mut TestAppContext) {
    let tree = Tree::new();
    let (pane, cx) = tree.open(&tree.file, cx);
    // What was before the watching began may still be told.
    std::thread::sleep(Duration::from_millis(600));
    cx.run_until_parked();
    let before = heard(&pane, cx);
    for folder in [tree.top.join("target/debug"), tree.file.parent().unwrap().to_owned()] {
        fs::create_dir_all(&folder).unwrap();
        for number in 0..1_000 {
            let file = folder.join(format!("{number}.o"));
            fs::write(&file, "object").unwrap();
            fs::rename(&file, folder.join(format!("{number}"))).unwrap();
        }
    }
    std::thread::sleep(Duration::from_secs(1));
    cx.run_until_parked();
    // A last word of the file's own making may come late.
    let more = heard(&pane, cx) - before;
    assert!(more <= 1, "woken {more} times");
    // And it is still followed.
    fs::write(&tree.file, "two\n").unwrap();
    reads("two\n", &pane, cx);
}

#[gpui::test]
fn folders_above_an_open_file_can_be_renamed(cx: &mut TestAppContext) {
    let tree = Tree::new();
    let (pane, cx) = tree.open(&tree.file, cx);
    let (source, moved) = (tree.top.join("src"), tree.top.join("source"));
    fs::rename(&source, &moved).unwrap();
    until_gone(&pane, cx);
    fs::rename(&moved, &source).unwrap();
    // Its own folder, watched elsewhere than on Windows, went, and nothing more
    // need be told of it: it is asked every two seconds from then on, which a
    // test's clock never says are over.
    let asked = |cx: &mut VisualTestContext| {
        if !cfg!(windows) {
            look(&pane, cx);
        }
    };
    asked(cx);
    until("back", cx, |cx| asks(&pane, cx) == "nothing");
    // The whole of it, as a worktree moves.
    fs::rename(&tree.top, tree.files.folder.path().join("elsewhere")).unwrap();
    asked(cx);
    until_gone(&pane, cx);
}

#[gpui::test]
fn a_worktree_with_an_open_file_is_gits_to_move_and_remove(cx: &mut TestAppContext) {
    let files = Files::new();
    let root = files.folder.path().canonicalize().unwrap();
    let main = root.join("main");
    let git = |folder: &Path, arguments: &[&str]| {
        let mut git = std::process::Command::new("git");
        // A hook that runs the tests has its own repository in these.
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("GIT_") {
                git.env_remove(name);
            }
        }
        git.env("GIT_CONFIG_NOSYSTEM", "1").env("GIT_CONFIG_GLOBAL", root.join("none"));
        // Windows: it takes the longer way of writing a path for a server's.
        let folder = folder.to_str().unwrap().trim_start_matches(r"\\?\");
        git.current_dir(folder).args(["-c", "user.name=test"]);
        git.args(["-c", "user.email=test@example.invalid"]).args(arguments);
        let said = git.output().ok()?;
        assert!(said.status.success(), "{arguments:?}: {said:?}");
        Some(())
    };
    fs::create_dir_all(main.join("src")).unwrap();
    fs::write(main.join("src/a"), "one\n").unwrap();
    if git(&main, &["init", "-q", "-b", "main"]).is_none() {
        eprintln!("not tested: there is no git here");
        return;
    }
    git(&main, &["add", "-A"]);
    git(&main, &["commit", "-q", "-m", "one"]);
    git(&main, &["worktree", "add", "-q", "--detach", "../tree"]);
    let tree = Tree { file: root.join("tree/src/a"), top: root.join("tree"), files };
    let (pane, cx) = tree.open(&tree.file, cx);
    git(&main, &["worktree", "move", "../tree", "../moved"]);
    until_gone(&pane, cx);
    let file = root.join("moved/src/a");
    let another = open_beside(&tree, &file, cx);
    until("followed", cx, |cx| heard(&another, cx) >= 1);
    git(&main, &["worktree", "remove", "../moved"]);
    assert!(!root.join("moved").exists());
    until_gone(&another, cx);
}

/// Another one, in the same window.
fn open_beside(tree: &Tree, file: &Path, cx: &mut VisualTestContext) -> Entity<EditorPane> {
    let (file, platform) = (file.to_owned(), tree.files.platform.clone());
    cx.update(|window, cx| {
        cx.new(|cx| {
            EditorPane::open(file, &platform, Options::default(), Look::default(), window, cx)
        })
    })
}

#[gpui::test]
fn a_link_is_followed_to_where_it_leads(cx: &mut TestAppContext) {
    let tree = Tree::new();
    let elsewhere = tree.files.folder.path().canonicalize().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let target = elsewhere.join("target");
    fs::write(&target, "one\n").unwrap();
    let link = tree.top.join("src/link");
    #[cfg(unix)]
    let made = std::os::unix::fs::symlink(&target, &link);
    #[cfg(windows)]
    let made = std::os::windows::fs::symlink_file(&target, &link);
    if let Err(error) = made {
        eprintln!("not tested: no link can be made here ({error})");
        return;
    }
    let (pane, cx) = tree.open(&link, cx);
    let near = if cfg!(windows) { tree.top.clone() } else { tree.top.join("src") };
    assert_eq!(tree.followed(), [elsewhere, near]);
    fs::write(&target, "two\n").unwrap();
    reads("two\n", &pane, cx);
    // The link itself, to another file.
    fs::remove_file(&link).unwrap();
    fs::rename(&tree.file, &link).unwrap();
    until("the other", cx, |cx| pane.read_with(cx, |pane, _| *pane.text() == "one\n"));
}

#[gpui::test]
fn the_last_editor_closed_lets_the_folder_go(cx: &mut TestAppContext) {
    let tree = Tree::new();
    let another = tree.top.join("src/deep/b");
    fs::write(&another, "").unwrap();
    let (first, cx) = tree.open(&tree.file, cx);
    let second = open_beside(&tree, &another, cx);
    until("followed", cx, |cx| heard(&second, cx) >= 1);
    let followed = tree.followed();
    assert_eq!(followed.len(), 1, "one for both: {followed:?}");
    // The first is what its window shows.
    cx.update(|window, cx| {
        let empty =
            cx.new(|cx| EditorPane::with_text("", Options::default(), Look::default(), window, cx));
        window.replace_root(cx, |_, _| super::Shown(empty))
    });
    drop(first);
    // What was dropped goes with the next thing that happens.
    cx.update(|_, _| ());
    cx.run_until_parked();
    assert_eq!(tree.followed(), followed);
    fs::write(&another, "two\n").unwrap();
    reads("two\n", &second, cx);
    drop(second);
    cx.update(|_, _| ());
    until("let go", cx, |_| tree.followed().is_empty());
    // To Windows as well, a moment later on the watcher's own thread: what is
    // above a watched folder keeps its name.
    let place = tree.top.parent().unwrap();
    until("free", cx, |_| fs::rename(place, place.with_file_name("elsewhere")).is_ok());
}

thread_local! {
    /// Of the last test on this thread that left its file open.
    static LEFT: RefCell<Watchers> = RefCell::default();
}

#[gpui::test]
fn one_left_open_at_the_end(cx: &mut TestAppContext) {
    let tree = Tree::new();
    let (_pane, _) = tree.open(&tree.file, cx);
    assert_eq!(tree.followed().len(), 1);
    LEFT.set(tree.files.platform.watchers().clone());
}

/// Else every test holds on to what its panes followed, until there is nothing
/// left to follow with for the last ones.
#[test]
fn a_test_that_is_over_follows_nothing() {
    one_left_open_at_the_end();
    let left = LEFT.take().roots();
    assert!(left.is_empty(), "{left:?}");
}
