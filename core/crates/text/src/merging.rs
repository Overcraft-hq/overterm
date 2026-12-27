//! The conflicts that a merge left in a text: between which lines each is,
//! what both sides have, and what they had in common where git says that too
//! (`merge.conflictStyle` `diff3` and `zdiff3`). Whoever shows a file to edit
//! reads them here, and whoever lists the files of a merge.
//!
//! What can't be told for sure isn't guessed. Marks that someone took half
//! away, or that stand within one another, are told as that, and nothing of
//! them can be taken.

use ropey::Rope;

use crate::edit::{Change, Selection};
use crate::find::Cancel;
use crate::lines::Line;
use crate::position;

/// How many signs a mark has, unless `.gitattributes` says otherwise
/// (`conflict-marker-size`).
pub const MARK_SIZE: usize = 7;

/// A longer name is cut.
const NAME_AT_MOST: usize = 400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MergeConflict {
    /// Its lines, whole, those of its marks among them.
    pub place: Selection,
    pub sides: Result<Sides, Unclear>,
}

/// In the order they have in the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sides {
    pub ours: Side,
    /// What both began with, where git was told to write it.
    pub base: Option<Side>,
    pub theirs: Side,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    /// Whole lines; empty where this side has none.
    pub lines: Selection,
    /// As git calls it: `HEAD`, a branch, a commit. It may have no name.
    pub name: String,
}

/// Why nobody can say which lines are whose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unclear {
    /// It begins, and doesn't end. Its place is the line it begins with.
    NotClosed,
    /// Its place is the lines from the mark between both sides to the last.
    NotOpened,
    /// Another one is within it.
    Nested,
    /// Between its first mark and its last there isn't one mark between both
    /// sides, but none or several. A heading underlined by seven signs is one.
    Uneven,
    /// One mark, of those that begin no conflict. It may be left over from
    /// one, and may be nothing of the kind: a quotation, seven deep.
    Alone,
}

/// What of a conflict is to stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    Ours,
    Theirs,
    /// Ours, and then theirs.
    Both,
}

impl MergeConflict {
    /// All in `text`, in its order; none is within another. `size` is how many
    /// signs a mark has. None when it was cancelled.
    pub fn all_in(text: &Rope, size: usize, cancel: &Cancel) -> Option<Vec<Self>> {
        let mut all = Vec::new();
        // Those that began, each within the one before.
        let mut open: Vec<Frame> = Vec::new();
        let mut between: Option<Mark> = None;
        for mark in marks(text, 0..text.len(), size, cancel)? {
            match (mark.sign, open.last_mut()) {
                (Sign::Open, _) => {
                    between = None;
                    open.push(Frame::new(mark));
                }
                (Sign::Base, Some(frame)) if frame.base.is_none() && frame.middle.is_none() => {
                    frame.base = Some(mark);
                }
                (Sign::Middle, Some(frame)) if frame.middle.is_none() => frame.middle = Some(mark),
                (Sign::Base | Sign::Middle, Some(frame)) => frame.is_uneven = true,
                (Sign::Middle, None) => between = Some(mark),
                (Sign::Base, None) => {
                    between = None;
                    all.push(Self::unclear(mark.line, Unclear::Alone));
                }
                (Sign::Close, None) => all.push(match between.take() {
                    Some(from) => Self::unclear(from.line.start..mark.line.end, Unclear::NotOpened),
                    None => Self::unclear(mark.line, Unclear::Alone),
                }),
                (Sign::Close, Some(_)) => {
                    let one = open.pop().map(|frame| frame.closed(mark));
                    open.last_mut().map_or(&mut all, |outer| &mut outer.within).extend(one);
                }
            }
        }
        for frame in open {
            all.push(Self::unclear(frame.open.line, Unclear::NotClosed));
            // It doesn't hold them.
            all.extend(frame.within);
        }
        Some(all)
    }

    fn unclear(place: Selection, why: Unclear) -> Self {
        Self { place, sides: Err(why) }
    }

    /// What leaves of it only what is `taken`: the lines that stay aren't
    /// touched. None where nobody can say which these are.
    pub fn take(&self, taken: Taken) -> Option<Vec<Change>> {
        let Sides { ours, theirs, .. } = self.sides.as_ref().ok()?;
        let (ours, theirs) = (&ours.lines, &theirs.lines);
        let gone = match taken {
            Taken::Ours => vec![self.place.start..ours.start, ours.end..self.place.end],
            Taken::Theirs => vec![self.place.start..theirs.start, theirs.end..self.place.end],
            Taken::Both => vec![
                self.place.start..ours.start,
                ours.end..theirs.start,
                theirs.end..self.place.end,
            ],
        };
        Some(gone.into_iter().map(|place| Change::new(place, "")).collect())
    }

    /// The lines of its marks; of an unclear one all it has.
    pub fn marks(&self) -> Vec<Selection> {
        let Ok(Sides { ours, base, theirs }) = &self.sides else {
            return vec![self.place.clone()];
        };
        let sides = [Some(ours), base.as_ref(), Some(theirs)];
        let mut marks = Vec::with_capacity(4);
        let mut from = self.place.start;
        for side in sides.into_iter().flatten() {
            marks.push(from..side.lines.start);
            from = side.lines.end;
        }
        marks.push(from..self.place.end);
        marks
    }

