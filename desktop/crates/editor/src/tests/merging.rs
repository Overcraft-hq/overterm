//! A merge's conflicts, resolved in the file.

use std::cell::RefCell;
use std::collections::HashSet;
use std::fs;
use std::ops::Range;
use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext};
use overterm_text::{Cancel, MARK_SIZE, MergeConflict, Rope};
use proptest::prelude::*;
use proptest::sample::Index;

use super::changes::{dispatch, press, said, text};
use super::disk::{Files, look};
use super::marks::{NAME, UNDO, commit, committed};
use super::navigating::Checkout;
use super::serving::until;
use super::{of_file, of_text, select, shown};
use crate::{EditorEvent, EditorPane, Options, VimMemory};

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

const NEXT: &str = if cfg!(target_os = "linux") { "ctrl-f8" } else { "alt-f8" };
const PREVIOUS: &str = if cfg!(target_os = "linux") { "ctrl-shift-f8" } else { "shift-alt-f8" };

/// What the bar says; None when there is none.
fn bar(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    pane.read_with(cx, |pane, cx| {
        pane.tells_of_conflicts().then(|| pane.merge_words(cx).to_string())
    })
}

/// The buttons it has, by their names.
fn buttons(cx: &mut VisualTestContext) -> Vec<&'static str> {
    let all = ["previous-conflict", "next-conflict", "ours", "theirs", "both", "resolved"];
    all.into_iter().filter(|one| cx.debug_bounds(one).is_some()).collect()
}

/// The lines as they are shaded: a mark, ours, the base, theirs, unclear.
fn shades(pane: &Entity<EditorPane>, rows: Range<usize>, cx: &mut VisualTestContext) -> String {
    pane.read_with(cx, |pane, _| {
        let look = &pane.look;
        let of = |color| match color {
            color if color == look.text.opacity(0.1) => '#',
            color if color == look.added.opacity(0.14) => 'o',
            color if color == look.caution.opacity(0.1) => 'b',
            color if color == look.note.opacity(0.14) => 't',
            _ => '?',
        };
        let shades = pane.shades(rows.clone());
        let one = |row| {
            let shade = shades.iter().find(|(at, _)| *at == row);
            shade.map_or('.', |(_, color)| of(*color))
        };
        let rows_of: HashSet<_> = shades.iter().map(|(row, _)| *row).collect();
        assert_eq!(rows_of.len(), shades.len(), "one shade a row");
        rows.map(one).collect()
    })
}

/// What the owner is told of the merge.
fn told(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let told = Rc::new(RefCell::new(Vec::new()));
    let kept = told.clone();
    cx.update(|_, cx| {
        let hears = cx.subscribe(pane, move |_, event: &EditorEvent, _| {
            if matches!(event, EditorEvent::Conflicts(_) | EditorEvent::Resolved) {
                kept.borrow_mut().push(event.clone());
            }
        });
        hears.detach();
    });
    told
}

fn open<'a>(
    text: &str,
    cx: &'a mut TestAppContext,
) -> (Files, Entity<EditorPane>, &'a mut VisualTestContext) {
    let files = Files::new();
    let path = files.write("a.txt", text);
    let (pane, cx) = of_file(&path, &files.platform, cx);
    (files, pane, cx)
}

