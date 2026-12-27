//! Lines folded away, without Vim's keys.

use gpui::{Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, px};
use gpui_base::input::{GutterColumn, InputHitArea};
use overterm_syntax::Language;

use super::{of_text, select, shown};
use crate::{Command, EditorPane, Options, VimMemory};

const TEXT: &str = "\
fn a() {
    if b {
        c
        d
    }
}

fn e() {
    f
}
";

/// The first of a command's keys as this system says them.
fn key(id: &str) -> &'static str {
    let keys = Command::named(id).unwrap().keys();
    // The one with the sign it gives, on Linux.
    let is_said = |key: &&&str| !cfg!(target_os = "linux") || !key.contains("shift-");
    keys.iter().find(is_said).unwrap()
}

fn press(id: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(key(id));
}

fn dispatch(id: &str, cx: &mut VisualTestContext) {
    let action = Command::named(id).unwrap().action();
    cx.update(|window, cx| window.dispatch_action(action, cx));
    cx.run_until_parked();
}

pub(super) fn hidden(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Vec<usize> {
    pane.read_with(cx, |pane, cx| {
        let map = pane.view.read(cx).display_map();
        let lines = pane.text().to_string().split('\n').count();
        (0..lines).filter(|line| map.is_buffer_line_hidden(*line)).collect()
    })
}

/// The lines with an arrow.
fn arrows(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Vec<usize> {
    pane.read_with(cx, |pane, cx| {
        pane.view.read(cx).fold_candidates().iter().map(|one| one.start_line).collect()
    })
}

fn said(pane: &Entity<EditorPane>, cx: &mut VisualTestContext) -> Option<String> {
    pane.read_with(cx, |pane, _| pane.said.as_ref().map(ToString::to_string))
}

fn go(pane: &Entity<EditorPane>, before: &str, cx: &mut VisualTestContext) {
    let at = pane.read_with(cx, |pane, _| pane.text().to_string().find(before).unwrap());
    select(pane, &[at..at], cx);
}

/// In the middle of a line's arrow, or where it would be.
fn arrow_at(pane: &Entity<EditorPane>, line: usize, cx: &mut VisualTestContext) -> Point<Pixels> {
    beside(pane, line, GutterColumn::FoldIcons, cx)
}

/// In the middle of what a line has in a column beside the text.
pub(super) fn beside(
    pane: &Entity<EditorPane>,
    line: usize,
    of: GutterColumn,
    cx: &mut VisualTestContext,
) -> Point<Pixels> {
    pane.read_with(cx, |pane, cx| {
        let view = pane.view.read(cx);
        let row = view.row_bounds(line).unwrap();
        let at = |x: usize| point(row.left() + px(x as f32), row.center().y);
        let is_there = |at: &Point<Pixels>| {
            let area = view.hit_test(*at).map(|hit| hit.area);
            matches!(area, Some(InputHitArea::Gutter { column, .. }) if column == Some(of))
        };
        let places: Vec<_> = (0..200).map(at).filter(is_there).collect();
        places[places.len() / 2]
    })
}

#[gpui::test]
fn by_their_keys(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, Options::default(), cx);
    go(&pane, "d\n", cx);
    // The nearest there is around the caret, which goes to where the line
    // that stays ends.
    press("editor.fold", cx);
    assert_eq!(hidden(&pane, cx), [2, 3]);
    assert_eq!(shown(&pane, cx), TEXT.replace("if b {", "if b {|"));
    press("editor.fold", cx);
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4]);
    assert_eq!(shown(&pane, cx), TEXT.replace("a() {", "a() {|"));
    press("editor.fold", cx);
    assert_eq!(said(&pane, cx).as_deref(), Some("No fold here"));
    // The one in it is as it was.
    press("editor.unfold", cx);
    assert_eq!((hidden(&pane, cx), said(&pane, cx)), (vec![2, 3], None));
    // There is nothing to open where it is now.
    press("editor.unfold", cx);
    assert_eq!((hidden(&pane, cx), said(&pane, cx)), (vec![2, 3], None));
    cx.simulate_keystrokes("down");
    // The next one down is over it.
    cx.simulate_keystrokes("down");
    assert_eq!(shown(&pane, cx), TEXT.replacen("    }", "    }|", 1));
    // What is typed goes where the caret is.
    cx.simulate_input("x");
    assert_eq!(hidden(&pane, cx), [2, 3]);
    assert_eq!(shown(&pane, cx), TEXT.replacen("    }", "    }x|", 1));
}

