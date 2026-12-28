//! The three-pane resolver's sides (Swift's `ConflictSides`): the file with
//! every conflict taken from one side, as the text's own marks have them,
//! and where each conflict's lines stand in that text, so a side pane shades
//! them and follows the conflict at the result's caret. Read from the text
//! being edited — what Accept Ours or Theirs would write — never the index.
//! The marks are read by `overterm_text::MergeConflict`.

use std::ops::Range;

use overterm_text::{MergeConflict, Sides};

use crate::conflict::Side;

/// `text` with each clear conflict of `conflicts` (in order, as
/// `MergeConflict::all_in` gives them) replaced by `side`'s lines; for each
/// of them the byte range its lines take in that text (empty where the side
/// has none). One nobody can read is left as it is, and has no range.
pub fn text(side: Side, text: &str, conflicts: &[MergeConflict]) -> (String, Vec<Range<usize>>) {
    let mut out = String::with_capacity(text.len());
    let mut ranges = Vec::new();
    let mut at = 0;
    for conflict in conflicts {
        let Ok(Sides { ours, theirs, .. }) = &conflict.sides else { continue };
        let place = &conflict.place;
        if place.start < at || place.end > text.len() {
            continue;
        }
        let lines = if side == Side::Ours { &ours.lines } else { &theirs.lines };
        let (Some(before), Some(part)) = (text.get(at..place.start), text.get(lines.clone()))
        else {
            continue;
        };
        out.push_str(before);
        ranges.push(out.len()..out.len() + part.len());
        out.push_str(part);
        at = place.end;
    }
    out.push_str(text.get(at..).unwrap_or(""));
    (out, ranges)
}

/// A pane's title: "Ours · HEAD", "Theirs · feature/cart".
pub fn title(side: Side, label: Option<&str>) -> String {
    let name = if side == Side::Ours { "Ours" } else { "Theirs" };
    match label.filter(|it| !it.is_empty()) {
        Some(label) => format!("{name} · {label}"),
        None => name.to_owned(),
    }
}

/// A byte range of `text` as UTF-16 units: where and how long, as the
/// Swift app's panes count.
pub fn utf16(text: &str, range: &Range<usize>) -> (usize, usize) {
    let location = text[..range.start].encode_utf16().count();
    (location, text[range.clone()].encode_utf16().count())
}
