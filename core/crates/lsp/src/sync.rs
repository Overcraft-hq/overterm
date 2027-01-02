//! A text's edits as a server is told of them.
//!
//! A [`Splice`] is one replacement in the text as it was just before it, which
//! is what the protocol wants of one after another. What can't be told that
//! way safely is told as the whole text, which every server takes.

use overterm_text::{Rope, Selection, Splice};
use serde_json::{Value, json};

use crate::place::{Encoding, Range};

/// Edits made together, and the text they leave.
#[derive(Debug, Clone)]
pub(crate) struct Step {
    pub(crate) splices: Vec<Splice>,
    pub(crate) after: Rope,
}

impl Step {
    /// Nothing if these splices don't make `after` of `before`.
    pub(crate) fn new(before: &Rope, splices: &[Splice], after: &Rope) -> Option<Self> {
        let mut growth = 0;
        let mut end = before.len();
        for splice in splices {
            if splice.start > splice.old_end
                || splice.new_end < splice.start
                || splice.old_end > end
            {
                return None;
            }
            end = splice.start;
            growth += grown(splice);
        }
        let is_whole = before.len().checked_add_signed(growth) == Some(after.len());
        is_whole.then(|| Self { splices: splices.to_vec(), after: after.clone() })
    }
}

fn grown(splice: &Splice) -> isize {
    splice.new_end as isize - splice.old_end as isize
}

/// `contentChanges`: `steps` one after another from `before`, or the whole
/// text they leave.
pub(crate) fn changes(before: &Rope, steps: &[Step], encoding: Encoding) -> Option<Value> {
    let mut changes = Vec::new();
    let mut before = before;
    for step in steps {
        add(&mut changes, before, step, encoding)?;
        before = &step.after;
    }
    Some(changes.into())
}

pub(crate) fn whole(text: &Rope) -> Value {
    json!([{"text": text.to_string()}])
}

/// Splices are made from the text's end, so where each one is, the text is
/// still as it was; and what a splice put in is in the text after them all,
/// moved by what grew before it.
fn add(changes: &mut Vec<Value>, before: &Rope, step: &Step, encoding: Encoding) -> Option<()> {
    let mut moved: isize = step.splices.iter().map(grown).sum();
    for splice in &step.splices {
        moved -= grown(splice);
        let start = splice.start.checked_add_signed(moved)?;
        let new = start..start + (splice.new_end - splice.start);
        let is_inside = |text: &Rope, place: usize| is_inside_an_end(text, place);
        if is_inside(before, splice.start)
            || is_inside(before, splice.old_end)
            || is_inside(&step.after, new.start)
            || is_inside(&step.after, new.end)
        {
            return None;
        }
        let range = Range {
            start: encoding.position(before, splice.start),
            end: encoding.position(before, splice.old_end),
        };
        changes.push(json!({
            "range": {
                "start": {"line": range.start.line, "character": range.start.character},
                "end": {"line": range.end.line, "character": range.end.character},
            },
            "text": step.after.slice(new).to_string(),
        }));
    }
    Some(())
}

/// Between a `\r` and its `\n`, a place the protocol has no words for.
fn is_inside_an_end(text: &Rope, place: usize) -> bool {
    place > 0 && place < text.len() && text.byte(place) == b'\n' && text.byte(place - 1) == b'\r'
}

/// Whether these splices left a line that ends in a `\r` alone in a text that
/// had none.
pub(crate) fn leaves_old_line_end(step: &Step) -> bool {
    let mut moved: isize = step.splices.iter().map(grown).sum();
    step.splices.iter().any(|splice| {
        moved -= grown(splice);
        let start = splice.start.saturating_add_signed(moved);
        let end = start + (splice.new_end - splice.start);
        // Each `\r` in what was put in and right before it, with what follows.
        let from = start.saturating_sub(1);
        let mut bytes = step.after.bytes_at(from);
        let mut byte = bytes.next();
        (from..end).any(|_| {
            let this = std::mem::replace(&mut byte, bytes.next());
            this == Some(b'\r') && byte != Some(b'\n')
        })
    })
}