#[gpui::test]
fn all_and_to_a_level(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, Options::default(), cx);
    let by = |id: &str, cx: &mut VisualTestContext| match cfg!(target_os = "macos") {
        true => dispatch(id, cx),
        false => press(id, cx),
    };
    go(&pane, "f\n", cx);
    by("editor.foldAll", cx);
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 8]);
    assert_eq!(shown(&pane, cx), TEXT.replace("e() {", "e() {|"));
    by("editor.unfoldAll", cx);
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
    // What the caret is in stays open, and what is folded stays so.
    by("editor.foldLevel2", cx);
    assert_eq!(hidden(&pane, cx), [2, 3]);
    by("editor.foldLevel1", cx);
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4]);
    by("editor.foldLevel3", cx);
    assert_eq!(said(&pane, cx).as_deref(), Some("Nothing to fold here"));
    by("editor.unfoldAll", cx);
    go(&pane, "d\n", cx);
    by("editor.foldLevel1", cx);
    assert_eq!(hidden(&pane, cx), [8]);
    by("editor.toggleFold", cx);
    assert_eq!(hidden(&pane, cx), [2, 3, 8]);
    by("editor.toggleFold", cx);
    assert_eq!(hidden(&pane, cx), [8]);
}

#[gpui::test]
fn many_carets(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, Options::default(), cx);
    let at = |word: &str| TEXT.find(word).unwrap();
    // Two of them in one block are one.
    select(&pane, &[at("c\n")..at("c\n"), at("d\n")..at("d\n"), at("f\n")..at("f\n")], cx);
    press("editor.fold", cx);
    assert_eq!(hidden(&pane, cx), [2, 3, 8]);
    assert_eq!(shown(&pane, cx), TEXT.replace("if b {", "if b {|").replace("e() {", "e() {|"));
    press("editor.unfold", cx);
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
    // One that begins before a fold and ends behind it has it in it.
    select(&pane, &[0..at("fn e")], cx);
    dispatch("editor.foldLevel2", cx);
    select(&pane, &[at("if")..at("fn e")], cx);
    dispatch("editor.foldAll", cx);
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 8]);
    assert_eq!(shown(&pane, cx), TEXT.replace("a() {", "a() {|"));
    cx.dispatch_action(gpui_base::input::SelectAll);
    cx.run_until_parked();
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 8]);
    assert_eq!(shown(&pane, cx), format!("«{TEXT}»"));
}

