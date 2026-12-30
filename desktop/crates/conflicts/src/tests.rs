//! A merge of the tests' own, in an isolated run's home: never a person's.

use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

use gpui::{AppContext as _, Entity, Focusable as _, TestAppContext, VisualTestContext};
use overterm_editor::{EditorPane, Look, Options};
use overterm_git::conflict::Side;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{App, Folder, Platform};
use overterm_text::Rope;

use crate::{ConflictPanes, Sides};

const APP: App = App { id: "overterm.test.conflicts", name: "Test", folder: "test-conflicts" };

const TWO: &str = "\
one
<<<<<<< HEAD
ours
=======
theirs
>>>>>>> cart
two
<<<<<<< HEAD
||||||| base
was
=======
theirs
more
>>>>>>> cart
three
";

#[test]
fn sides_are_each_side_taken_with_their_lines() {
    let sides = Sides::of(&Rope::from(TWO)).expect("two conflicts");
    assert_eq!(sides.count(), 2);
    let lines =
        |side: Side| sides.side(side).lines.iter().map(|it| it.to_string()).collect::<Vec<_>>();
    assert_eq!(lines(Side::Ours), ["one", "ours", "two", "three"]);
    assert_eq!(lines(Side::Theirs), ["one", "theirs", "two", "theirs", "more", "three"]);
    // Ours has nothing in the second: it would stand before "three".
    assert_eq!(sides.ours.conflicts, [1..2, 3..3]);
    assert_eq!(sides.theirs.conflicts, [1..2, 3..5]);
    assert_eq!(sides.ours.title(Side::Ours), "Ours · HEAD");
    assert_eq!(sides.theirs.title(Side::Theirs), "Theirs · cart");
    assert_eq!(sides.theirs.conflict_at(4), Some(1));
    assert_eq!(sides.theirs.conflict_at(5), None);
}

#[test]
fn the_current_one_is_the_editors() {
    let sides = Sides::of(&Rope::from(TWO)).unwrap();
    assert_eq!(sides.current(0), Some(0), "above the first: the first");
    assert_eq!(sides.current(TWO.find("ours").unwrap()), Some(0));
    assert_eq!(sides.current(TWO.find("two").unwrap()), Some(1), "between: the next");
    assert_eq!(sides.current(TWO.len()), Some(1), "below the last: the last");
}

#[test]
fn a_text_without_clear_ones_has_no_sides() {
    assert_eq!(Sides::of(&Rope::from("one\ntwo\n")), None);
    assert_eq!(Sides::of(&Rope::from("one\n<<<<<<< HEAD\nnot closed\n")), None);
}

#[test]
fn a_failed_stage_says_its_first_line() {
    assert_eq!(
        crate::stage_failed("\n  fatal: no repository\nmore"),
        "Not marked resolved: fatal: no repository"
    );
}

/// A repository `shop` whose `cart.txt` is in conflict after merging `cart`.
struct Home {
    platform: Platform,
    processes: Processes,
}

impl Home {
    fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let it = Self { platform, processes };
        it.write("cart.txt", "one\nsame\nthree\n");
        it.git(&["init", "--quiet", "--initial-branch=main"]);
        it.git(&["config", "user.name", "Test"]);
        it.git(&["config", "user.email", "test@example.com"]);
        it.git(&["add", "--all"]);
        it.git(&["commit", "--quiet", "--message=one"]);
        it.git(&["checkout", "--quiet", "-b", "cart"]);
        it.write("cart.txt", "one\ntheirs\nthree\n");
        it.git(&["commit", "--quiet", "--all", "--message=theirs"]);
        it.git(&["checkout", "--quiet", "main"]);
        it.write("cart.txt", "one\nours\nthree\n");
        it.git(&["commit", "--quiet", "--all", "--message=ours"]);
        let merged = it.command(&["merge", "--quiet", "cart"]).output().unwrap();
        assert!(!merged.status.success(), "the merge stops on the conflict");
        it
    }

    fn shop(&self) -> PathBuf {
        self.platform.folders().path(Folder::Home).join("shop")
    }

    fn file(&self) -> PathBuf {
        self.shop().join("cart.txt")
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::create_dir_all(self.shop()).unwrap();
        std::fs::write(self.shop().join(name), text).unwrap();
    }

    fn command(&self, arguments: &[&str]) -> Command {
        let home = self.platform.folders().path(Folder::Home);
        let mut command = Command::new("git");
        command
            .args(arguments)
            .current_dir(self.shop())
            .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", home);
        command
    }

    fn git(&self, arguments: &[&str]) -> String {
        let ended = self.command(arguments).output().unwrap();
        assert!(
            ended.status.success(),
            "git {arguments:?}: {}",
            String::from_utf8_lossy(&ended.stderr)
        );
        String::from_utf8_lossy(&ended.stdout).into_owned()
    }
}