/// A range taken through splices; nothing if what it was over is gone. What is
/// typed at either of its edges stays out of it.
pub(crate) fn carried(range: &Selection, splices: &[Splice]) -> Option<Selection> {
    let had_length = !range.is_empty();
    let Selection { mut start, mut end } = *range;
    for splice in splices {
        if had_length && splice.start <= start && end <= splice.old_end {
            return None;
        }
        let moved = |place: usize| place - splice.old_end + splice.new_end;
        if start >= splice.old_end {
            start = moved(start);
        } else if start > splice.start {
            start = splice.new_end;
        }
        if end > splice.start {
            end = if end >= splice.old_end { moved(end) } else { splice.start };
        }
    }
    if had_length { (start < end).then_some(start..end) } else { Some(start..start) }
}

#[cfg(test)]
mod tests {
    use overterm_text::{Buffer, Change, Edit, Kind};
    use proptest::prelude::*;

    use super::*;
    use crate::place::Position;

    fn edited(buffer: &mut Buffer, changes: Vec<Change>) -> Vec<Splice> {
        let edit = Edit { changes, selections: vec![] };
        buffer.edit(edit, Kind::Command, &[]).unwrap().splices
    }

    /// What a server has after `changes`: each looked up in the text the one
    /// before left, lines ending as the protocol says.
    fn served(text: &str, changes: &Value, encoding: Encoding) -> String {
        let mut text = text.to_owned();
        for change in changes.as_array().unwrap() {
            let new = change["text"].as_str().unwrap();
            let Some(range) = crate::answers::range(&change["range"]) else {
                text = new.to_owned();
                continue;
            };
            let place = |place: Position| {
                let mut line = 0;
                let mut at = 0;
                while line < place.line {
                    at += text[at..].find(['\r', '\n']).expect("such a line");
                    at += if text[at..].starts_with("\r\n") { 2 } else { 1 };
                    line += 1;
                }
                let mut column = 0;
                for letter in text[at..].chars() {
                    if column >= place.character || matches!(letter, '\r' | '\n') {
                        break;
                    }
                    column += match encoding {
                        Encoding::Utf8 => letter.len_utf8() as u32,
                        Encoding::Utf16 => letter.len_utf16() as u32,
                    };
                    at += letter.len_utf8();
                }
                assert_eq!(column, place.character, "a column its line has");
                at
            };
            text.replace_range(place(range.start)..place(range.end), new);
        }
        text
    }

    #[test]
    fn several_carets_are_several_changes() {
        let mut buffer = Buffer::new("a🎉b\nsecond\nthird\n");
        let before = buffer.text().clone();
        let splices = edited(
            &mut buffer,
            vec![Change::new(5..6, "x"), Change::new(7..7, "é"), Change::new(14..19, "")],
        );
        let step = Step::new(&before, &splices, buffer.text()).unwrap();
        for (encoding, column) in [(Encoding::Utf8, 5), (Encoding::Utf16, 3)] {
            let changes = changes(&before, std::slice::from_ref(&step), encoding).unwrap();
            assert_eq!(changes.as_array().unwrap().len(), 3);
            assert_eq!(changes[2]["range"]["start"], json!({"line": 0, "character": column}));
            assert_eq!(changes[2]["text"], "x");
            assert_eq!(served(&before.to_string(), &changes, encoding), "a🎉x\nésecond\n\n");
        }
    }

    #[test]
    fn half_a_line_end_is_told_as_the_whole_text() {
        let mut buffer = Buffer::new("a\r\nb");
        let before = buffer.text().clone();
        let splices = edited(&mut buffer, vec![Change::new(1..2, "")]);
        let step = Step::new(&before, &splices, buffer.text()).unwrap();
        assert_eq!(changes(&before, &[step], Encoding::Utf16), None);
        let after = buffer.text().clone();
        let splices = edited(&mut buffer, vec![Change::new(1..1, "\r")]);
        let step = Step::new(&after, &splices, buffer.text()).unwrap();
        assert_eq!(changes(&after, &[step], Encoding::Utf16), None);
        assert_eq!(whole(buffer.text()), json!([{"text": "a\r\nb"}]));
    }

    #[test]
    fn splices_of_another_text_are_not_taken() {
        let mut buffer = Buffer::new("one\ntwo\n");
        let before = buffer.text().clone();
        let splices = edited(&mut buffer, vec![Change::new(0..3, "1"), Change::new(4..7, "2")]);
        assert!(Step::new(&before, &splices, buffer.text()).is_some());
        assert!(Step::new(&before, &splices[..1], buffer.text()).is_none());
        assert!(Step::new(&Rope::from_str("o"), &splices, buffer.text()).is_none());
        let turned: Vec<_> = splices.iter().rev().cloned().collect();
        assert!(Step::new(&before, &turned, buffer.text()).is_none());
    }

