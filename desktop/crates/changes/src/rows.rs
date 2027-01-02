//! The pane's list as rows of one height, so that only those in sight are
//! drawn, however long a diff is: a file's head, then while it is open its
//! lines, or a word of why there are none.

use overterm_git::status::ChangedFile;

use crate::card::Card;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    /// The file at this place in the list.
    File(usize),
    /// One of the reasons an agent gave for changing it, by its place among them.
    Why(usize, usize),
    /// A line of its card, by its place in the card's lines.
    Line(usize, usize),
    /// Its card is read for the first time.
    Reading(usize),
    /// Its card has no lines: it isn't text, or only its name or rights changed.
    NoLines(usize),
    /// Its card has more than is shown.
    Cut(usize),
    /// Where the staged part ends and the rest begins.
    Unstaged(usize),
}

impl Row {
    pub fn file(self) -> usize {
        match self {
            Row::File(it)
            | Row::Why(it, _)
            | Row::Line(it, _)
            | Row::Reading(it)
            | Row::NoLines(it)
            | Row::Cut(it)
            | Row::Unstaged(it) => it,
        }
    }
}

/// `card` says of a path whether it is open (`Some`), and its card if it
/// was read; `why`, how many of its reasons show under its head.
/// `uncommitted`: a staged part is said where it ends.
pub fn lay<'a>(
    files: &[ChangedFile],
    card: impl Fn(&str) -> Option<Option<&'a Card>>,
    why: impl Fn(&str) -> usize,
    uncommitted: bool,
) -> Vec<Row> {
    let mut rows = Vec::with_capacity(files.len());
    for (at, file) in files.iter().enumerate() {
        rows.push(Row::File(at));
        rows.extend((0..why(&file.path)).map(|index| Row::Why(at, index)));
        let Some(card) = card(&file.path) else { continue };
        let Some(card) = card else {
            rows.push(Row::Reading(at));
            continue;
        };
        if card.lines.is_empty() {
            rows.push(Row::NoLines(at));
            continue;
        }
        for (index, line) in card.lines.iter().enumerate() {
            if uncommitted && card.unstaged_from == Some(line.id) {
                rows.push(Row::Unstaged(at));
            }
            rows.push(Row::Line(at, index));
        }
        if card.is_cut {
            rows.push(Row::Cut(at));
        }
    }
    rows
}