#[gpui::test]
fn one_side_after_the_other(cx: &mut TestAppContext) {
    let (_files, pane, cx) = open(TWO, cx);
    let first = "Conflict 1 of 2 · ours HEAD, theirs cart";
    assert_eq!(bar(&pane, cx).as_deref(), Some(first));
    assert_eq!(shades(&pane, 0..15, cx), ".#o#t#.##b#tt#.");
    assert_eq!(shades(&pane, 4..9, cx), "t#.##");
    assert_eq!(buttons(cx), ["previous-conflict", "next-conflict", "ours", "theirs", "both"]);
    press("theirs", cx);
    // On to the next one, which begins where the caret is.
    let after = TWO.replacen("<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> cart\n", "theirs\n", 1);
    assert_eq!(shown(&pane, cx), after.replacen("<<<<", "|<<<<", 1));
    assert_eq!(bar(&pane, cx).as_deref(), Some("Conflict 1 of 1 · ours HEAD, theirs cart"));
    assert_eq!(shades(&pane, 0..11, cx), "...##b#tt#.");
    press("ours", cx);
    assert_eq!(shown(&pane, cx), "one\ntheirs\ntwo\n|three\n");
    assert_eq!((bar(&pane, cx), buttons(cx)), (None, vec![]));
    assert_eq!(shades(&pane, 0..5, cx), ".....");
    // Each is one step to undo, and is a conflict again.
    cx.simulate_keystrokes(UNDO);
    assert_eq!(text(&pane, cx), after);
    assert_eq!(bar(&pane, cx).as_deref(), Some("Conflict 1 of 1 · ours HEAD, theirs cart"));
    cx.simulate_keystrokes(UNDO);
    assert_eq!((text(&pane, cx), bar(&pane, cx).as_deref()), (TWO.into(), Some(first)));
    assert_eq!(shades(&pane, 0..15, cx), ".#o#t#.##b#tt#.");
    assert!(!pane.read_with(cx, |pane, _| pane.is_unsaved()));
}

#[gpui::test]
fn by_the_keys_and_round_the_end(cx: &mut TestAppContext) {
    let (_files, pane, cx) = open(TWO, cx);
    let (first, second) = (4, TWO.rfind("<<<<<<<").unwrap());
    let places =
        |cx: &mut VisualTestContext| pane.read_with(cx, |pane, cx| pane.selections(cx)[0].start);
    let mut goes = |keys: &str| {
        cx.simulate_keystrokes(keys);
        places(cx)
    };
    assert_eq!(
        [NEXT, NEXT, NEXT, PREVIOUS, PREVIOUS].map(&mut goes),
        [first, second, first, second, first]
    );
    // Inside one, that is the one; between two the next, and below all the last.
    let mut which = |at: usize| {
        select(&pane, &[at..at], cx);
        bar(&pane, cx).unwrap().chars().nth(9).unwrap()
    };
    assert_eq!(
        [0, first + 20, second - 1, second + 9, TWO.len()].map(&mut which),
        ['1', '1', '2', '2', '2']
    );
    select(&pane, &[0..0], cx);
    dispatch("editor.acceptBoth", cx);
    dispatch("editor.acceptBoth", cx);
    assert_eq!(text(&pane, cx), "one\nours\ntheirs\ntwo\ntheirs\nmore\nthree\n");
    let none = Some("There is no conflict in this text");
    for command in ["editor.nextConflict", "editor.previousConflict", "editor.acceptOurs"] {
        dispatch(command, cx);
        assert_eq!(said(&pane, cx).as_deref(), none);
    }
}

