//! `/`, `n` and `*`: the next match, or the one a count says.

use overterm_text::{Cancel, Finder, Line, Query, Rope, position};

use crate::scan::Text;
use crate::{Do, Vim};

/// How far back a search looks first; four times as far each time after.
const NEAR: usize = 1 << 16;
/// How far past where it stops looking back a match may go on.
const PAST: usize = 1 << 12;

/// The last search.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Search {
    pub query: Query,
    pub forward: bool,
}

impl Search {
    /// What is typed after `/`. A capital in it makes case count.
    pub fn typed(pattern: &str, forward: bool) -> Self {
        let mut escaped = false;
        let has_capital = pattern.chars().any(|char| {
            let is_escape = std::mem::take(&mut escaped);
            escaped = char == '\\' && !is_escape;
            // `\S` is a class, not an S.
            !is_escape && char.is_uppercase()
        });
        Self::new(pattern, has_capital, forward)
    }

    pub fn new(pattern: &str, match_case: bool, forward: bool) -> Self {
        let text = pattern.to_owned();
        Self { query: Query { text, regex: true, match_case, whole_word: false }, forward }
    }

    /// `*`: this word and no longer one, as it is written.
    pub fn word(word: &str, forward: bool) -> Self {
        let is_word = |char: char| char == '_' || char.is_alphanumeric();
        let whole_word = word.chars().any(is_word);
        let mut text = String::new();
        for char in word.chars() {
            if char.is_ascii_punctuation() && char != '_' {
                text.push('\\');
            }
            text.push(char);
        }
        Self { query: Query { text, regex: true, match_case: true, whole_word }, forward }
    }
}

impl Vim {
    /// The search `n` goes on with, and what the pane marks.
    pub(crate) fn look_for(&mut self, search: Search) {
        self.todo.push(Do::Highlight(Some(search.query.clone())));
        self.memory.kept().search = Some(search);
    }

    /// Where the `times`th match from `from` starts, around the text's end.
    pub(crate) fn found(
        &mut self,
        search: &Search,
        from: usize,
        times: usize,
        forward: bool,
        text: &Text,
    ) -> Option<usize> {
        let finder = finder(&search.query)?;
        let found = if forward {
            ahead(&finder, text.rope, text.next(from), times)
        } else {
            behind(&finder, text.rope, from, times)
        };
        if found.is_none() {
            self.say(format!("Pattern not found: {}", search.query.text));
        }
        // It may begin with a letter's accent, or the `\n` of a `\r\n`.
        found.map(|at| text.letter(at))
    }
}

/// A pattern that isn't one is looked for as it is written: `/o(b` finds it.
pub(crate) fn finder(query: &Query) -> Option<Finder> {
    Finder::new(query)
        .or_else(|_| Finder::new(&Query { regex: false, ..query.clone() }))
        .ok()
        .flatten()
}

fn ahead(finder: &Finder, text: &Rope, from: usize, times: usize) -> Option<usize> {
    let mut left = times;
    let nth = |from: usize, left: &mut usize| {
        let mut found = None;
        finder.visit(text, from..text.len(), &Cancel::default(), |place| {
            *left -= 1;
            found = (*left == 0).then_some(place.start);
            found.is_none()
        });
        found
    };
    nth(from, &mut left).or_else(|| {
        let before = left;
        nth(0, &mut left).or_else(|| {
            // Around once: how many there are, and so which one is meant.
            let all = before - left;
            left = left.checked_sub(1)?.checked_rem(all)? + 1;
            nth(0, &mut left)
        })
    })
}

fn behind(finder: &Finder, text: &Rope, from: usize, times: usize) -> Option<usize> {
    let end = text.len() + 1;
    nth_behind(finder, text, from, times)
        .or_else(|left| {
            nth_behind(finder, text, end, left).or_else(|rest| {
                let left = (rest - 1).checked_rem(left - rest).ok_or(0usize)? + 1;
                nth_behind(finder, text, end, left)
            })
        })
        .ok()
}

/// The `left`th match that starts before `end`, counted back from it, or how
/// many are left to count.
fn nth_behind(finder: &Finder, text: &Rope, end: usize, left: usize) -> Result<usize, usize> {
    let (mut end, mut left, mut size) = (end, left, NEAR);
    loop {
        let start = position::line_start(text, position::line(text, end.saturating_sub(size)));
        let stop = Line::at(text, end.saturating_add(PAST)).end;
        let mut found = Vec::new();
        finder.visit(text, start..stop, &Cancel::default(), |place| {
            let is_before = place.start < end;
            if is_before {
                found.push(place.start);
            }
            is_before
        });
        if let Some(nth) = found.len().checked_sub(left) {
            return Ok(found[nth]);
        }
        left -= found.len();
        if start == 0 {
            return Err(left);
        }
        end = start;
        size = size.saturating_mul(4);
    }
}