/// The view opens what is typed at; the pane shuts it again.
#[gpui::test]
fn typing_leaves_them_folded(cx: &mut TestAppContext) {
    let undo = if cfg!(target_os = "macos") { "cmd-z" } else { "ctrl-z" };
    let (pane, cx) = of_text(TEXT, Options::default(), cx);
    go(&pane, "c\n", cx);
    press("editor.fold", cx);
    cx.simulate_input(" x");
    cx.simulate_keystrokes("backspace");
    assert_eq!(hidden(&pane, cx), [2, 3]);
    assert_eq!(shown(&pane, cx), TEXT.replace("if b {", "if b { |"));
    // A line over it, and gone again.
    select(&pane, &[0..0], cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(hidden(&pane, cx), [3, 4]);
    cx.simulate_keystrokes("backspace");
    assert_eq!(hidden(&pane, cx), [2, 3]);
    // At the beginning of its own first line, and joined with the one before.
    go(&pane, "    if b", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(hidden(&pane, cx), [3, 4]);
    cx.simulate_keystrokes("backspace backspace");
    assert_eq!(shown(&pane, cx), TEXT.replace("{\n    if b {", "{|if b { "));
    assert_eq!(hidden(&pane, cx), [1, 2]);
    // Its first line broken in two, it is open.
    cx.simulate_keystrokes(undo);
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
    cx.simulate_keystrokes(undo);
    assert_eq!(shown(&pane, cx).replace('|', ""), TEXT.replace("if b {", "if b { "));
    go(&pane, "c\n", cx);
    press("editor.fold", cx);
    // Behind it nothing moves it.
    go(&pane, "f\n", cx);
    cx.simulate_input("g");
    cx.simulate_keystrokes("enter");
    assert_eq!(hidden(&pane, cx), [2, 3]);
    // Its first line broken: what comes is in it, and is to be seen.
    go(&pane, "c\n", cx);
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
    press("editor.fold", cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
}

/// All in it as it was: a text from elsewhere, or a change in many places.
#[gpui::test]
fn those_that_nothing_was_done_to_stay(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, Options::default(), cx);
    dispatch("editor.foldAll", cx);
    let set = |text: String, cx: &mut VisualTestContext| {
        pane.update_in(cx, |pane, window, cx| pane.set_text(text, window, cx));
        cx.run_until_parked();
    };
    set(format!("use x;\n{TEXT}"), cx);
    assert_eq!(hidden(&pane, cx), [2, 3, 4, 5, 9]);
    set(format!("use x;\n{}", TEXT.replace('d', "e")), cx);
    assert_eq!(hidden(&pane, cx), [9]);
    set("one\n".into(), cx);
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
}

#[gpui::test]
fn who_goes_into_one_opens_it(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, Options::default(), cx);
    let fold_all = |cx: &mut VisualTestContext| {
        dispatch("editor.foldAll", cx);
        assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 8]);
    };
    fold_all(cx);
    go(&pane, "d\n", cx);
    assert_eq!(hidden(&pane, cx), [8]);
    // The arrow keys go over it.
    fold_all(cx);
    go(&pane, "}\n\nfn e", cx);
    cx.simulate_keystrokes("left");
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 8]);
    assert_eq!(shown(&pane, cx), TEXT.replace("a() {", "a() {|"));
    // To a match, and with a whole line selected none is opened.
    fold_all(cx);
    press("edit.find", cx);
    cx.simulate_input("c");
    super::finding::settle(cx);
    assert_eq!(hidden(&pane, cx), [8]);
    cx.simulate_keystrokes("escape");
    fold_all(cx);
    let line = TEXT.find("    if").unwrap();
    select(&pane, &[0..line], cx);
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 8]);
}

#[gpui::test]
fn arrows_are_there_for_the_pointer(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, Options::default(), cx);
    go(&pane, "d\n", cx);
    assert_eq!(arrows(&pane, cx), [0usize; 0]);
    let over = arrow_at(&pane, 1, cx);
    cx.simulate_mouse_move(over, None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(arrows(&pane, cx), [0, 1, 7]);
    // The text has the caret still, but it can't stay in there.
    cx.simulate_click(over, Modifiers::none());
    cx.run_until_parked();
    assert_eq!((hidden(&pane, cx), arrows(&pane, cx)), (vec![2, 3], vec![0, 1, 7]));
    assert_eq!(shown(&pane, cx), TEXT.replace("if b {", "if b {|"));
    // Someone who types has no pointer, until it is moved.
    cx.simulate_input("x");
    cx.run_until_parked();
    assert_eq!((hidden(&pane, cx), arrows(&pane, cx)), (vec![2, 3], vec![1]));
    cx.simulate_mouse_move(over, None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!((hidden(&pane, cx), arrows(&pane, cx)), (vec![2, 3], vec![0, 1, 7]));
    // Over the text only what is folded has one.
    cx.simulate_mouse_move(over + point(px(60.), px(0.)), None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(arrows(&pane, cx), [1]);
    cx.simulate_click(over, Modifiers::none());
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
    // A press beside a line that has none does what it did.
    let last = arrow_at(&pane, 8, cx);
    cx.simulate_click(last, Modifiers::none());
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
    // The window is left.
    cx.simulate_mouse_move(over, None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(arrows(&pane, cx), [0, 1, 7]);
    cx.simulate_event(gpui::MouseExitEvent {
        position: point(px(-5.), px(-5.)),
        pressed_button: None,
        modifiers: Modifiers::none(),
    });
    cx.run_until_parked();
    assert_eq!(arrows(&pane, cx), [0usize; 0]);
}

/// What a language's signs mark is folded too: comments to their first line, and
/// a region with its end.
#[gpui::test]
fn comments_and_regions(cx: &mut TestAppContext) {
    const TEXT: &str = "\
//#region Greetings
// Says hello,
// and to whom.
fn hello() {
    a
}
//#endregion

b
";
    let options = Options { language: Language::named("rust"), ..Options::default() };
    let (pane, cx) = of_text(TEXT, options, cx);
    let over = arrow_at(&pane, 0, cx);
    cx.simulate_mouse_move(over, None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!(arrows(&pane, cx), [0, 1, 3]);
    // The nearest first, from within a comment.
    go(&pane, "whom", cx);
    press("editor.fold", cx);
    assert_eq!(hidden(&pane, cx), [2]);
    assert_eq!(shown(&pane, cx), TEXT.replace("hello,", "hello,|"));
    press("editor.fold", cx);
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 5, 6]);
    assert_eq!(shown(&pane, cx), TEXT.replace("Greetings", "Greetings|"));
    press("editor.unfold", cx);
    assert_eq!(hidden(&pane, cx), [2]);
    // What is written in the first line leaves it.
    go(&pane, "Greetings", cx);
    press("editor.fold", cx);
    cx.simulate_input("All ");
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 5, 6]);
    dispatch("editor.unfoldAll", cx);
    cx.simulate_click(over, Modifiers::none());
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 5, 6]);
    dispatch("editor.unfoldAll", cx);
    dispatch("editor.foldLevel2", cx);
    assert_eq!(hidden(&pane, cx), [2, 4]);
    // As text of no language only what is deeper is, and what C# writes.
    dispatch("editor.unfoldAll", cx);
    pane.update(cx, |pane, cx| pane.set_language(None, cx));
    dispatch("editor.foldAll", cx);
    assert_eq!(hidden(&pane, cx), [4]);
}