/// While the bar is there the person edits as anywhere.
#[gpui::test]
fn edited_by_hand(cx: &mut TestAppContext) {
    let (_files, pane, cx) = open(TWO, cx);
    let told = told(&pane, cx);
    let read = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.merging.read);
    assert_eq!(read(cx), 1);
    let ours = TWO.find("ours").unwrap();
    select(&pane, &[ours + 4..ours + 4], cx);
    cx.simulate_input(" and");
    cx.simulate_keystrokes("enter");
    cx.simulate_input("mine");
    // What is no mark is only gone along with.
    assert_eq!((read(cx), shades(&pane, 0..16, cx)), (1, ".#oo#t#.##b#tt#.".into()));
    dispatch("editor.acceptOurs", cx);
    let text_is = text(&pane, cx);
    assert!(text_is.starts_with("one\nours and\nmine\ntwo\n<<<<<<< HEAD\n"), "{text_is}");
    assert_eq!(*told.borrow(), [EditorEvent::Conflicts(1)]);

    // A mark taken away: nobody knows any more whose lines are whose.
    let middle = text_is.find("=======").unwrap();
    select(&pane, &[middle..middle + 8], cx);
    cx.simulate_keystrokes("backspace");
    let unclear = "Conflict 1 of 1 can only be edited by hand: where one side ends isn’t clear";
    assert_eq!(bar(&pane, cx).as_deref(), Some(unclear));
    assert_eq!(shades(&pane, 3..11, cx), ".??????.");
    assert_eq!(buttons(cx), ["previous-conflict", "next-conflict"]);
    let before = text(&pane, cx);
    dispatch("editor.acceptOurs", cx);
    assert_eq!((said(&pane, cx).as_deref(), text(&pane, cx)), (Some(unclear), before));
    // Its first one as well: what is left of it is said.
    let from = text(&pane, cx).find("<<<<<<<").unwrap();
    let to = text(&pane, cx).find(">>>>>>>").unwrap();
    select(&pane, &[from..to], cx);
    cx.simulate_keystrokes("backspace");
    let left = "Conflict 1 of 1 can only be edited by hand: this mark is all there is of it";
    assert_eq!(bar(&pane, cx).as_deref(), Some(left));
    assert_eq!(told.borrow().len(), 1, "one is left all the while");
    cx.simulate_keystrokes("shift-down backspace");
    assert_eq!(shown(&pane, cx), "one\nours and\nmine\ntwo\n|three\n");
    assert_eq!(bar(&pane, cx), None);
    assert_eq!(told.borrow()[1..], [EditorEvent::Conflicts(0)]);
    // Typed, it is one from the letter that makes it one.
    cx.simulate_input("<<<<<<");
    assert_eq!(bar(&pane, cx), None);
    cx.simulate_input("<");
    cx.simulate_keystrokes("enter");
    let begun = "Conflict 1 of 1 can only be edited by hand: it doesn’t end";
    assert_eq!(bar(&pane, cx).as_deref(), Some(begun));
}

#[gpui::test]
fn one_within_another_is_left_alone(cx: &mut TestAppContext) {
    let nested = format!("<<<<<<< a\n{TWO}=======\n>>>>>>> b\n{TWO}");
    let (_files, pane, cx) = open(&nested, cx);
    let words = "Conflict 1 of 3 can only be edited by hand: another one is within it";
    assert_eq!(bar(&pane, cx).as_deref(), Some(words));
    dispatch("editor.acceptTheirs", cx);
    assert_eq!(text(&pane, cx), nested);
    // The others can be taken.
    cx.simulate_keystrokes(NEXT);
    press("ours", cx);
    assert_eq!(
        text(&pane, cx),
        nested.replacen(
            &format!("b\n{TWO}"),
            &format!(
                "b\n{}",
                TWO.replacen("<<<<<<< HEAD\nours\n=======\ntheirs\n>>>>>>> cart\n", "ours\n", 1)
            ),
            1
        )
    );
}

/// An agent, say, has resolved it meanwhile.
#[gpui::test]
fn someone_else_resolves_it(cx: &mut TestAppContext) {
    let (files, pane, cx) = open(TWO, cx);
    let told = told(&pane, cx);
    files.write("a.txt", "one\nboth\ntwo\nthree\n");
    look(&pane, cx);
    until("the bar goes", cx, |cx| bar(&pane, cx).is_none());
    assert_eq!(*told.borrow(), [EditorEvent::Conflicts(0)]);
    files.write("a.txt", TWO);
    look(&pane, cx);
    until("and comes again", cx, |cx| bar(&pane, cx).is_some());
}

