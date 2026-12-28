//! Undo as a person expects it, and what counts as saved.

#![allow(clippy::single_range_in_vec_init, reason = "one selection is a list of one range")]

use overterm_text::position::Point;
use overterm_text::{Buffer, Change, Edit, Kind, Rope, Selection};

fn put(buffer: &mut Buffer, range: Selection, text: &str, kind: Kind) {
    let edit = Edit::carrying(vec![Change::new(range.clone(), text)], &[range.end..range.end]);
    let before = if kind == Kind::Deleting { range.end..range.end } else { range };
    buffer.edit(edit, kind, &[before]).expect("of this text");
}

fn type_at_end(buffer: &mut Buffer, text: &str) {
    for char in text.chars() {
        let end = buffer.text().len();
        put(buffer, end..end, &char.to_string(), Kind::Typing);
    }
}

#[test]
fn a_run_of_typing_is_one_step() {
    let mut buffer = Buffer::new("a ");
    type_at_end(&mut buffer, "şey 😀");
    put(&mut buffer, 0..1, "b", Kind::Typing);
    assert_eq!(buffer.text().to_string(), "b şey 😀");
    // Elsewhere: a step of its own.
    assert_eq!(buffer.undo().unwrap().selections, [0..1]);
    assert_eq!(*buffer.text(), "a şey 😀");
    assert_eq!(buffer.undo().unwrap().selections, [2..2]);
    assert_eq!(*buffer.text(), "a ");
    assert!(buffer.undo().is_none());
    buffer.redo().unwrap();
    assert_eq!(*buffer.text(), "a şey 😀");
}

#[test]
fn backspace_goes_on_and_is_not_typing() {
    let mut buffer = Buffer::default();
    type_at_end(&mut buffer, "abcd");
    for _ in 0..3 {
        let end = buffer.text().len();
        put(&mut buffer, end - 1..end, "", Kind::Deleting);
    }
    assert_eq!(*buffer.text(), "a");
    buffer.undo();
    assert_eq!(*buffer.text(), "abcd");
    buffer.undo();
    assert_eq!(*buffer.text(), "");
}

#[test]
fn what_an_input_method_composes_is_one_step() {
    // Each time the whole of it is replaced, as it is being composed.
    let mut buffer = Buffer::new("x");
    let mut at = 1..1;
    for text in ["k", "か", "かn", "かん", "漢"] {
        let edit = Edit {
            changes: vec![Change::new(at.clone(), text)],
            selections: vec![1 + text.len()..1 + text.len()],
        };
        buffer.edit(edit, Kind::Typing, &[at.end..at.end]).unwrap();
        at = 1..1 + text.len();
    }
    assert_eq!(*buffer.text(), "x漢");
    buffer.undo();
    assert_eq!(*buffer.text(), "x");
    assert!(!buffer.can_undo());
}

#[test]
fn what_an_input_method_gives_up_was_never_there() {
    let mut buffer = Buffer::new("x");
    let mut at = 1..1;
    for text in ["k", "か", ""] {
        let end = 1 + text.len();
        let edit =
            Edit { changes: vec![Change::new(at.clone(), text)], selections: vec![end..end] };
        buffer.edit(edit, Kind::Typing, &[at.end..at.end]).unwrap();
        at = 1..end;
    }
    assert!(!buffer.is_edited() && !buffer.can_undo());
    type_at_end(&mut buffer, "y");
    buffer.undo();
    assert_eq!(*buffer.text(), "x");
}

#[test]
fn several_carets_type_and_go_back_together() {
    let mut buffer = Buffer::new("a\nb\n");
    let mut carets = vec![1..1, 3..3];
    for text in ["x", "y"] {
        let changes = carets.iter().map(|at| Change::new(at.clone(), text)).collect();
        let edit = Edit::carrying(changes, &carets);
        carets = buffer.edit(edit, Kind::Typing, &carets).unwrap().selections;
    }
    assert_eq!(*buffer.text(), "axy\nbxy\n");
    assert_eq!(buffer.undo().unwrap().selections, [1..1, 3..3]);
    assert_eq!(*buffer.text(), "a\nb\n");
}

#[test]
fn undone_to_what_was_saved_it_is_saved() {
    let mut buffer = Buffer::new("a");
    assert!(!buffer.is_edited());
    type_at_end(&mut buffer, "b");
    let state = buffer.state();
    buffer.end_step();
    // Typed while the save was on its way.
    type_at_end(&mut buffer, "c");
    buffer.mark_saved(state);
    assert!(buffer.is_edited());
    buffer.undo();
    assert!(!buffer.is_edited());
    buffer.undo();
    assert!(buffer.is_edited());
    // Another text after what was saved is undone: saved is gone for good.
    type_at_end(&mut buffer, "z");
    while buffer.undo().is_some() {}
    assert!(buffer.is_edited());
}

