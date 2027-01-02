//! The view does what was done to the buffer. The view holds a text of its
//! own, which it draws and measures from; it is never edited by its own hand,
//! so that the buffer stays the one that says what the text is.

use gpui::{Context, EntityInputHandler as _, Window};
use gpui_base::input::EditorState;
use overterm_text::{Applied, Rope, Selection, Splice, position};

/// The view's: a selection, and whether its caret is at its start. The active
/// one is first.
pub(crate) type Place = (Selection, bool);

/// More places than this at once are taken as one replacement over all.
const TOGETHER: usize = 10_000;
/// The same when a different text goes to each: every one is an edit to the
/// view, with its measuring.
const APART: usize = 64;

#[derive(Debug, PartialEq)]
enum Step {
    /// One text, put at every place at once.
    Together(Vec<Selection>, String),
    /// Each its own, from the last to the first.
    Apart(Vec<(Selection, String)>),
    /// More than can be measured at once: the view's text ends here, and is
    /// filled again (`filling.rs`).
    From(usize),
}

/// How the view, which holds `before`, is to be brought to `text` by what
/// `splices` did, with no more than `most` put in at once.
fn plan(splices: &[Splice], before: &Rope, text: &Rope, most: usize) -> Step {
    // They are given last first, each with the text as it was then: from the
    // other end, every place is where the ones before it have moved it.
    let mut moved = 0isize;
    let mut changes: Vec<(Selection, Selection)> = Vec::with_capacity(splices.len());
    for splice in splices.iter().rev() {
        let new =
            splice.start.saturating_add_signed(moved)..splice.new_end.saturating_add_signed(moved);
        changes.push((splice.start..splice.old_end, new));
        moved += splice.new_end as isize - splice.old_end as isize;
    }
    let (Some(first), Some(last)) = (changes.first(), changes.last()) else {
        return Step::Apart(Vec::new());
    };
    if changes.iter().map(|(_, new)| new.len()).sum::<usize>() > most {
        return Step::From(first.0.start);
    }
    let words = |range: &Selection| text.slice(range.clone()).to_string();
    let is_one_text = changes.len() <= TOGETHER
        && changes.iter().all(|(_, new)| {
            new.len() == first.1.len() && text.slice(new.clone()) == text.slice(first.1.clone())
        });
    // Two places side by side are one to the view, which is only right when
    // nothing is put there.
    let is_apart = changes.windows(2).all(|pair| pair[0].0.end < pair[1].0.start);
    // The view selects nothing that begins or ends inside a `\r\n`.
    let is_inside = |at: usize| {
        at > 0 && at < before.len() && before.byte(at) == b'\n' && before.byte(at - 1) == b'\r'
    };
    let can_be_selected =
        changes.iter().all(|(old, _)| !is_inside(old.start) && !is_inside(old.end));
    if is_one_text && (is_apart || first.1.is_empty()) && can_be_selected {
        let new = words(&first.1);
        return Step::Together(changes.into_iter().map(|(old, _)| old).collect(), new);
    }
    if changes.len() <= APART {
        return Step::Apart(
            changes.iter().rev().map(|(old, new)| (old.clone(), words(new))).collect(),
        );
    }
    let all = first.1.start..last.1.end;
    if all.len() > most {
        return Step::From(first.0.start);
    }
    Step::Apart(vec![(first.0.start..last.0.end, words(&all))])
}

