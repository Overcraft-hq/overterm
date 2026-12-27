//! The marks beside the lines, with a git of the test's own.

use std::fs;

use gpui::{AppContext as _, Entity, TestAppContext, VisualTestContext};

use super::navigating::Checkout;
use super::serving::until;
use super::{select, shown};
use crate::marks::said;
use crate::{EditorPane, Options};

const BEFORE: &str = "one\ntwo\nthree\nfour\nfive\nsix\nseven\n";
const UNDO: &str = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };

/// A checkout whose last commit has `text` as `a file.txt`.
fn committed(text: &str) -> Option<Checkout> {
    let checkout = Checkout::new()?;
    fs::write(checkout.file(NAME), text).unwrap();
    commit(&checkout);
    Some(checkout)
}

const NAME: &str = "src/a şey.txt";

fn commit(checkout: &Checkout) {
    checkout.git(&["add", "--all"]).unwrap();
    checkout.git(&["commit", "--quiet", "--message", "one"]).unwrap();
}

fn marks(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, _| said(&pane.marks.changes, pane.text()))
}

fn idle(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    until("git has answered and the lines are compared", cx, |cx| {
        // Nobody types any more.
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        pane.read_with(cx, |pane, _| pane.marks.is_settled())
    });
}

fn asked(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> usize {
    pane.read_with(cx, |pane, _| pane.marks.asked)
}

#[gpui::test]
fn lines_added_changed_and_gone(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    fs::write(checkout.file(NAME), "zero\none\nTwo\nthree\nsix\nseven\n").unwrap();
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "+0..1 ~2..3 -4(2)");
    // Before anything is compared again they are where their lines went.
    select(&pane, &[0..0], cx);
    cx.simulate_input("a");
    cx.simulate_keystrokes("enter");
    assert!(!pane.read_with(cx, |pane, _| pane.marks.is_settled()));
    assert_eq!(marks(&pane, cx), "+0..2 ~3..4 -5(2)");
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "+0..2 ~3..4 -5(2)");
    // One typed as it was is no change.
    let two = "a\nzero\none\n".len();
    select(&pane, &[two..two + 1], cx);
    cx.simulate_input("t");
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "+0..2 -5(2)");
    cx.simulate_keystrokes(UNDO);
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "+0..2 ~3..4 -5(2)");
    // None of it was git's to say.
    assert_eq!(asked(&pane, cx), 1);
}

#[gpui::test]
fn a_commit_takes_them_away(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let after = BEFORE.replace("two", "2");
    fs::write(checkout.file(NAME), &after).unwrap();
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "~1..2");
    let is_followed = |cx: &mut VisualTestContext| {
        let folder = checkout.file(".git").canonicalize().unwrap();
        // On Windows by the checkout's top, as the file itself is.
        let top = if cfg!(windows) { folder.parent().unwrap().to_owned() } else { folder };
        cx.run_until_parked();
        checkout.platform.watchers().roots().contains(&top)
    };
    until("git's folder is followed", cx, is_followed);
    commit(&checkout);
    until("the commit was heard of", cx, |cx| {
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        marks(&pane, cx).is_empty()
    });
    // And a step back in the history brings it again.
    checkout.git(&["reset", "--quiet", "--soft", "HEAD~1"]).unwrap();
    until("so was that", cx, |cx| {
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        marks(&pane, cx) == "~1..2"
    });
}

/// Behind another tab nothing is asked nor compared; seen again it is.
#[gpui::test]
fn nothing_is_done_while_it_isnt_seen(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    idle(&pane, cx);
    assert_eq!((marks(&pane, cx), asked(&pane, cx)), (String::new(), 1));
    let root = cx.update(|window, cx| {
        let root = window.root::<super::Shown>().flatten().unwrap();
        window.replace_root(cx, |_, _| gpui::Empty);
        root
    });
    cx.run_until_parked();
    pane.update_in(cx, |pane, window, cx| {
        pane.select(&[0..0], cx);
        pane.type_text(None, "zero\n", window, cx);
        pane.asks_for_marks(cx);
    });
    cx.executor().advance_clock(std::time::Duration::from_secs(10));
    cx.run_until_parked();
    assert_eq!((marks(&pane, cx), asked(&pane, cx)), (String::new(), 1));
    assert!(!pane.read_with(cx, |pane, _| pane.marks.is_settled()));
    cx.update(|window, cx| {
        window.replace_root(cx, |_, cx| super::Shown(root.read(cx).0.clone()));
    });
    idle(&pane, cx);
    assert_eq!((marks(&pane, cx), asked(&pane, cx)), ("+0..1".into(), 2));
}

const NEXT: &str = "alt-f5";
const PREVIOUS: &str = "shift-alt-f5";

