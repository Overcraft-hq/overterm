//! A pane read, selected and copied with the keyboard.

use std::cell::RefCell;
use std::rc::Rc;

use super::*;
use crate::mark_secret_copies;

/// Into the mode, or out of it.
fn toggle(pane: &Pane, cx: &mut VisualTestContext) {
    cx.update(|window, cx| pane.update(cx, |pane, cx| pane.toggle_copy_mode(window, cx)));
    cx.run_until_parked();
}

fn press(keys: &str, cx: &mut VisualTestContext) {
    cx.simulate_keystrokes(keys);
    cx.run_until_parked();
}

fn is_on(pane: &Pane, cx: &mut VisualTestContext) -> bool {
    pane.update(cx, |pane, _| pane.is_in_copy_mode())
}

fn says(pane: &Pane, cx: &mut VisualTestContext) -> String {
    pane.update(cx, |pane, _| pane.copy_mode_says()).unwrap()
}

/// The row that the cursor is drawn on, as it is read, and the cells it covers.
fn cursor(pane: &Pane, cx: &mut VisualTestContext) -> (String, Range<u16>) {
    pane.update(cx, |pane, _| {
        let reading = pane.reading(&pane.frame).expect("a cursor in view");
        let row = &pane.frame.rows[usize::from(reading.row)];
        let text: String = row.content.cells.iter().map(|it| it.char).collect();
        (text.trim_end().to_owned(), reading.cols)
    })
}

/// The first line in view.
fn first(pane: &Pane, cx: &mut VisualTestContext) -> String {
    pane.update(cx, |pane, _| {
        let row = &pane.frame.rows[0].content;
        row.cells.iter().map(|it| it.char).collect::<String>().trim_end().to_owned()
    })
}

/// Waits for a search that takes longer than the interface waits for it.
fn searched(pane: &Pane, cx: &mut VisualTestContext) {
    until(pane, cx, |pane| !pane.copy_mode_says().unwrap().contains("Searching"));
}

fn clipboard(pane: &Pane, cx: &mut VisualTestContext) -> Option<String> {
    pane.update(cx, |pane, cx| pane.clipboards.read(Clipboard::Standard, cx))
}

fn lines(range: Range<u32>) -> String {
    range.map(|it| format!("line {it}\r\n")).collect()
}

#[gpui::test]
fn copy_mode_begins_at_the_prompt_and_says_what_its_keys_are(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "one\r\n$ typed", cx);
    toggle(&pane, cx);
    assert!(is_on(&pane, cx));
    assert!(cx.debug_bounds("copy mode").is_some(), "its line over the pane");
    assert!(says(&pane, cx).contains("v select · V lines"), "{}", says(&pane, cx));
    // The program's own cursor is after the last letter: nothing is written there.
    assert_eq!(cursor(&pane, cx), ("$ typed".into(), 6..7));
    press("0", cx);
    assert_eq!(cursor(&pane, cx).1, 0..1);
    toggle(&pane, cx);
    assert!(!is_on(&pane, cx));
    assert!(cx.debug_bounds("copy mode").is_none());
}

#[gpui::test]
fn no_key_in_copy_mode_reaches_the_program(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    // So that every key would say something, its release too, and the mouse.
    feed(&pane, "\x1b[>11u\x1b[?1003h\x1b[?1006hsome words", cx);
    put_on_clipboard(&pane, "pasted", cx);
    written(&pane, cx);
    toggle(&pane, cx);
    press("h x tab backspace f5 ctrl-v ctrl-z 3 z left shift-up", cx);
    cx.dispatch_action(edit::Paste);
    assert!(says(&pane, cx).contains("Nothing pasted"), "{}", says(&pane, cx));
    cx.dispatch_action(edit::SelectAll);
    assert_eq!(selected(&pane, cx), None);
    drag(&pane, (1, 0), (3, 0), cx);
    wheel(&pane, ScrollDelta::Lines(point(0., 2.)), cx);
    for key in ["h", "escape"] {
        let keystroke = gpui::Keystroke::parse(key).unwrap();
        if key == "escape" {
            press(key, cx);
        }
        cx.simulate_event(gpui::KeyUpEvent { keystroke });
    }
    assert!(!is_on(&pane, cx));
    assert_eq!(written(&pane, cx), "", "not even the release of the key that left it");
    assert_eq!(clipboard(&pane, cx).as_deref(), Some("pasted"), "and nothing was copied");
    press("x", cx);
    assert_ne!(written(&pane, cx), "");
}