/// Makes `applied`'s changes in the view, whose text was the buffer's before
/// them, or when it was not `whole` the beginning of it. Afterwards it may be
/// the beginning only: with more than `most` to put in, or where the changes
/// go past what it had: whether it was cut so is the second that comes back.
/// The first is what `applied` selects, as the view takes it.
pub(crate) fn follow(
    view: &mut EditorState,
    text: &Rope,
    applied: &Applied,
    whole: bool,
    most: usize,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) -> (Vec<Place>, bool) {
    if view.is_composing() {
        view.unmark_text(window, cx);
    }
    let before = view.selections();
    let held = view.text().len();
    let is_in = |splice: &Splice| whole || (splice.old_end <= held && splice.start < held);
    // Last first: those past what the view has are at the front.
    let (past, changes) = applied.splices.split_at(applied.splices.partition_point(|s| !is_in(s)));
    let mut is_cut = past.last().is_some_and(|first| cut(view, first.start, window, cx));
    match plan(changes, view.text(), text, most) {
        Step::Together(places, new) => {
            view.set_selections(places.into_iter().map(|place| (place, false)).collect(), cx);
            view.replace(new, window, cx);
        }
        Step::Apart(changes) => {
            for (place, new) in changes {
                put(view, place, &new, window, cx);
            }
        }
        Step::From(at) => is_cut |= cut(view, at, window, cx),
    }
    let places = directed(&applied.selections, &before);
    if !places.is_empty() {
        view.set_selections(places.clone(), cx);
    }
    (places, is_cut)
}

/// Ends the view's text at `at`; whether it went further.
fn cut(
    view: &mut EditorState,
    at: usize,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) -> bool {
    let end = view.text().len();
    if at == 0 && end > 0 {
        view.set_value("", window, cx);
    } else if at < end {
        put(view, at..end, "", window, cx);
    }
    at < end
}

pub(crate) fn put(
    view: &mut EditorState,
    place: Selection,
    new: &str,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    let units = position::utf16(view.text(), place.start)..position::utf16(view.text(), place.end);
    // What it does for itself (closing a pair) is off, and its history is
    // dropped as it is made read-only again.
    view.set_readonly(false, cx);
    view.replace_text_in_range(Some(units), new, window, cx);
    view.set_readonly(true, cx);
}

/// `selections`, in the text's order, as the view takes them: the active one
/// and each one's direction as they were in `before` when they are as many.
fn directed(selections: &[Selection], before: &[Place]) -> Vec<Place> {
    let mut order: Vec<usize> = (0..before.len()).collect();
    order.sort_by_key(|&index| before[index].0.start);
    let is_same = order.len() == selections.len();
    let mut places: Vec<Place> = selections
        .iter()
        .enumerate()
        .map(|(index, one)| (one.clone(), is_same && before[order[index]].1))
        .collect();
    let active = if is_same { order.iter().position(|&index| index == 0) } else { None };
    if let Some(active) = active.or(places.len().checked_sub(1)) {
        places[..=active].rotate_right(1);
    }
    places
}

/// Whether the view's text is the buffer's, or its beginning while it is
/// being filled. The whole of it is only read in a debug build: at every key
/// it would take longer than the key.
pub(crate) fn agrees(view: &EditorState, text: &Rope, is_filling: bool) -> bool {
    let held = view.text();
    if held.len() > text.len() || (held.len() < text.len() && !is_filling) {
        return false;
    }
    !cfg!(debug_assertions) || text.len() > 1 << 20 || *held == text.slice(..held.len())
}

/// `places` as an edit can be made at them: between letters, and none in or at
/// the edge of another. The view's own aren't always so, when it puts a caret
/// above or below others.
pub(crate) fn apart(mut places: Vec<Place>, text: &Rope) -> Vec<Place> {
    for (place, _) in &mut places {
        *place = position::clamp(text, place.start)..position::clamp(text, place.end);
    }
    let mut order: Vec<usize> = (0..places.len()).collect();
    order.sort_by_key(|&index| (places[index].0.start, places[index].0.end));
    let mut kept: Vec<usize> = Vec::with_capacity(order.len());
    for index in order {
        if let Some(&last) = kept.last() {
            let (one, next) = (places[last].0.clone(), places[index].0.clone());
            let touches = next.start == one.end && (one.is_empty() || next.is_empty());
            if next.start < one.end || touches {
                // The active one's name and direction stay.
                let (keeps, goes) = if index == 0 { (index, last) } else { (last, index) };
                places[keeps].0 = one.start..one.end.max(next.end);
                places[goes].0 = 0..0;
                *kept.last_mut().expect("just seen") = keeps;
                continue;
            }
        }
        kept.push(index);
    }
    if kept.len() == places.len() {
        return places;
    }
    kept.sort_unstable();
    kept.into_iter().map(|index| places[index].clone()).collect()
}