#[test]
fn an_edit_of_another_text_is_refused_whole() {
    let mut buffer = Buffer::new("aş");
    let change = |range| Change::new(range, "");
    for changes in [
        vec![change(0..4)],
        vec![change(0..2)],
        vec![change(1..3), change(0..1)],
        vec![change(0..1), change(0..3)],
    ] {
        let edit = Edit { changes, selections: vec![] };
        assert!(buffer.edit(edit, Kind::Command, &[]).is_err());
    }
    assert_eq!((buffer.version(), buffer.text().to_string().as_str()), (0, "aş"));
}

#[test]
fn only_what_differs_is_replaced() {
    let mut buffer = Buffer::new("one\ntwo\nthree\n");
    let caret = 9..9;
    let applied = buffer.replace_all(&Rope::from_str("one\n2\nthree\n"), &[caret]);
    assert_eq!(applied.selections, [7..7]);
    let [splice] = &applied.splices[..] else { panic!("one") };
    assert_eq!((splice.start, splice.old_end, splice.new_end), (4, 7, 5));
    assert!(buffer.replace_all(&buffer.text().clone(), &[]).splices.is_empty());
}

#[test]
fn steps_joined_are_undone_together() {
    let mut buffer = Buffer::new("one two\nthree");
    put(&mut buffer, 0..0, "x", Kind::Command);
    let since = buffer.state();
    // What a Vim `cw` is: a word out, typing, a correction, a line.
    put(&mut buffer, 5..8, "", Kind::Command);
    type_at_end(&mut buffer, "!?");
    let end = buffer.text().len();
    put(&mut buffer, end - 1..end, "", Kind::Deleting);
    put(&mut buffer, 5..5, "2\n", Kind::Command);
    assert_eq!(*buffer.text(), "xone 2\n\nthree!");
    let last = buffer.state();
    assert!(buffer.join(since));
    assert_eq!(buffer.state(), last);
    assert_eq!(buffer.undo().unwrap().selections, [5..8]);
    assert_eq!((buffer.text().to_string().as_str(), buffer.state()), ("xone two\nthree", since));
    buffer.redo().unwrap();
    assert_eq!(*buffer.text(), "xone 2\n\nthree!");
    assert_eq!(buffer.made_from(), Some(Point { line: 0, column: 5 }));
    // The next edit is not taken in, and the step before is its own still.
    type_at_end(&mut buffer, "a");
    buffer.undo();
    buffer.undo();
    buffer.undo();
    assert_eq!(*buffer.text(), "one two\nthree");
    // Undone past it, there is nothing to join.
    assert!(!buffer.join(last));
}

#[test]
fn joined_to_nothing_it_was_never_there() {
    let mut buffer = Buffer::new("a");
    let since = buffer.state();
    put(&mut buffer, 1..1, "b", Kind::Command);
    put(&mut buffer, 1..2, "", Kind::Command);
    assert!(buffer.is_edited());
    assert!(buffer.join(since));
    assert!(!buffer.is_edited() && !buffer.can_undo());
}

#[test]
fn a_clone_goes_its_own_way() {
    let mut buffer = Buffer::new("");
    type_at_end(&mut buffer, "ab");
    let mut clone = buffer.clone();
    // It goes on with the step the two share.
    type_at_end(&mut clone, "cd");
    assert_eq!((buffer.text().to_string(), clone.text().to_string()), ("ab".into(), "abcd".into()));
    clone.undo();
    buffer.undo();
    buffer.redo();
    assert_eq!((buffer.text().to_string(), clone.text().to_string()), ("ab".into(), "".into()));
}

#[test]
fn what_was_saved_meanwhile_is_known() {
    let mut buffer = Buffer::new("a");
    type_at_end(&mut buffer, "b");
    let mut later = buffer.clone();
    put(&mut later, 0..0, "x", Kind::Command);
    buffer.mark_saved(buffer.state());
    buffer.go_on_as(later);
    assert_eq!(buffer.text(), "xab");
    assert!(buffer.is_edited());
    buffer.undo();
    assert!(!buffer.is_edited());
}

/// Two places in one step, and the next one taking out, from the second,
/// what the first put in: no longer beside the second's text alone.
#[test]
fn taking_out_into_another_place_is_a_step_of_its_own() {
    let mut buffer = Buffer::new("ab");
    let at = vec![3..3, 3..3];
    let first = vec![Change::new(0..0, "xyz"), Change::new(0..1, "")];
    buffer.edit(Edit { changes: first, selections: at.clone() }, Kind::Deleting, &[0..0]).unwrap();
    assert_eq!(*buffer.text(), "xyzb");
    // The second's start, taken back over the first's "yz".
    let next = vec![Change::new(0..1, ""), Change::new(1..3, "")];
    buffer.edit(Edit { changes: next, selections: vec![0..0, 0..0] }, Kind::Deleting, &at).unwrap();
    assert_eq!(*buffer.text(), "b");
    buffer.undo().unwrap();
    assert_eq!(*buffer.text(), "xyzb");
    buffer.undo().unwrap();
    assert_eq!(*buffer.text(), "ab");
}