#[gpui::test]
fn whoever_knows_of_the_merge_is_told(cx: &mut TestAppContext) {
    let (files, pane, cx) = open(TWO, cx);
    let told = told(&pane, cx);
    dispatch("editor.markResolved", cx);
    assert_eq!(said(&pane, cx).as_deref(), Some("No merge is known in which this file is"));
    pane.update(cx, |pane, cx| pane.offer_mark_resolved(true, cx));
    cx.run_until_parked();
    assert!(!buttons(cx).contains(&"resolved"), "not yet");
    dispatch("editor.markResolved", cx);
    assert_eq!(said(&pane, cx).as_deref(), Some("Conflicts are left in this text"));
    press("ours", cx);
    press("both", cx);
    assert_eq!(bar(&pane, cx).as_deref(), Some("No conflict is left in this file."));
    assert_eq!(buttons(cx), ["resolved"]);
    assert_eq!(*told.borrow(), [EditorEvent::Conflicts(1), EditorEvent::Conflicts(0)]);
    press("resolved", cx);
    until("it is saved", cx, |_| told.borrow().len() == 3);
    assert_eq!(told.borrow()[2], EditorEvent::Resolved);
    let saved = fs::read_to_string(files.folder.path().join("a.txt")).unwrap();
    assert_eq!(saved, "one\nours\ntwo\ntheirs\nmore\nthree\n");
    // Git was told; the owner takes it back.
    pane.update(cx, |pane, cx| pane.offer_mark_resolved(false, cx));
    cx.run_until_parked();
    assert_eq!(bar(&pane, cx), None);
}

/// A quotation seven deep is none, and a text that is no file's comes from no
/// merge.
#[gpui::test]
fn what_only_looks_like_one(cx: &mut TestAppContext) {
    let quoted = "> a\n>>>>>>> as you wrote\n";
    {
        let (_files, pane, cx) = open(quoted, cx);
        assert_eq!(bar(&pane, cx), None);
        // In a file of which git says it is in a merge, it may be left over.
        pane.update(cx, |pane, cx| pane.offer_mark_resolved(true, cx));
        cx.run_until_parked();
        assert!(bar(&pane, cx).unwrap().starts_with("Conflict 1 of 1 can only"));
    }
    let (pane, cx) = of_text(TWO, Options::default(), cx);
    assert_eq!(bar(&pane, cx), None);
}

#[gpui::test]
fn in_a_text_that_isnt_written_to(cx: &mut TestAppContext) {
    let (_files, pane, cx) = open(TWO, cx);
    pane.update(cx, |pane, cx| pane.set_read_only(true, cx));
    cx.run_until_parked();
    assert_eq!(buttons(cx), ["previous-conflict", "next-conflict"]);
    cx.simulate_keystrokes(NEXT);
    dispatch("editor.acceptOurs", cx);
    assert_eq!(shown(&pane, cx), TWO.replacen("<<<<", "|<<<<", 1));
}

#[gpui::test]
fn with_vims_keys(cx: &mut TestAppContext) {
    let (_files, pane, cx) = open(TWO, cx);
    pane.update_in(cx, |pane, window, cx| pane.set_vim(Some(VimMemory::default()), window, cx));
    cx.simulate_keystrokes(NEXT);
    press("both", cx);
    // The base's mark: its lines are ours then.
    cx.simulate_keystrokes("j d d");
    press("theirs", cx);
    assert_eq!(text(&pane, cx), "one\nours\ntheirs\ntwo\ntheirs\nmore\nthree\n");
    cx.simulate_keystrokes("u u u");
    assert_eq!(text(&pane, cx), TWO);
}

/// All of it is seen that there is room for, wherever it was.
#[gpui::test]
fn far_down_in_a_long_text(cx: &mut TestAppContext) {
    let lines = "a line\n".repeat(60_000);
    let (_files, pane, cx) = open(&format!("{lines}{TWO}{lines}{TWO}"), cx);
    until("the view has all of it", cx, |cx| {
        cx.executor().advance_clock(std::time::Duration::from_millis(20));
        pane.read_with(cx, |pane, _| pane.filling.is_none())
    });
    let sees = |rows: Range<usize>, cx: &mut VisualTestContext| {
        pane.read_with(cx, |pane, cx| {
            let seen = pane.view.read(cx).visible_row_range().unwrap();
            assert!(seen.start <= rows.start && rows.end <= seen.end, "{rows:?} in {seen:?}");
        });
    };
    cx.simulate_keystrokes(NEXT);
    sees(60_001..60_006, cx);
    press("ours", cx);
    // The next one is on the screen: nothing moves.
    sees(60_001..60_010, cx);
    press("ours", cx);
    sees(120_002 + 1..120_002 + 6, cx);
    assert_eq!(bar(&pane, cx).as_deref(), Some("Conflict 1 of 2 · ours HEAD, theirs cart"));
}

