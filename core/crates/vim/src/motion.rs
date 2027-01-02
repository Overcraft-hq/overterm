//! Where a motion goes, and what an operator takes on the way.

use std::ops::Range;

use overterm_text::position;

use crate::command::{Motion, Operator};
use crate::scan::{Class, Text};
use crate::{Do, Pane, Vim};

/// The column `j` and `k` keep to over shorter lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Goal {
    Column(usize),
    /// After `$`: the end of each.
    End,
}

/// How an operator takes the text up to where a motion goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Not the letter there; and an end at a line's start is the end of the
    /// line before ([`exclusive`]).
    Before,
    /// Not the letter there.
    UpTo,
    /// With the letter there.
    Onto,
    Lines,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Landing {
    pub at: usize,
    pub reach: Reach,
    /// It is far: `` `` `` comes back from it.
    pub is_jump: bool,
}

/// What an operator works on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Span {
    Letters(Range<usize>),
    /// From a line to a line, both by number and both with it.
    Lines(usize, usize),
}

fn to(at: usize, reach: Reach) -> Option<Landing> {
    Some(Landing { at, reach, is_jump: false })
}

fn jump(at: usize, reach: Reach) -> Option<Landing> {
    Some(Landing { at, reach, is_jump: true })
}

/// Vim's two rules for a motion that doesn't take its last letter and ends at
/// a line's start: the end goes to the end of the line before; and when only
/// blanks are before its start, whole lines are meant.
pub(crate) fn exclusive(text: &Text, start: usize, end: usize) -> Span {
    let first = text.line(start);
    let last = text.line(end);
    // One that starts at a line's end is there for the line's end.
    let at_end = start == first.text_end && start > first.start;
    if last.start != end || first.start == last.start || at_end {
        return Span::Letters(start..end);
    }
    if start <= text.first_non_blank(first) {
        return Span::Lines(text.number(start), text.number(end) - 1);
    }
    Span::Letters(start..text.line(end - 1).text_end)
}

impl Vim {
    pub(crate) fn column(&self, at: usize, text: &Text, pane: &Pane) -> Goal {
        self.goal.unwrap_or_else(|| Goal::Column(text.column(at, pane.tab_width)))
    }

    pub(crate) fn at_goal(&self, line: usize, goal: Goal, text: &Text, pane: &Pane) -> usize {
        let line = text.numbered(line);
        match goal {
            Goal::Column(column) => text.at_column(line, column, pane.tab_width),
            Goal::End => line.text_end,
        }
    }