/// The view's selections as the buffer has them: in the text's order.
pub(crate) fn sorted(places: &[Place]) -> Vec<Selection> {
    let mut selections: Vec<_> = places.iter().map(|(place, _)| place.clone()).collect();
    selections.sort_by_key(|place| (place.start, place.end));
    selections
}

/// Where places are after some edits: given in the text's order, for there may
/// be as many of the one as of the other.
pub(crate) struct Moved<'a> {
    splices: std::iter::Peekable<std::iter::Rev<std::slice::Iter<'a, Splice>>>,
    by: isize,
}

impl<'a> Moved<'a> {
    pub fn new(splices: &'a [Splice]) -> Self {
        Self { splices: splices.iter().rev().peekable(), by: 0 }
    }

    /// `takes_new` is whether what was put in right here goes before it.
    pub fn go(&mut self, place: usize, takes_new: bool) -> usize {
        let is_past = |splice: &&Splice| {
            place > splice.old_end || (place == splice.old_end && splice.old_end > splice.start)
        };
        while let Some(splice) = self.splices.next_if(is_past) {
            self.by += splice.new_end as isize - splice.old_end as isize;
        }
        // Inside what was replaced, or right where something was put in.
        let is_in =
            |splice: &&&Splice| place > splice.start || (place == splice.start && takes_new);
        let place = self.splices.peek().filter(is_in).map_or(place, |splice| splice.new_end);
        place.saturating_add_signed(self.by)
    }
}

pub(crate) fn moved(splices: &[Splice], place: usize, takes_new: bool) -> usize {
    Moved::new(splices).go(place, takes_new)
}

/// What was done to a text since something was asked about it.
#[derive(Default)]
pub(crate) struct Since(Vec<Vec<Splice>>);

impl Since {
    pub fn push(&mut self, splices: &[Splice]) {
        if !splices.is_empty() {
            self.0.push(splices.to_vec());
        }
    }

    pub fn count(&self) -> usize {
        self.0.iter().map(Vec::len).sum()
    }

    /// A place of the text as it was, in the text as it is; what was put in
    /// right after it is in it now.
    pub fn carry(&self, place: &Selection) -> Selection {
        self.0.iter().fold(place.clone(), |place, splices| {
            let start = moved(splices, place.start, false);
            start..moved(splices, place.end, true).max(start)
        })
    }
}

/// The lines put in, less those taken out, above `line`.
pub(crate) fn lines_added_above(splices: &[Splice], line: usize) -> isize {
    splices
        .iter()
        .filter(|splice| splice.old_end_point.line <= line && splice.start_point.line < line)
        .map(|splice| splice.new_end_point.line as isize - splice.old_end_point.line as isize)
        .sum()
}

/// The longest of the lines `range` touches, in bytes; read a piece at a time,
/// which is faster than line by line.
pub(crate) fn longest_line(text: &Rope, range: Selection) -> usize {
    let start = position::line_start(text, position::line(text, range.start));
    let end = position::line_start(text, position::line(text, range.end) + 1);
    let (mut longest, mut length) = (0, 0);
    for chunk in text.slice(start..end).chunks() {
        let mut lines = chunk.split('\n');
        length += lines.next().map_or(0, str::len);
        for line in lines {
            longest = longest.max(length);
            length = line.len();
        }
    }
    longest.max(length)
}

#[cfg(test)]
mod tests {
    use super::*;
    use overterm_text::{Buffer, Change, Edit, Kind};

    fn planned(before: &str, changes: &[(Selection, &str)]) -> Step {
        let before = Rope::from_str(before);
        let mut buffer = Buffer::new(before.clone());
        let changes =
            changes.iter().map(|(range, text)| Change::new(range.clone(), *text)).collect();
        let edit = Edit { changes, selections: vec![] };
        let applied = buffer.edit(edit, Kind::Command, &[]).expect("of this text");
        plan(&applied.splices, &before, buffer.text(), 1000)
    }