#[gpui::test]
fn what_copy_mode_selects_is_copied_and_it_is_left(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &lines(0..100), cx);
    feed(&pane, "$ ", cx);
    let before = first(&pane, cx);
    toggle(&pane, cx);
    press("y", cx);
    assert!(says(&pane, cx).contains("Nothing selected"));
    press("g g v e", cx);
    assert_eq!((first(&pane, cx), selected(&pane, cx)), ("line 0".into(), Some("line".into())));
    press("v shift-v j", cx);
    assert_eq!(selected(&pane, cx).as_deref(), Some("line 0\nline 1"));
    assert!(says(&pane, cx).contains("2 lines"));
    press("y", cx);
    assert!(!is_on(&pane, cx));
    assert_eq!(clipboard(&pane, cx).as_deref(), Some("line 0\nline 1"));
    assert_eq!((first(&pane, cx), selected(&pane, cx)), (before, None), "the view is back");
}

#[gpui::test]
fn copy_mode_holds_the_view_while_the_program_goes_on(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &lines(0..100), cx);
    toggle(&pane, cx);
    press("1 0 k v k", cx);
    let was = (first(&pane, cx), cursor(&pane, cx), selected(&pane, cx));
    feed(&pane, &lines(100..300), cx);
    assert_eq!((first(&pane, cx), cursor(&pane, cx), selected(&pane, cx)), was);
    press("escape", cx);
    // It followed the newest output before, and does again.
    assert!(pane.update(cx, |pane, _| pane.frame.scroll.is_at_bottom()));
    // Where it had been scrolled up it goes back to that.
    pane.update(cx, |pane, cx| pane.go(Scroll::To(40), cx));
    toggle(&pane, cx);
    press("g g", cx);
    feed(&pane, &lines(300..320), cx);
    press("escape", cx);
    assert_eq!(first(&pane, cx), "line 40");
}

#[gpui::test]
fn copy_mode_says_when_its_lines_are_gone(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &lines(0..100), cx);
    toggle(&pane, cx);
    press("g g v j", cx);
    feed(&pane, "\x1b[3J\x1b[H\x1b[2Jnew", cx);
    assert!(says(&pane, cx).contains("are gone from the pane"), "{}", says(&pane, cx));
    assert_eq!((cursor(&pane, cx).0, selected(&pane, cx)), ("new".into(), None));
    // A program that fills the screen is another one.
    press("v", cx);
    feed(&pane, "\x1b[?1049h\x1b[Hother", cx);
    assert_eq!((cursor(&pane, cx).0, selected(&pane, cx)), ("other".into(), None));
    press("q", cx);
    assert!(!is_on(&pane, cx));
}

#[gpui::test]
fn copy_mode_keeps_its_place_in_another_width(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, &format!("{}needle", "a ".repeat(40)), cx);
    toggle(&pane, cx);
    press("b v e", cx);
    assert_eq!(selected(&pane, cx).as_deref(), Some("needle"));
    cx.simulate_resize(gpui::size(px(300.), px(400.)));
    cx.run_until_parked();
    assert_eq!(selected(&pane, cx).as_deref(), Some("needle"));
    press("y", cx);
    assert_eq!(clipboard(&pane, cx).as_deref(), Some("needle"));
}

#[gpui::test]
fn copy_mode_takes_a_wrapped_line_as_one(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let cols = pane.update(cx, |pane, _| usize::from(pane.size.cols));
    let long: String = ('a'..='z').cycle().take(cols * 2 + 5).collect();
    feed(&pane, &format!("before\r\n{long}\r\n$ "), cx);
    toggle(&pane, cx);
    press("2 k shift-v y", cx);
    assert_eq!(clipboard(&pane, cx), Some(long));
}

#[gpui::test]
fn copy_mode_takes_a_wide_character_whole(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "日本 word", cx);
    toggle(&pane, cx);
    press("0", cx);
    assert_eq!(cursor(&pane, cx).1, 0..2);
    press("w", cx);
    assert_eq!(cursor(&pane, cx).1, 5..6, "where it is drawn");
    press("0 v l y", cx);
    assert_eq!(clipboard(&pane, cx).as_deref(), Some("日本"));
}

