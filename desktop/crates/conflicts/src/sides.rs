//! The two sides of a text's conflicts: the text with each conflict taken
//! from one side (`overterm_git::conflict_sides`), cut into lines, and which
//! lines each conflict's side takes — so a pane shades them and goes to the
//! one at the caret.

use std::ops::Range;

use gpui::SharedString;
use overterm_git::conflict::Side;
use overterm_git::conflict_sides;
use overterm_text::{Cancel, MARK_SIZE, MergeConflict, Rope};

/// One side: its lines, and for each conflict the lines its part takes (an
/// empty range where the side has none, at the line it would be on).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SideText {
    pub lines: Vec<SharedString>,
    pub conflicts: Vec<Range<usize>>,
    /// The branch or commit its marks name: "HEAD", "feature/cart".
    pub label: Option<String>,
}

/// Both sides, and where each conflict stands in the text being resolved.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    pub ours: SideText,
    pub theirs: SideText,
    /// Each clear conflict's place in the text, in its order.
    places: Vec<Range<usize>>,
}

impl Sides {
    /// Those of `text`; None when it has no conflict whose sides are clear.
    pub fn of(text: &Rope) -> Option<Self> {
        let conflicts = MergeConflict::all_in(text, MARK_SIZE, &Cancel::default())?;
        let clear: Vec<MergeConflict> =
            conflicts.into_iter().filter(|it| it.sides.is_ok()).collect();
        if clear.is_empty() {
            return None;
        }
        let whole = text.to_string();
        let label = |side: Side| {
            clear.iter().find_map(|it| {
                let sides = it.sides.as_ref().ok()?;
                let name = if side == Side::Ours { &sides.ours.name } else { &sides.theirs.name };
                Some(name.clone()).filter(|it| !it.is_empty())
            })
        };
        let side = |side: Side| {
            let (text, ranges) = conflict_sides::text(side, &whole, &clear);
            SideText::of(&text, &ranges, label(side))
        };
        let places = clear.iter().map(|it| it.place.clone()).collect();
        Some(Self { ours: side(Side::Ours), theirs: side(Side::Theirs), places })
    }

    /// The conflict that `caret` is in; else the next below it, else the
    /// last: the one the editor's bar acts on.
    pub fn current(&self, caret: usize) -> Option<usize> {
        let next = self.places.partition_point(|one| one.end <= caret);
        Some(next.min(self.places.len().checked_sub(1)?))
    }

    pub fn count(&self) -> usize {
        self.places.len()
    }

    pub fn side(&self, side: Side) -> &SideText {
        if side == Side::Ours { &self.ours } else { &self.theirs }
    }
}

impl SideText {
    fn of(text: &str, ranges: &[Range<usize>], label: Option<String>) -> Self {
        let mut starts = vec![0];
        starts.extend(text.match_indices('\n').map(|(at, _)| at + 1));
        // A last line break begins no line.
        if starts.len() > 1 && starts.last() == Some(&text.len()) {
            starts.pop();
        }
        let line_of = |at: usize| starts.partition_point(|start| *start <= at).saturating_sub(1);
        let lines = starts
            .iter()
            .enumerate()
            .map(|(index, start)| {
                let end = starts.get(index + 1).copied().unwrap_or(text.len());
                let line = &text[*start..end];
                SharedString::from(line.trim_end_matches(['\n', '\r']).to_owned())
            })
            .collect();
        let conflicts = ranges
            .iter()
            .map(|range| {
                let first = line_of(range.start);
                if range.is_empty() {
                    return first..first;
                }
                first..line_of(range.end - 1) + 1
            })
            .collect();
        Self { lines, conflicts, label }
    }

    /// The title over the pane: "Ours · HEAD".
    pub fn title(&self, side: Side) -> String {
        conflict_sides::title(side, self.label.as_deref())
    }

    /// Which conflict `line` belongs to, if any.
    pub fn conflict_at(&self, line: usize) -> Option<usize> {
        self.conflicts.iter().position(|range| range.contains(&line))
    }
}