    #[test]
    fn one_text_goes_to_many_places_at_once() {
        let step = planned("a\nb\n", &[(0..0, "// "), (2..2, "// ")]);
        assert_eq!(step, Step::Together(vec![0..0, 2..2], "// ".into()));
        // Side by side the view would make one of them.
        let step = planned("abc", &[(0..1, "x"), (1..2, "x")]);
        assert_eq!(step, Step::Apart(vec![(1..2, "x".into()), (0..1, "x".into())]));
        let step = planned("abc", &[(0..1, ""), (1..2, "")]);
        assert_eq!(step, Step::Together(vec![0..1, 1..2], String::new()));
        let step = planned("abc", &[(0..1, "xy"), (2..3, "z")]);
        assert_eq!(step, Step::Apart(vec![(2..3, "z".into()), (0..1, "xy".into())]));
        assert_eq!(planned("abc", &[]), Step::Apart(vec![]));
        assert_eq!(planned("\r\n", &[(1..1, "x")]), Step::Apart(vec![(1..1, "x".into())]));
    }

    #[test]
    fn a_long_one_is_left_to_be_filled() {
        let long = "x".repeat(1001);
        assert_eq!(planned("abc", &[(1..2, &long)]), Step::From(1));
        let text = "ab".repeat(1000);
        let changes: Vec<_> =
            (0..1000).map(|at| (at * 2..at * 2 + 1, if at == 1 { "" } else { "c" })).collect();
        assert_eq!(planned(&text, &changes[1..]), Step::From(2));
    }

    #[test]
    fn places_go_with_the_edits() {
        let mut buffer = Buffer::new(Rope::from_str("0123456789"));
        let changes = vec![Change::new(1..3, "abc"), Change::new(5..5, "x"), Change::new(7..9, "")];
        let edit = Edit { changes, selections: vec![] };
        let splices = buffer.edit(edit, Kind::Command, &[]).unwrap().splices;
        // 0abc34x569
        let all = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10];
        let after = |takes_new| all.map(|place| moved(&splices, place, takes_new));
        assert_eq!(after(false), [0, 1, 4, 4, 5, 6, 8, 9, 9, 9, 10]);
        assert_eq!(after(true), [0, 4, 4, 4, 5, 7, 8, 9, 9, 9, 10]);
        let mut together = Moved::new(&splices);
        assert_eq!(all.map(|place| together.go(place, true)), after(true));
    }

    #[test]
    fn places_are_apart_and_between_letters() {
        let text = Rope::from_str("a😀bcdef");
        let places = |places: &[(Selection, bool)]| apart(places.to_vec(), &text);
        let fine = [(6..7, true), (0..1, false), (8..8, false)];
        assert_eq!(places(&fine), fine);
        assert_eq!(places(&[(3..3, false), (6..9, true)]), [(1..1, false), (6..9, true)]);
        // The active one is still the first, and the caret at its start.
        assert_eq!(places(&[(7..9, true), (5..8, false)]), [(5..9, true)]);
        assert_eq!(
            places(&[(9..9, false), (5..5, false), (5..7, true)]),
            [(9..9, false), (5..7, false)]
        );
        assert_eq!(places(&[(5..5, false), (5..5, false)]), [(5..5, false)]);
    }

    #[test]
    fn many_different_ones_are_one() {
        let text = "ab".repeat(100);
        let words: Vec<String> = (0..100).map(|index| index.to_string()).collect();
        let changes: Vec<_> =
            words.iter().enumerate().map(|(at, word)| (at * 2..at * 2 + 1, &**word)).collect();
        let Step::Apart(steps) = planned(&text, &changes) else { panic!("different") };
        let [(range, new)] = &steps[..] else { panic!("one") };
        assert_eq!(*range, 0..199);
        assert_eq!(
            *new,
            format!("{}99", words[..99].iter().map(|w| format!("{w}b")).collect::<String>())
        );
    }
}