    /// Where `motion` goes from `from`, or None when it doesn't: Vim's beep.
    /// What an operator would do on the way is asked with `operator`, since
    /// some motions stop elsewhere for one.
    pub(crate) fn land(
        &mut self,
        motion: &Motion,
        from: usize,
        count: Option<usize>,
        operator: Option<Operator>,
        text: &Text,
        pane: &Pane,
    ) -> Option<Landing> {
        let times = count.unwrap_or(1).max(1);
        let line = text.line(from);
        let vertical = |down: bool, lines: usize| {
            let line = text.number(from);
            let line = if down { text.down(line, lines) } else { text.up(line, lines) }?;
            to(self.at_goal(line, self.column(from, text, pane), text, pane), Reach::Lines)
        };
        let first_of = |line: usize| text.first_non_blank(text.numbered(line));
        let moved = |at: usize, reach| (at != from).then_some(()).and_then(|()| to(at, reach));
        match motion {
            Motion::Left { wraps } => {
                let mut at = from;
                for _ in 0..times {
                    let start = text.line(at).start;
                    if at > start {
                        at = text.previous(at);
                    } else if *wraps && start > 0 {
                        // The line's end counts as a letter for an operator.
                        at = text.previous(at);
                        at = if operator.is_some() { at } else { text.cursor(at) };
                    } else {
                        break;
                    }
                }
                // `>h` does its part where there is nothing before, too.
                if operator.is_some() { to(at, Reach::Before) } else { moved(at, Reach::Before) }
            }
            Motion::Right { wraps } => {
                let mut at = from;
                for _ in 0..times {
                    let line = text.line(at);
                    let next = if at < line.text_end { text.next(at) } else { line.end };
                    let stays = next == at || (next >= line.text_end && operator.is_none());
                    if at < line.text_end && !(stays && operator.is_none()) {
                        at = next;
                    } else if *wraps && line.has_ending() {
                        at = line.end;
                    } else {
                        break;
                    }
                }
                moved(at, Reach::Before)
            }
            Motion::Down => vertical(true, times),
            Motion::Up => vertical(false, times),
            Motion::HalfPage { down } | Motion::Page { down } => {
                let line = text.number(from);
                let lines = page(motion, count, pane);
                let line = if *down { text.down(line, lines) } else { text.up(line, lines) }?;
                to(first_of(line), Reach::Lines)
            }
            Motion::NextLine => to(first_of(text.down(text.number(from), times)?), Reach::Lines),
            Motion::PreviousLine => to(first_of(text.up(text.number(from), times)?), Reach::Lines),
            Motion::ThisLine => {
                to(first_of(text.down(text.number(from), times - 1)?), Reach::Lines)
            }
            Motion::Word { big } => {
                if operator == Some(Operator::Change) && text.class(from, *big) != Class::Blank {
                    return to(change_word(from, times, *big, text), Reach::Onto);
                }
                let (mut at, mut last) = (from, from);
                for _ in 0..times {
                    last = at;
                    at = text.word(at, *big);
                    if at >= text.len() {
                        break;
                    }
                }
                if operator.is_some() {
                    // The last word on a line ends with it, and an empty line
                    // is all of its word.
                    let line = text.line(last);
                    if line.start == line.text_end {
                        at = line.end;
                    } else if last < line.text_end && line.text_end < at {
                        at = line.text_end;
                    }
                }
                if operator == Some(Operator::Change) {
                    // On an empty line too, the text's last one.
                    return to(at, Reach::Before);
                }
                moved(at, Reach::Before)
            }
            Motion::WordEnd { big } => {
                let mut at = from;
                for _ in 0..times {
                    at = text.word_end(at, *big);
                    if at >= text.len() {
                        at = text.cursor(at);
                        break;
                    }
                }
                // Nowhere to go, an operator still has this letter.
                (at != from || operator.is_some()).then_some(())?;
                to(at, Reach::Onto)
            }
            Motion::WordBack { big } | Motion::WordEndBack { big } => {
                let ends = matches!(motion, Motion::WordEndBack { .. });
                let mut at = from;
                for _ in 0..times {
                    if at == 0 {
                        break;
                    }
                    at = if ends { text.word_end_back(at, *big) } else { text.word_back(at, *big) };
                }
                moved(at, if ends { Reach::Onto } else { Reach::Before })
            }
            Motion::LineStart => to(line.start, Reach::UpTo),
            Motion::FirstNonBlank => to(text.first_non_blank(line), Reach::UpTo),
            Motion::LineEnd => {
                let line = text.down(text.number(from), times - 1)?;
                to(text.numbered(line).text_end, Reach::UpTo)
            }
            Motion::LastNonBlank => {
                let line = text.numbered(text.down(text.number(from), times - 1)?);
                let end = text.back_over_blanks(line.text_end, line.start);
                to(if end > line.start { text.previous(end) } else { line.start }, Reach::Onto)
            }
            Motion::Column => {
                let at = text.at_column(line, times - 1, pane.tab_width);
                to(if operator.is_some() { text.cursor(at) } else { at }, Reach::UpTo)
            }
            Motion::TextStart | Motion::TextEnd => {
                let last = text.lines() - 1;
                let to_end = *motion == Motion::TextEnd;
                let line = count.map_or(if to_end { last } else { 0 }, |line| (line - 1).min(last));
                jump(first_of(line), Reach::Lines)
            }
            Motion::Find { letter, forward, till } => {
                self.memory.kept().find = Some((letter.clone(), *forward, *till));
                find(letter, *forward, *till, times, from, false, text)
            }
            Motion::FindAgain { back } => {
                let (letter, forward, till) = self.memory.kept().find.clone()?;
                find(&letter, forward != *back, till, times, from, times == 1, text)
            }
            Motion::Match => {
                if let Some(percent) = count {
                    let lines = text.lines();
                    let line = (percent <= 100).then(|| (percent * lines).div_ceil(100))?;
                    return jump(first_of(line - 1), Reach::Lines);
                }
                let is_bracket = |at: &usize| {
                    matches!(text.byte(*at), Some(b'(' | b')' | b'[' | b']' | b'{' | b'}'))
                };
                let at = (from..line.text_end).find(is_bracket)?;
                jump(text.other_bracket(at)?, Reach::Onto)
            }
            Motion::Paragraph | Motion::ParagraphBack => {
                let mut at = line.start;
                for left in (0..times).rev() {
                    let next = if *motion == Motion::Paragraph {
                        text.paragraph_end(at)
                    } else {
                        text.paragraph_start(at)
                    };
                    at = match next {
                        Ok(at) => at,
                        // The text's end is as good as an empty line, once.
                        Err(end) if left == 0 && end != from => end,
                        Err(_) => return None,
                    };
                }
                jump(at, Reach::Before)
            }
            Motion::ScreenTop | Motion::ScreenMiddle | Motion::ScreenBottom => {
                let last = text.lines() - 1;
                let bottom = pane.screen.end.saturating_sub(1).min(last);
                let top = pane.screen.start.min(bottom);
                jump(
                    first_of(match motion {
                        Motion::ScreenTop => (top + times - 1).min(bottom),
                        Motion::ScreenMiddle => top + (bottom - top) / 2,
                        _ => bottom.saturating_sub(times - 1).max(top),
                    }),
                    Reach::Lines,
                )
            }
            Motion::Found { back } => {
                let Some(search) = self.memory.kept().search.clone() else {
                    self.say("No previous search");
                    return None;
                };
                // Marked again, if `:noh` took the marks away.
                self.todo.push(Do::Highlight(Some(search.query.clone())));
                let forward = search.forward != *back;
                let mut at = self.found(&search, from, times, forward, text)?;
                if operator.is_none() && at != from && text.cursor(at) == from {
                    // Found past the line's last letter, where the cursor is
                    // for it already: the one after.
                    at = self.found(&search, at, 1, forward, text)?;
                }
                jump(at, Reach::Before)
            }
            Motion::WordUnder { forward } => {
                let (word, start) = word_under(from, text)?;
                let search = crate::search::Search::word(&word, *forward);
                self.look_for(search.clone());
                jump(self.found(&search, start, times, *forward, text)?, Reach::Before)
            }
            Motion::Mark { name, lines } => {
                let Some(at) = self.mark(*name) else {
                    self.say("Mark not set");
                    return None;
                };
                let at = position::from_point(text.rope, at);
                if *lines {
                    return jump(text.first_non_blank(text.line(at)), Reach::Lines);
                }
                jump(text.cursor(at), Reach::Before)
            }
        }
    }
}