#[gpui::test]
fn copy_mode_finds_a_text_above(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "a Needle\r\nneedle two\r\n", cx);
    feed(&pane, &lines(0..100), cx);
    written(&pane, cx);
    toggle(&pane, cx);
    press("? n e x backspace e d l e", cx);
    assert!(says(&pane, cx).starts_with("?needle▏"), "{}", says(&pane, cx));
    press("enter", cx);
    searched(&pane, cx);
    assert_eq!(cursor(&pane, cx), ("needle two".into(), 0..1));
    assert!(pane.update(cx, |pane, _| !pane.copy_mode.as_ref().unwrap().marks.is_empty()));
    press("n", cx);
    searched(&pane, cx);
    assert_eq!(cursor(&pane, cx), ("a Needle".into(), 2..3));
    press("n", cx);
    searched(&pane, cx);
    assert!(says(&pane, cx).contains("Went on from the bottom"), "{}", says(&pane, cx));
    // A capital asks for its case: of the two there is one.
    press("/ shift-n e e d l e enter", cx);
    searched(&pane, cx);
    assert_eq!(cursor(&pane, cx), ("a Needle".into(), 2..3));
    press("n", cx);
    searched(&pane, cx);
    assert!(says(&pane, cx).contains("No other match"), "{}", says(&pane, cx));
    press("/ z z z enter", cx);
    searched(&pane, cx);
    assert!(says(&pane, cx).contains("No match for “zzz”"), "{}", says(&pane, cx));
    // Given up, it isn't left.
    press("/ q escape", cx);
    assert!(is_on(&pane, cx));
    assert_eq!(cursor(&pane, cx).0, "a Needle");
    press("escape", cx);
    assert!(pane.update(cx, |pane, _| pane.marks(&pane.frame).is_empty()));
    assert_eq!(written(&pane, cx), "");
}

/// What the input method makes is text only where a text is typed.
#[gpui::test]
fn copy_mode_takes_an_accents_key_as_its_own(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "  words", cx);
    written(&pane, cx);
    toggle(&pane, cx);
    let compose = |text: &str, cx: &mut VisualTestContext| {
        cx.update(|window, cx| pane.update(cx, |pane, cx| pane.composed(text, window, cx)));
        cx.run_until_parked();
    };
    compose("^", cx);
    assert_eq!(cursor(&pane, cx).1, 2..3);
    compose("日本", cx);
    press("/", cx);
    compose("日本", cx);
    assert!(says(&pane, cx).starts_with("/日本▏"));
    assert_eq!(written(&pane, cx), "");
}

#[gpui::test]
fn the_pointer_selects_in_copy_mode_too(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "first words\r\nsecond words", cx);
    toggle(&pane, cx);
    drag(&pane, (6, 0), (2, 1), cx);
    assert_eq!(selected(&pane, cx).as_deref(), Some("words\nsec"));
    press("h", cx);
    assert_eq!(selected(&pane, cx).as_deref(), Some("words\nse"), "and the keys go on from it");
    let at = cell(&pane, 8, 1, cx);
    cx.simulate_click(at, gpui::Modifiers::none());
    assert_eq!((selected(&pane, cx), cursor(&pane, cx).1), (None, 8..9));
    let event = |click_count| MouseDownEvent { position: at, click_count, ..Default::default() };
    cx.simulate_event(MouseDownEvent { button: gpui::MouseButton::Left, ..event(2) });
    assert_eq!(selected(&pane, cx).as_deref(), Some("words"));
}

/// Nothing is typed into a pane that is read, unless it is meant to be: then it is left.
#[gpui::test]
fn what_types_into_a_pane_in_copy_mode(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    feed(&pane, "\x1b]133;A\x07$ \x1b]133;B\x07", cx);
    written(&pane, cx);
    assert!(pane.update(cx, |pane, _| pane.is_free()));
    toggle(&pane, cx);
    assert!(!pane.update(cx, |pane, _| pane.is_free()), "what types by itself waits");
    pane.update(cx, |pane, cx| pane.type_text("dropped", cx));
    assert!(!is_on(&pane, cx));
    assert_eq!(written(&pane, cx), "dropped");
}

#[gpui::test]
fn a_secret_panes_copy_is_marked_from_copy_mode(cx: &mut TestAppContext) {
    let (pane, cx) = open(cx);
    let owner = pane.entity_id();
    let marked = Rc::new(RefCell::new(Vec::new()));
    let kept = marked.clone();
    cx.update(|_, cx| {
        let marks = Rc::new(move |of, text: &str, _: &App| {
            kept.borrow_mut().push(text.to_owned());
            of == owner
        });
        mark_secret_copies(marks, cx);
        pane.update(cx, |pane, _| pane.clipboards = Clipboards::new(false).of(owner));
    });
    feed(&pane, "value", cx);
    toggle(&pane, cx);
    press("shift-v y", cx);
    assert_eq!(*marked.borrow(), ["value"]);
    assert!(cx.read_from_clipboard().is_none(), "the pane wrote nothing itself");
}
