//! Who last changed the caret's line, with a git of the test's own.

use std::fs;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext};
use overterm_text::position;

use super::marks::{BEFORE, NAME, UNDO, committed, idle};
use super::navigating::Checkout;
use super::serving::until;
use super::{select, take_all_back};
use crate::{EditorPane, Options};

/// `text`, by `author`, in a commit that says `summary`.
fn commit(checkout: &Checkout, text: &str, author: &str, summary: &str) {
    fs::write(checkout.file(NAME), text).unwrap();
    checkout.git(&["add", "--all"]).unwrap();
    let author = format!("{author} <{author}@example.test>");
    checkout.git(&["commit", "--quiet", "--author", &author, "--message", summary]).unwrap();
}

/// What is said of the line at `line`, from 0, once the caret has rested there.
fn who(pane: &Entity<EditorPane>, line: usize, cx: &mut VisualTestContext) -> Option<String> {
    let at = pane.read_with(cx, |pane, _| position::line_start(pane.text(), line));
    select(pane, &[at..at], cx);
    rests(pane, cx);
    said(pane, cx)
}

/// In 1970, so that it is always just now.
pub(super) fn said(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    let said = pane.read_with(cx, |pane, cx| pane.who(0, cx));
    said.map(|(said, _)| said.replace(" · just now · ", ": "))
}

pub(super) fn rests(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) {
    idle(pane, cx);
    until("git has said who", cx, |cx| {
        cx.executor().advance_clock(Duration::from_secs(1));
        pane.read_with(cx, |pane, cx| !pane.lacks_blame(cx) && pane.blamed.is_idle())
    });
}

