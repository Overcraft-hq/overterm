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
}

/// How the view, which holds `before`, is to be brought to `text` by what
/// `splices` did.
fn plan(splices: &[Splice], before: &Rope, text: &Rope) -> Step {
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
    let words = |range: &Selection| text.slice(range.clone()).to_string();
    let is_one_text = changes.iter().all(|(_, new)| {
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
    if is_one_text
        && (is_apart || first.1.is_empty())
        && can_be_selected
        && changes.len() <= TOGETHER
    {
        let new = words(&first.1);
        return Step::Together(changes.into_iter().map(|(old, _)| old).collect(), new);
    }
    if changes.len() <= APART {
        return Step::Apart(
            changes.iter().rev().map(|(old, new)| (old.clone(), words(new))).collect(),
        );
    }
    Step::Apart(vec![(first.0.start..last.0.end, words(&(first.1.start..last.1.end)))])
}

/// Makes `applied`'s changes in the view, whose text was the buffer's before
/// them, and selects what it says.
pub(crate) fn follow(
    view: &mut EditorState,
    text: &Rope,
    applied: &Applied,
    window: &mut Window,
    cx: &mut Context<EditorState>,
) {
    if view.is_composing() {
        view.unmark_text(window, cx);
    }
    let before = view.selections();
    match plan(&applied.splices, view.text(), text) {
        Step::Together(places, new) => {
            view.set_selections(places.into_iter().map(|place| (place, false)).collect(), cx);
            view.replace(new, window, cx);
        }
        Step::Apart(changes) => {
            for (place, new) in changes {
                put(view, place, &new, window, cx);
            }
        }
    }
    select(view, &applied.selections, &before, cx);
}

fn put(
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

/// `selections` in the text's order, the active one and each one's direction
/// as they were in `before` when they are as many.
pub(crate) fn select(
    view: &mut EditorState,
    selections: &[Selection],
    before: &[Place],
    cx: &mut Context<EditorState>,
) {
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
        let active = places.remove(active);
        places.insert(0, active);
        view.set_selections(places, cx);
    }
}

/// Whether the view's text is the buffer's. The whole of it is only read in a
/// debug build: at every key it would take longer than the key.
pub(crate) fn agrees(view: &EditorState, text: &Rope) -> bool {
    if cfg!(debug_assertions) && text.len() < 1 << 20 {
        return view.text() == text;
    }
    view.text().len() == text.len()
}

/// The view's selections as the buffer has them: in the text's order.
pub(crate) fn sorted(places: &[Place]) -> Vec<Selection> {
    let mut selections: Vec<_> = places.iter().map(|(place, _)| place.clone()).collect();
    selections.sort_by_key(|place| (place.start, place.end));
    selections
}

/// `place` after `splices`: for a caret, or a row, nobody is at.
pub(crate) fn moved(splices: &[Splice], place: usize, takes_new: bool) -> usize {
    splices.iter().fold(place, |place, splice| {
        if place > splice.old_end || (place == splice.old_end && splice.old_end > splice.start) {
            place - splice.old_end + splice.new_end
        } else if place > splice.start || (place == splice.start && takes_new) {
            // Inside what was replaced, or right where something was put in.
            splice.new_end
        } else {
            place
        }
    })
}

/// The lines put in, less those taken out, above `line`.
pub(crate) fn lines_added_above(splices: &[Splice], line: usize) -> isize {
    splices
        .iter()
        .filter(|splice| splice.old_end_point.line <= line && splice.start_point.line < line)
        .map(|splice| splice.new_end_point.line as isize - splice.old_end_point.line as isize)
        .sum()
}

/// The longest of the lines `range` touches, in bytes.
pub(crate) fn longest_line(text: &Rope, range: Selection) -> usize {
    let first = position::line(text, range.start);
    let last = position::line(text, range.end);
    let mut longest = 0;
    let mut start = position::line_start(text, first);
    for line in first..=last {
        let end = position::line_start(text, line + 1);
        longest = longest.max(end - start);
        start = end;
    }
    longest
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
        plan(&applied.splices, &before, buffer.text())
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