/// The lines `^D` and `^F` go by. Two lines of a page stay on the screen.
pub(crate) fn page(motion: &Motion, count: Option<usize>, pane: &Pane) -> usize {
    let lines = pane.screen.len();
    match motion {
        Motion::HalfPage { .. } => count.unwrap_or(lines / 2).max(1),
        _ => lines.saturating_sub(2).max(1).saturating_mul(count.unwrap_or(1).max(1)),
    }
}

/// `cw` is `ce`, but on a word's last letter it stays there.
fn change_word(from: usize, times: usize, big: bool, text: &Text) -> usize {
    let mut at = from;
    for time in 0..times {
        let next = text.next(at);
        let at_end = next >= text.len() || text.class(next, big) != text.class(at, big);
        if time > 0 || !at_end {
            let end = text.word_end(at, big);
            if end >= text.len() {
                return text.cursor(end);
            }
            at = end;
        }
    }
    at
}

/// `again`: `;` after `t` would find the letter it stopped before.
fn find(
    letter: &str,
    forward: bool,
    till: bool,
    times: usize,
    from: usize,
    again: bool,
    text: &Text,
) -> Option<Landing> {
    let line = text.line(from);
    let mut at = from;
    let mut skips = again && till;
    for _ in 0..times {
        loop {
            if forward {
                at = text.next(at);
                (at < line.text_end).then_some(())?;
            } else {
                (at > line.start).then_some(())?;
                at = text.previous(at);
            }
            let is_first = std::mem::take(&mut skips);
            if text.is(at, letter) && !is_first {
                break;
            }
        }
    }
    if !forward {
        return to(if till { text.next(at) } else { at }, Reach::Before);
    }
    to(if till { text.previous(at) } else { at }, Reach::Onto)
}

/// The word at the cursor or after it on the line, and where it starts; with
/// none, what isn't blank there.
fn word_under(from: usize, text: &Text) -> Option<(String, usize)> {
    let line = text.line(from);
    let first = |is: &dyn Fn(Class) -> bool| {
        let mut at = from;
        while at < line.text_end {
            if is(text.class(at, false)) {
                return Some(at);
            }
            at = text.next(at);
        }
        None
    };
    let is_word = |class| !matches!(class, Class::Blank | Class::Punctuation);
    let at = first(&is_word).or_else(|| first(&|class| class == Class::Punctuation))?;
    let start = text.run_start(at, line.start, text.class(at, false), false);
    Some((text.string(start..text.run_end(start, line.text_end, false)), start))
}