/// What stands behind the first line for those that aren't seen.
#[gpui::test]
fn a_press_on_the_dots_opens_it(cx: &mut TestAppContext) {
    let (pane, cx) = of_text(TEXT, Options::default(), cx);
    dispatch("editor.foldAll", cx);
    go(&pane, "e()", cx);
    let end = TEXT.find('\n').unwrap();
    let after = pane.read_with(cx, |pane, cx| pane.line_at(end, cx)).unwrap();
    cx.simulate_click(after.origin + point(px(14.), after.size.height / 2.), Modifiers::none());
    assert_eq!(hidden(&pane, cx), [2, 3, 8]);
    assert_eq!(shown(&pane, cx), TEXT.replace("a() {", "a() {|"));
}

/// Vim's keys and the others are about the same folds, and turning Vim's off
/// leaves them.
#[gpui::test]
fn they_are_vims_too(cx: &mut TestAppContext) {
    let vim = || Some(VimMemory::default());
    let (pane, cx) = of_text(TEXT, Options { vim: vim(), ..Options::default() }, cx);
    go(&pane, "d\n", cx);
    cx.simulate_input("zc");
    assert_eq!(hidden(&pane, cx), [2, 3]);
    let set = |memory, cx: &mut VisualTestContext| {
        pane.update_in(cx, |pane, window, cx| pane.set_vim(memory, window, cx));
        cx.run_until_parked();
    };
    set(None, cx);
    assert_eq!(hidden(&pane, cx), [2, 3]);
    press("editor.unfold", cx);
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
    dispatch("editor.foldAll", cx);
    set(vim(), cx);
    assert_eq!(hidden(&pane, cx), [1, 2, 3, 4, 8]);
    cx.simulate_input("zR");
    assert_eq!(hidden(&pane, cx), [0usize; 0]);
}

#[gpui::test]
fn a_text_too_long_to_fold_all_of(cx: &mut TestAppContext) {
    let text = "a {\n  b\n}\n".repeat(crate::folding::FAR / 3 + 1);
    let (pane, cx) = of_text(&text, Options::default(), cx);
    dispatch("editor.foldAll", cx);
    let long = "This text is too long to fold all of it";
    assert_eq!(said(&pane, cx).as_deref(), Some(long));
    // One is as good as in any other.
    press("editor.fold", cx);
    let folded =
        pane.read_with(cx, |pane, cx| pane.view.read(cx).display_map().is_buffer_line_hidden(1));
    assert!(folded);
}

/// A field of one line has nothing to fold, and shows no arrows.
#[gpui::test]
fn not_in_a_line(cx: &mut TestAppContext) {
    let options = Options { shape: crate::Shape::Line, ..Options::default() };
    let (pane, cx) = of_text("a", options, cx);
    press("editor.fold", cx);
    cx.simulate_mouse_move(point(px(1.), px(5.)), None, Modifiers::none());
    assert_eq!((said(&pane, cx), arrows(&pane, cx)), (None, vec![]));
}