struct Shown(Entity<ConflictPanes>);

impl gpui::Render for Shown {
    fn render(
        &mut self,
        _: &mut gpui::Window,
        _: &mut gpui::Context<Self>,
    ) -> impl gpui::IntoElement {
        use gpui::prelude::*;
        gpui::div().size_full().child(self.0.clone())
    }
}

fn open<'a>(
    home: &Home,
    cx: &'a mut TestAppContext,
) -> (Entity<ConflictPanes>, &'a mut VisualTestContext) {
    // Reading a file and running git are threads', which a test's clock doesn't know.
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let cx = cx.add_empty_window();
    let (file, platform, processes) = (home.file(), home.platform.clone(), home.processes.clone());
    let panes = cx.update(|window, cx| {
        let editor = cx.new(|cx| {
            EditorPane::open(file, &platform, Options::default(), Look::default(), window, cx)
        });
        let environment = platform.environment();
        let panes = cx.new(|cx| ConflictPanes::new(editor.clone(), &processes, &environment, cx));
        let shown = panes.clone();
        window.replace_root(cx, |_, _| Shown(shown));
        window.focus(&editor.focus_handle(cx), cx);
        panes
    });
    (panes, cx)
}

fn until(
    cx: &mut VisualTestContext,
    what: &str,
    mut done: impl FnMut(&mut VisualTestContext) -> bool,
) {
    for _ in 0..400 {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("never: {what}");
}

#[gpui::test]
fn three_panes_accept_a_side_and_git_hears_it_resolved(cx: &mut TestAppContext) {
    let home = Home::new();
    let (panes, cx) = open(&home, cx);
    until(cx, "git says it is unmerged", |cx| {
        panes.read_with(cx, |it, _| it.left() == 1 && it.is_unmerged() == Some(true))
    });
    assert!(cx.debug_bounds("conflict panes").is_some(), "the switch is there");
    assert!(cx.debug_bounds("conflict ours").is_none(), "no sides until asked");

    panes.update(cx, |it, cx| it.toggle_sides(cx));
    until(cx, "the sides are made", |cx| panes.read_with(cx, |it, _| it.shows_sides()));
    assert!(cx.debug_bounds("conflict ours").is_some());
    assert!(cx.debug_bounds("conflict theirs").is_some());
    panes.read_with(cx, |it, _| {
        let sides = it.sides().unwrap();
        assert_eq!(sides.ours.lines, ["one", "ours", "three"].map(gpui::SharedString::from));
        assert_eq!(sides.theirs.lines, ["one", "theirs", "three"].map(gpui::SharedString::from));
        assert_eq!(sides.ours.title(Side::Ours), "Ours · HEAD");
        assert_eq!(it.current(), Some(0));
    });

    // Theirs' Accept takes theirs for the conflict at the caret, through the editor.
    cx.update(|window, cx| panes.update(cx, |it, cx| it.accept(Some(Side::Theirs), window, cx)));
    until(cx, "no conflict is left", |cx| panes.read_with(cx, |it, _| it.left() == 0));
    let editor = panes.read_with(cx, |it, _| it.editor().clone());
    assert_eq!(editor.read_with(cx, |it, _| it.text().to_string()), "one\ntheirs\nthree\n");
    assert!(cx.debug_bounds("conflict ours").is_none(), "the file alone again");

    // The editor's Mark Resolved saves it, and git stages it.
    cx.update(|window, cx| {
        let focus = editor.focus_handle(cx);
        focus.dispatch_action(&overterm_editor::MarkResolved, window, cx);
    });
    until(cx, "git stages it", |cx| panes.read_with(cx, |it, _| it.is_unmerged() == Some(false)));
    assert_eq!(std::fs::read_to_string(home.file()).unwrap(), "one\ntheirs\nthree\n");
    assert_eq!(home.git(&["ls-files", "-u"]), "", "nothing unmerged");
    assert_eq!(home.git(&["diff", "--cached", "--name-only"]).trim(), "cart.txt");
}

#[gpui::test]
fn a_file_without_conflicts_asks_git_nothing(cx: &mut TestAppContext) {
    let home = Home::new();
    home.git(&["merge", "--abort"]);
    let (panes, cx) = open(&home, cx);
    let editor = panes.read_with(cx, |it, _| it.editor().clone());
    until(cx, "the file is read", |cx| editor.read_with(cx, |it, _| !it.is_reading()));
    cx.run_until_parked();
    panes.read_with(cx, |it, _| {
        assert_eq!(it.left(), 0);
        assert_eq!(it.is_unmerged(), None, "git wasn't asked");
    });
    assert!(cx.debug_bounds("conflict panes").is_none());
}