fn merged(checkout: &Checkout, style: &str) -> String {
    checkout.git(&["reset", "--quiet", "--hard"]).unwrap();
    let config = format!("merge.conflictStyle={style}");
    let done = checkout.try_git(&["-c", &config, "merge", "--quiet", "other"]).unwrap();
    assert!(!done.status.success(), "{done:?}");
    let text = fs::read_to_string(checkout.file(NAME)).unwrap();
    checkout.git(&["merge", "--abort"]).unwrap();
    text
}

/// What git itself writes, in each of its ways.
#[gpui::test]
fn as_git_writes_them(cx: &mut TestAppContext) {
    // Nearer to each other, git makes one of two.
    let with = |first: &str, last: &str| format!("one\n{first}3\n4\n5\n6\n7\n8\n{last}");
    let (base, ours) = (&with("two\n", "nine\n"), &with("TWO\n", ""));
    let theirs = &with("2\n", "nine!\n");
    for (ending, attributes) in
        [("\n", ""), ("\r\n", ""), ("\n", "*.txt conflict-marker-size=12\n")]
    {
        let ended = |text: &str| text.replace('\n', ending);
        let Some(checkout) = committed(&ended(base)) else { return };
        fs::write(checkout.file(".gitattributes"), attributes).unwrap();
        // Whatever the machine's git is set to.
        checkout.git(&["config", "core.autocrlf", "false"]).unwrap();
        fs::write(checkout.file(NAME), ended(base)).unwrap();
        commit_all(&checkout);
        checkout.git(&["checkout", "--quiet", "-b", "other"]).unwrap();
        fs::write(checkout.file(NAME), ended(theirs)).unwrap();
        commit(&checkout);
        checkout.git(&["checkout", "--quiet", "-"]).unwrap();
        fs::write(checkout.file(NAME), ended(ours)).unwrap();
        commit(&checkout);
        for style in ["merge", "diff3", "zdiff3"] {
            let text_is = merged(&checkout, style);
            fs::write(checkout.file(NAME), &text_is).unwrap();
            let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
            until("git was asked", cx, |cx| bar(&pane, cx).is_some());
            let words = "Conflict 1 of 2 · ours HEAD, theirs other";
            assert_eq!(bar(&pane, cx).as_deref(), Some(words), "{style}: {text_is}");
            let has_base = pane.read_with(cx, |pane, _| {
                pane.merging.conflicts[0].sides.as_ref().unwrap().base.is_some()
            });
            assert_eq!(has_base, style != "merge");
            dispatch("editor.acceptOurs", cx);
            dispatch("editor.acceptOurs", cx);
            assert_eq!((text(&pane, cx), bar(&pane, cx)), (ended(ours), None), "{style}");
        }
    }
}

/// Where the last commit has the same, there is nothing to commit.
fn commit_all(checkout: &Checkout) {
    checkout.git(&["add", "--all"]).unwrap();
    checkout.git(&["commit", "--quiet", "--allow-empty", "--message", "two"]).unwrap();
}