#[gpui::test]
fn the_menu_has_a_list_of_them(cx: &mut TestAppContext) {
    let options = Options { language: Language::named("rust"), ..Options::default() };
    let (pane, cx) = of_text(TEXT, options, cx);
    go(&pane, "d\n", cx);
    // The list, and the one beside it.
    let lists = |cx: &mut VisualTestContext| {
        let rows = pane.read_with(cx, |pane, _| pane.menu_rows())?;
        let title = |row: &String| row.split('|').next().unwrap().trim_matches('(').to_owned();
        let mut lists = rows.split(|row| row == "-").map(|rows| rows.iter().map(title).collect());
        let main: Vec<String> = lists.next().unwrap();
        Some((main, lists.next().unwrap_or_default()))
    };
    let chosen = |cx: &mut VisualTestContext| {
        let (main, beside) = lists(cx).unwrap();
        let one = |all: Vec<String>| all.into_iter().find(|row| row.starts_with('>'));
        (one(main), one(beside))
    };
    let some = |title: &str| Some(format!(">{title}"));
    cx.simulate_keystrokes("shift-f10");
    cx.simulate_keystrokes("f");
    assert_eq!(chosen(cx), (some("Folding"), None));
    cx.simulate_keystrokes("right");
    assert_eq!(chosen(cx), (some("Folding"), some("Fold")));
    // Nothing is folded, so nothing can be opened.
    cx.simulate_keystrokes("down");
    assert_eq!(chosen(cx).1, some("Fold All"));
    cx.simulate_keystrokes("up up");
    assert_eq!(chosen(cx).1, some("Fold Level 3"));
    // Back, and out.
    cx.simulate_keystrokes("left");
    assert_eq!((chosen(cx), lists(cx).unwrap().1.len()), ((some("Folding"), None), 0));
    cx.simulate_keystrokes("enter escape");
    assert_eq!(chosen(cx), (some("Folding"), None));
    cx.simulate_keystrokes("right enter");
    assert_eq!(lists(cx), None);
    assert_eq!(hidden(&pane, cx), [2, 3]);
    // The text has the keyboard again.
    cx.simulate_input("x");
    assert_eq!(shown(&pane, cx), TEXT.replace("if b {", "if b {x|"));

    // The same by the pointer.
    let at = pane.read_with(cx, |pane, cx| pane.line_at(0, cx)).unwrap().center();
    cx.simulate_mouse_down(at, gpui::MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, gpui::MouseButton::Right, Modifiers::none());
    let places = |cx: &mut VisualTestContext| pane.read_with(cx, |pane, _| pane.menu_places());
    let opener = places(cx)[0].unwrap();
    cx.simulate_mouse_move(opener.center(), None, Modifiers::none());
    cx.run_until_parked();
    assert_eq!((chosen(cx), lists(cx).unwrap().1.len()), ((some("Folding"), None), 7));
    let beside = places(cx)[1].unwrap();
    assert!(beside.left() >= opener.right() - px(1.), "{opener:?} {beside:?}");
    // On the way there over the row under it: it stays for a while.
    let under = opener.center() + point(px(0.), px(34.));
    cx.simulate_mouse_move(under, None, Modifiers::none());
    assert_eq!(lists(cx).unwrap().1.len(), 7);
    let row = |index: f32| beside.origin + point(px(30.), px(5. + 24. * (index + 0.5)));
    cx.simulate_mouse_move(row(3.), None, Modifiers::none());
    assert_eq!(chosen(cx), (some("Folding"), some("Unfold All")));
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(chosen(cx), (some("Folding"), some("Unfold All")));
    // But not when that is where it was going.
    cx.simulate_mouse_move(under, None, Modifiers::none());
    cx.executor().advance_clock(std::time::Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(lists(cx).unwrap().1.len(), 0);
    cx.simulate_mouse_move(opener.center(), None, Modifiers::none());
    cx.run_until_parked();
    cx.simulate_click(row(3.), Modifiers::none());
    assert_eq!((lists(cx), hidden(&pane, cx)), (None, vec![]));
}