    #[test]
    fn a_new_old_line_end_is_seen() {
        let leaves = |text: &str, change: Change| {
            let mut buffer = Buffer::new(text);
            let before = buffer.text().clone();
            let splices = edited(&mut buffer, vec![change]);
            leaves_old_line_end(&Step::new(&before, &splices, buffer.text()).unwrap())
        };
        assert!(leaves("ab", Change::new(1..1, "x\ry")));
        assert!(leaves("ab", Change::new(2..2, "\r")));
        assert!(leaves("a\r\nb", Change::new(2..3, "")), "its \\n deleted");
        assert!(leaves("a\r\nb", Change::new(2..2, "x")));
        assert!(!leaves("a\nb", Change::new(1..1, "\r")));
        assert!(!leaves("ab", Change::new(1..1, "\r\n")));
        assert!(!leaves("ab", Change::new(0..1, "")));
    }

    #[test]
    fn a_range_goes_with_its_text() {
        let through = |range: Selection, change: Change| {
            let mut buffer = Buffer::new("0123456789");
            carried(&range, &edited(&mut buffer, vec![change]))
        };
        let typed = |at: usize| Change::new(at..at, "ab");
        assert_eq!(through(3..6, typed(1)), Some(5..8));
        assert_eq!(through(3..6, typed(3)), Some(5..8));
        assert_eq!(through(3..6, typed(4)), Some(3..8));
        assert_eq!(through(3..6, typed(6)), Some(3..6));
        assert_eq!(through(3..6, typed(9)), Some(3..6));
        assert_eq!(through(3..6, Change::new(0..4, "x")), Some(1..3));
        assert_eq!(through(3..6, Change::new(5..9, "x")), Some(3..5));
        assert_eq!(through(3..6, Change::new(2..8, "x")), None);
        assert_eq!(through(3..6, Change::new(3..6, "x")), None);
        assert_eq!(through(3..3, Change::new(2..8, "x")), Some(3..3));
        assert_eq!(through(3..3, typed(1)), Some(5..5));
    }

    /// Texts with every kind of line end but the `\r` alone.
    fn text() -> impl Strategy<Value = String> {
        prop::collection::vec(
            prop::sample::select(vec!["a", "é", "🎉", "\n", "\r\n", "xy "]),
            0..40,
        )
        .prop_map(|parts| parts.concat())
    }

    proptest! {
        #[test]
        fn a_server_ends_with_our_text(
            start in text(),
            edits in prop::collection::vec(prop::collection::vec((0_usize..200, 0_usize..6, text()), 1..4), 1..6),
            undone in 0_usize..3,
        ) {
            let mut buffer = Buffer::new(start.as_str());
            let before = buffer.text().clone();
            let mut steps = Vec::new();
            let mut last = before.clone();
            for edit in edits {
                let mut changes: Vec<Change> = Vec::new();
                let mut places: Vec<_> = edit;
                places.sort_by_key(|(at, ..)| *at);
                for (at, length, new) in places {
                    let clamp = |byte| overterm_text::position::clamp(buffer.text(), byte);
                    let (start, end) = (clamp(at), clamp(at + length));
                    if changes.last().is_none_or(|change| change.range.end < start) {
                        changes.push(Change::new(start..end, new));
                    }
                }
                let splices = edited(&mut buffer, changes);
                steps.push(Step::new(&last, &splices, buffer.text()).unwrap());
                last = buffer.text().clone();
            }
            for _ in 0..undone {
                if let Some(applied) = buffer.undo() {
                    steps.push(Step::new(&last, &applied.splices, buffer.text()).unwrap());
                    last = buffer.text().clone();
                }
            }
            for encoding in [Encoding::Utf8, Encoding::Utf16] {
                // In a text without a `\r` alone at any step, as we tell them.
                if steps.iter().all(|step| !crate::place::has_old_line_ends(&step.after))
                    && let Some(changes) = changes(&before, &steps, encoding)
                {
                    prop_assert_eq!(served(&start, &changes, encoding), last.to_string());
                }
            }
            // And whether there is one is known from the splices alone.
            let mut before = before;
            for step in &steps {
                if !crate::place::has_old_line_ends(&before) {
                    prop_assert_eq!(
                        leaves_old_line_end(step),
                        crate::place::has_old_line_ends(&step.after)
                    );
                }
                before = step.after.clone();
            }
        }
    }
}