    /// Every place it has goes where `to` says; asked in the text's order.
    pub fn go(&mut self, mut to: impl FnMut(usize) -> usize) {
        self.place.start = to(self.place.start);
        if let Ok(Sides { ours, base, theirs }) = &mut self.sides {
            for side in [Some(ours), base.as_mut(), Some(theirs)].into_iter().flatten() {
                side.lines.start = to(side.lines.start);
                side.lines.end = to(side.lines.end);
            }
        }
        self.place.end = to(self.place.end);
    }
}

/// Whether one of the lines that `place` touches may be a conflict's mark.
pub fn has_mark(text: &Rope, place: Selection, size: usize) -> bool {
    let is_mark = |at, _| Mark::at(text, at, size).is_none();
    !each_line(text, touched(text, &place), &Cancel::default(), is_mark)
}

/// Whether one of the lines that `place` touches may begin a conflict with
/// marks of some size, three signs at least: then it is worth asking git which
/// size they have.
pub fn may_begin_conflict(text: &Rope, place: Selection, cancel: &Cancel) -> bool {
    let is_another = |at, sign| sign != b'<' || !text.bytes_at(at).take(3).eq(*b"<<<");
    !each_line(text, touched(text, &place), cancel, is_another) && !cancel.is_cancelled()
}

fn touched(text: &Rope, place: &Selection) -> Selection {
    Line::at(text, place.start).start..Line::at(text, place.end).end
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sign {
    Open,
    Base,
    Middle,
    Close,
}

struct Mark {
    sign: Sign,
    line: Selection,
    name: String,
}

struct Frame {
    open: Mark,
    base: Option<Mark>,
    middle: Option<Mark>,
    is_uneven: bool,
    within: Vec<MergeConflict>,
}

impl Frame {
    fn new(open: Mark) -> Self {
        Self { open, base: None, middle: None, is_uneven: false, within: Vec::new() }
    }

    fn closed(self, close: Mark) -> MergeConflict {
        let place = self.open.line.start..close.line.end;
        let middle = match self.middle {
            _ if !self.within.is_empty() => return MergeConflict::unclear(place, Unclear::Nested),
            Some(middle) if !self.is_uneven => middle,
            _ => return MergeConflict::unclear(place, Unclear::Uneven),
        };
        let end = self.base.as_ref().map_or(middle.line.start, |base| base.line.start);
        let ours = Side { lines: self.open.line.end..end, name: self.open.name };
        let base =
            self.base.map(|base| Side { lines: base.line.end..middle.line.start, name: base.name });
        let theirs = Side { lines: middle.line.end..close.line.start, name: close.name };
        MergeConflict { place, sides: Ok(Sides { ours, base, theirs }) }
    }
}

impl Mark {
    /// The mark that the line at `start` is, if it is one: only that many of
    /// its sign, and then nothing or a name. Git writes longer ones into what
    /// both sides had in common when that was a conflict itself.
    fn at(text: &Rope, start: usize, size: usize) -> Option<Self> {
        let sign = match text.get_byte(start)? {
            b'<' => Sign::Open,
            b'|' => Sign::Base,
            b'=' => Sign::Middle,
            b'>' => Sign::Close,
            _ => return None,
        };
        let mut bytes = text.bytes_at(start);
        let first = bytes.next();
        if size == 0 || !(1..size).all(|_| bytes.next() == first) {
            return None;
        }
        let line = Line::at(text, start);
        let end = position::clamp(text, line.text_end.min(start + size + NAME_AT_MOST));
        let rest = text.slice(start + size..end).to_string();
        // In the last line it ends nothing.
        let rest = rest.strip_suffix('\r').unwrap_or(&rest);
        (rest.is_empty() || rest.starts_with([' ', '\t'])).then(|| Self {
            sign,
            line: line.start..line.end,
            name: rest.trim().to_owned(),
        })
    }
}

/// Those in `lines`, which are whole. None when it was cancelled.
fn marks(text: &Rope, lines: Selection, size: usize, cancel: &Cancel) -> Option<Vec<Mark>> {
    let mut marks = Vec::new();
    let all = each_line(text, lines, cancel, |at, _| {
        marks.extend(Mark::at(text, at, size));
        true
    });
    all.then_some(marks)
}

/// Has `hears` told where each of `lines` starts that begins with one of the
/// signs, and with which, for as long as it wants more. Whether it was told of
/// all: not when it was cancelled.
fn each_line(
    text: &Rope,
    lines: Selection,
    cancel: &Cancel,
    mut hears: impl FnMut(usize, u8) -> bool,
) -> bool {
    let mut at = lines.start;
    let mut is_start = true;
    for chunk in text.slice(lines).chunks() {
        if cancel.is_cancelled() {
            return false;
        }
        let mut rest = chunk.as_bytes();
        while let Some(first) = rest.first() {
            if is_start && matches!(first, b'<' | b'|' | b'=' | b'>') && !hears(at, *first) {
                return false;
            }
            let line = rest.iter().position(|byte| *byte == b'\n');
            is_start = line.is_some();
            let passed = line.map_or(rest.len(), |ending| ending + 1);
            at += passed;
            rest = &rest[passed..];
        }
    }
    true
}