#[gpui::test]
fn from_one_change_to_the_next(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let after = "zero\none\nTwo\n2\nthree\nsix\nseven\n8\n9\n";
    fs::write(checkout.file(NAME), after).unwrap();
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    idle(&pane, cx);
    let mut go = |key: &str| {
        cx.simulate_keystrokes(key);
        let words = pane.read_with(cx, |pane, _| pane.said.clone()).unwrap_or_default();
        let text = shown(&pane, cx);
        let line = text.lines().find(|line| line.contains('|')).unwrap();
        format!("{line} {words}")
    };
    assert_eq!(go(NEXT), "|Two Change 2 of 4: 1 line changed to 2");
    assert_eq!(go(NEXT), "|six Change 3 of 4: 2 lines removed here");
    assert_eq!(go(NEXT), "|8 Change 4 of 4: 2 lines added");
    // Round the end, and back.
    assert_eq!(go(NEXT), "|zero Change 1 of 4: 1 line added");
    assert_eq!(go(PREVIOUS), "|8 Change 4 of 4: 2 lines added");
    assert_eq!(go(PREVIOUS), "|six Change 3 of 4: 2 lines removed here");
}

#[gpui::test]
fn where_there_is_nothing_to_compare_with(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let new = checkout.file("new.txt");
    fs::write(&new, "one\n").unwrap();
    let pointer = "version https://git-lfs.github.com/spec/v1\noid sha256:0\nsize 1\n";
    fs::write(checkout.file("large"), pointer).unwrap();
    checkout.git(&["add", "large"]).unwrap();
    checkout.git(&["commit", "--quiet", "--message", "two"]).unwrap();
    fs::write(checkout.file("large"), "what it stands for\n").unwrap();
    let words = |pane: &Entity<EditorPane>, cx: &mut VisualTestContext| {
        cx.simulate_keystrokes(NEXT);
        pane.read_with(cx, |pane, _| pane.said.clone()).unwrap_or_default()
    };
    let none = "The last commit has no such file to compare this one with";
    let (pane, cx) = checkout.open("new.txt", checkout.options(), cx);
    idle(&pane, cx);
    assert_eq!((marks(&pane, cx), words(&pane, cx)), (String::new(), none.into()));
    let open = |name: &str, options: Options, cx: &mut VisualTestContext| {
        let (file, platform) = (checkout.file(name), checkout.platform.clone());
        let pane = cx.update(|window, cx| {
            let look = crate::Look::default();
            let pane = cx.new(|cx| EditorPane::open(file, &platform, options, look, window, cx));
            let shown = pane.clone();
            window.replace_root(cx, |_, _| super::Shown(shown));
            window.focus(&gpui::Focusable::focus_handle(&pane, cx), cx);
            pane
        });
        until("it is read", cx, |cx| pane.read_with(cx, |pane, _| !pane.is_reading()));
        idle(&pane, cx);
        pane
    };
    let pane = open("large", checkout.options(), cx);
    assert_eq!((marks(&pane, cx), words(&pane, cx)), (String::new(), none.into()));
    let pane = open(NAME, checkout.options(), cx);
    let same = "Nothing is changed since the last commit";
    assert_eq!((marks(&pane, cx), words(&pane, cx)), (String::new(), same.into()));
    let pane = open(NAME, Options { git_marks: false, ..checkout.options() }, cx);
    let off = "What is changed isn't marked in this text";
    assert_eq!((asked(&pane, cx), words(&pane, cx)), (0, off.into()));
    // Its first commit is heard of too, by whoever saves it.
    let pane = open("new.txt", checkout.options(), cx);
    commit(&checkout);
    cx.simulate_input("zero ");
    pane.update_in(cx, |pane, window, cx| pane.save(window, cx).detach());
    until("it has marks now", cx, |cx| {
        cx.executor().advance_clock(std::time::Duration::from_secs(1));
        marks(&pane, cx) == "~0..1"
    });
}

/// As on Windows, where git writes `\r\n` for what it keeps as `\n`.
#[gpui::test]
fn another_line_ending_is_no_change(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    fs::write(checkout.file(NAME), BEFORE.replace('\n', "\r\n").replace("two", "2")).unwrap();
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "~1..2");
}

/// A link is marked by what it leads to.
#[cfg(unix)]
#[gpui::test]
fn through_a_link(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    std::os::unix::fs::symlink(checkout.file(NAME), checkout.file("link")).unwrap();
    fs::write(checkout.file(NAME), BEFORE.replace("two", "2")).unwrap();
    let (pane, cx) = checkout.open("link", checkout.options(), cx);
    idle(&pane, cx);
    assert_eq!(marks(&pane, cx), "~1..2");
}