pub(super) fn asked(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> usize {
    pane.read_with(cx, |pane, _| pane.blamed.asked)
}

#[gpui::test]
fn whose_line_it_is(cx: &mut TestAppContext) {
    for ending in ["\n", "\r\n"] {
        let of = |text: &str| text.replace('\n', ending);
        let Some(checkout) = Checkout::new() else { return };
        // Whatever the machine's git is set to.
        checkout.git(&["config", "core.autocrlf", "false"]).unwrap();
        let after = BEFORE.replace("two", "2");
        commit(&checkout, &of(BEFORE), "Eve", "All of it");
        commit(&checkout, &of(&after), "Ada", "Write it as a number");
        commit(&checkout, &of(&after.replace("six\n", "")), "Bob", "No six");
        let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
        let ada = Some("Ada: Write it as a number".to_owned());
        assert_eq!(who(&pane, 1, cx), ada);
        assert_eq!(who(&pane, 0, cx).as_deref(), Some("Eve: All of it"));
        assert_eq!(who(&pane, 5, cx).as_deref(), Some("Eve: All of it"));
        // At the end there is a line with nothing in it.
        assert_eq!(who(&pane, 6, cx), None);
        assert_eq!(asked(&pane, cx), 1, "all of it was one question");
        // Two lines over it. Neither is saved.
        select(&pane, &[0..0], cx);
        cx.simulate_input("a");
        cx.simulate_keystrokes("enter enter");
        assert_eq!(said(&pane, cx), None, "it isn't known yet what is changed");
        assert_eq!(who(&pane, 0, cx).as_deref(), Some("Not committed yet"));
        assert_eq!(who(&pane, 3, cx), ada);
        cx.simulate_keystrokes("delete");
        assert_eq!(who(&pane, 3, cx).as_deref(), Some("Not committed yet"));
        assert_eq!(who(&pane, 4, cx).as_deref(), Some("Eve: All of it"));
        cx.simulate_keystrokes(UNDO);
        assert_eq!(who(&pane, 3, cx), ada);
        // The line over it is gone.
        take_all_back(&pane, cx, |cx| cx.simulate_keystrokes(UNDO));
        let first = pane.read_with(cx, |pane, _| position::line_start(pane.text(), 1));
        select(&pane, &[0..first], cx);
        cx.simulate_keystrokes("backspace");
        assert_eq!(who(&pane, 0, cx), ada);
        assert_eq!(asked(&pane, cx), 1, "none of it was git's to say");
    }
}

#[gpui::test]
fn another_commit(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    assert_eq!(who(&pane, 1, cx).as_deref(), Some("a: one"));
    // The text stays, and the commit's words are others.
    checkout.git(&["commit", "--quiet", "--amend", "--message", "Another word"]).unwrap();
    until("the commit was heard of", cx, |cx| {
        cx.executor().advance_clock(Duration::from_secs(1));
        said(&pane, cx).as_deref() == Some("a: Another word")
    });
    let more = pane.read_with(cx, |pane, cx| pane.who(0, cx).unwrap().1);
    let id = checkout.git(&["rev-parse", "HEAD"]).unwrap();
    assert_eq!(more, format!("Another word\na · {}", &id[..8]));
}

/// Of a line one stays at: not of each on the way, not while it is typed in, and
/// not behind another tab.
#[gpui::test]
fn git_is_asked_seldom(cx: &mut TestAppContext) {
    let Some(checkout) = committed(&"line\n".repeat(300)) else { return };
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    rests(&pane, cx);
    assert_eq!(asked(&pane, cx), 1);
    // Held down, the key goes through all of them.
    for line in (0..300).step_by(10) {
        select(&pane, &[line * 5..line * 5], cx);
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
    }
    rests(&pane, cx);
    assert_eq!((said(&pane, cx).as_deref(), asked(&pane, cx)), (Some("a: one"), 2));
    // Typed in a part that isn't known.
    select(&pane, &[700..700], cx);
    for _ in 0..10 {
        cx.simulate_input("x");
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }
    assert_eq!(asked(&pane, cx), 2);
    let root = cx.update(|window, cx| {
        let root = window.root::<super::Shown>().flatten().unwrap();
        window.replace_root(cx, |_, _| gpui::Empty);
        root
    });
    cx.run_until_parked();
    select(&pane, &[900..900], cx);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    assert_eq!(asked(&pane, cx), 2);
    let shown = root.read_with(cx, |root, _| root.0.clone());
    cx.update(|window, cx| window.replace_root(cx, |_, _| super::Shown(shown)));
    rests(&pane, cx);
    assert_eq!((said(&pane, cx).as_deref(), asked(&pane, cx)), (Some("a: one"), 3));
}

/// Where there is nothing to say there is no foot for it.
#[gpui::test]
fn a_file_that_no_commit_has(cx: &mut TestAppContext) {
    let Some(checkout) = committed(BEFORE) else { return };
    fs::write(checkout.file("src/new.txt"), "one\n").unwrap();
    let tells = |pane: &EditorPane, cx: &gpui::App| (pane.tells_who(), pane.lacks_blame(cx));
    {
        let (pane, cx) = checkout.open("src/new.txt", checkout.options(), cx);
        idle(&pane, cx);
        assert_eq!(pane.read_with(cx, tells), (false, false));
    }
    // Nor where the marks are off, which know the lines.
    let options = Options { git_marks: false, ..checkout.options() };
    let (pane, cx) = checkout.open(NAME, options, cx);
    cx.run_until_parked();
    assert_eq!(pane.read_with(cx, tells), (false, false));
}

/// `-L`, say, or one that looks like a pattern.
#[cfg(not(windows))]
#[gpui::test]
fn a_file_is_a_file_whatever_its_name(cx: &mut TestAppContext) {
    for name in ["-L", "--porcelain", ":(glob)*", "a\nb", "HEAD"] {
        let Some(checkout) = Checkout::new() else { return };
        fs::write(checkout.file(name), "one\n").unwrap();
        super::marks::commit(&checkout);
        let (pane, cx) = checkout.open(name, checkout.options(), cx);
        assert_eq!(who(&pane, 0, cx).as_deref(), Some("a: one"), "{name}");
    }
}