/// A text about conflicts, whose own marks are longer.
#[gpui::test]
fn a_file_that_shows_some(cx: &mut TestAppContext) {
    let Some(checkout) = committed(TWO) else { return };
    fs::write(checkout.file(".gitattributes"), "*.txt conflict-marker-size=12\n").unwrap();
    let (pane, cx) = checkout.open(NAME, checkout.options(), cx);
    until("it is read", cx, |cx| pane.read_with(cx, |pane, _| pane.merging.is_read()));
    assert_eq!(bar(&pane, cx), None);
    let own = TWO.replace("<<<<<<<", &"<".repeat(12)).replace(">>>>>>>", &">".repeat(12));
    let own = own.replace("=======", &"=".repeat(12)).replace("|||||||", &"|".repeat(12));
    pane.update_in(cx, |pane, window, cx| pane.put(&own, window, cx));
    cx.run_until_parked();
    assert!(bar(&pane, cx).unwrap().starts_with("Conflict 2 of 2 · "));
}

fn part() -> impl Strategy<Value = String> {
    prop_oneof![
        3 => Just("<<<<<<< a\n"), 1 => Just("||||||| b\n"), 3 => Just("=======\n"),
        3 => Just(">>>>>>> c\n"), 4 => Just("ş\n"), 1 => Just("\r\n"), 1 => Just("\n"),
        1 => Just("<"), 1 => Just("="), 1 => Just(" "),
        2 => Just("<<<<<<< a\nx\n=======\ny\n>>>>>>> c\n"),
    ]
    .prop_map(str::to_owned)
}

fn parts() -> impl Strategy<Value = String> {
    proptest::collection::vec(part(), 0..8).prop_map(|parts| parts.concat())
}

#[derive(Clone, Debug)]
enum Step {
    Put(Index, Index, String),
    Undo,
    Redo,
    Do(&'static str),
}

fn step() -> impl Strategy<Value = Step> {
    let does = [
        "editor.acceptOurs",
        "editor.acceptTheirs",
        "editor.acceptBoth",
        "editor.nextConflict",
        "editor.previousConflict",
        "editor.deleteLine",
        "editor.moveLineDown",
        "editor.joinLines",
    ];
    prop_oneof![
        4 => (any::<Index>(), any::<Index>(), parts()).prop_map(|(a, b, c)| Step::Put(a, b, c)),
        2 => Just(Step::Undo),
        1 => Just(Step::Redo),
        6 => proptest::sample::select(does.to_vec()).prop_map(Step::Do),
    ]
}

/// Only some edits have the text read again: what is known is what reading it
/// would give, all the same.
#[test]
fn what_is_known_is_what_is_there() {
    let steps = (parts(), proptest::collection::vec(step(), 1..12));
    proptest!(ProptestConfig::with_cases(24), |((text, steps) in steps)| {
        let mut app = TestAppContext::single();
        let (_files, pane, cx) = open(&text, &mut app);
        for step in steps {
            match &step {
                Step::Put(a, b, put) => {
                    let text = Rope::from_str(&self::text(&pane, cx));
                    let at = |index: &Index| {
                        overterm_text::position::clamp(&text, index.index(text.len() + 1))
                    };
                    let (a, b) = (at(a).min(at(b)), at(a).max(at(b)));
                    select(&pane, &[a..b.min(a + 40).max(a)], cx);
                    pane.update_in(cx, |pane, window, cx| pane.put(put, window, cx));
                }
                Step::Undo => cx.dispatch_action(gpui_base::input::Undo),
                Step::Redo => cx.dispatch_action(gpui_base::input::Redo),
                Step::Do(command) => dispatch(command, cx),
            }
            cx.run_until_parked();
            pane.read_with(cx, |pane, _| {
                let read = MergeConflict::all_in(pane.text(), MARK_SIZE, &Cancel::default());
                let mut read = read.unwrap();
                if pane.merging.conflicts.is_empty() {
                    read.retain(|one| one.sides != Err(overterm_text::Unclear::Alone));
                }
                assert_eq!(pane.merging.conflicts, read, "after {step:?} in {:?}", pane.text());
            });
        }
        // What the pane was waiting for ends when it is next looked at.
        drop(pane);
        app.quit();
        app.run_until_parked();
    });
}
