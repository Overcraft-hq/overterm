//! What completion and the lists rank by, as fzf and Zed do: the letters
//! typed, in their order anywhere in a candidate, whatever their case, scored
//! by where they are. At the start, after `_ - . /` or a space, on a hump of
//! camelCase and one after another they say more; what lies between them takes
//! some off. And the words of a text, and what a snippet comes to.

use std::collections::HashSet;
use std::ops::Range;

use overterm_text::{Rope, position};

const MATCH: i32 = 16;
const GAP_START: i32 = -3;
const GAP_EXTENSION: i32 = -1;
/// At the start, or after a space.
const AFTER_WHITE: i32 = 10;
/// After a path's separator.
const AFTER_DELIMITER: i32 = 9;
/// After other punctuation, or on it.
const AFTER_SIGN: i32 = 8;
/// A hump of camelCase, or a digit after a letter.
const HUMP: i32 = 7;
/// What each letter of a run has at least.
const RUN: i32 = 4;
/// Where a match starts says the most about it.
const FIRST_TIMES: i32 = 2;
/// Typed in the candidate's own case.
const CASE: i32 = 1;
/// Taken off for what a candidate is longer by, one for each letter.
const MOST_FOR_LENGTH: usize = 10;

/// In characters. More isn't worth what it costs.
const LONGEST_CANDIDATE: usize = 1024;
pub(crate) const LONGEST_QUERY: usize = 128;

/// No way to it.
const NONE: i32 = i32::MIN / 2;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    White,
    Delimiter,
    Sign,
    Lower,
    Upper,
    Number,
}

impl Class {
    fn of(char: char) -> Self {
        match char {
            ' ' | '\t' | '\n' | '\r' => Self::White,
            '/' | '\\' => Self::Delimiter,
            '0'..='9' => Self::Number,
            'a'..='z' => Self::Lower,
            'A'..='Z' => Self::Upper,
            _ if char.is_ascii() => Self::Sign,
            _ if char.is_uppercase() => Self::Upper,
            _ if char.is_alphabetic() => Self::Lower,
            _ if char.is_numeric() => Self::Number,
            _ if char.is_whitespace() => Self::White,
            _ => Self::Sign,
        }
    }

    /// What a letter of this class has for coming after `previous`.
    fn bonus(self, previous: Self) -> i32 {
        match (previous, self) {
            (_, Self::White) => AFTER_WHITE,
            (_, Self::Delimiter | Self::Sign) => AFTER_SIGN,
            (Self::White, _) => AFTER_WHITE,
            (Self::Delimiter, _) => AFTER_DELIMITER,
            (Self::Sign, _) => AFTER_SIGN,
            (Self::Lower, Self::Upper) | (Self::Lower | Self::Upper, Self::Number) => HUMP,
            _ => 0,
        }
    }
}

fn lower(char: char) -> char {
    if char.is_ascii() {
        return char.to_ascii_lowercase();
    }
    // `İ` becomes an `i` and a dot over it: the `i` is what is typed.
    char.to_lowercase().next().unwrap_or(char)
}

/// The best way to one letter of the query at one of the candidate's.
#[derive(Clone, Copy)]
struct Step {
    /// With the query so far matched, its last letter here.
    here: i32,
    /// The bonus the run it is in began with.
    run: i32,
    /// The one before it is matched right before.
    is_run: bool,
    /// With the query so far matched before here, and this letter passed over.
    past: i32,
    /// Where its last letter is then.
    from: usize,
}

const NOWHERE: Step = Step { here: NONE, run: 0, is_run: false, past: NONE, from: 0 };

/// One query against many candidates: it keeps its room between them.
#[derive(Default)]
pub(crate) struct Matcher {
    query: Vec<(char, char)>,
    candidate: Vec<(char, char)>,
    bonus: Vec<i32>,
    steps: Vec<Step>,
}

impl Matcher {
    pub fn new(query: &str) -> Self {
        let query = query.chars().map(|char| (char, lower(char))).collect();
        Self { query, ..Self::default() }
    }

    /// How well `candidate` matches, more being better; None when it doesn't.
    /// Nothing typed matches everything.
    pub fn score(&mut self, candidate: &str) -> Option<i32> {
        self.end(candidate).map(|(score, _)| score)
    }

    /// The same, and which bytes of `candidate` were matched.
    pub fn matched(&mut self, candidate: &str) -> Option<(i32, Vec<Range<usize>>)> {
        let (score, mut at) = self.end(candidate)?;
        let (rows, columns) = (self.query.len(), self.candidate.len());
        let mut found = vec![0; rows];
        for row in (0..rows).rev() {
            found[row] = at;
            if row > 0 {
                let is_run = self.steps[row * columns + at].is_run;
                at = if is_run { at - 1 } else { self.steps[(row - 1) * columns + at - 1].from };
            }
        }
        let mut places: Vec<Range<usize>> = Vec::new();
        let mut found = found.into_iter().peekable();
        for (index, (byte, char)) in candidate.char_indices().enumerate() {
            if found.next_if_eq(&index).is_some() {
                let end = byte + char.len_utf8();
                match places.last_mut() {
                    Some(last) if last.end == byte => last.end = end,
                    _ => places.push(byte..end),
                }
            }
        }
        Some((score, places))
    }

    /// The best score, and the letter of the candidate it ends at.
    fn end(&mut self, candidate: &str) -> Option<(i32, usize)> {
        let rows = self.query.len();
        self.candidate.clear();
        if rows == 0 {
            return Some((0, 0));
        }
        if rows > LONGEST_QUERY || candidate.len() > 4 * LONGEST_CANDIDATE {
            return None;
        }
        // Most candidates don't have the letters at all.
        let mut left = self.query.iter().peekable();
        for char in candidate.chars() {
            let small = lower(char);
            left.next_if(|(_, wanted)| *wanted == small);
            self.candidate.push((char, small));
        }
        let columns = self.candidate.len();
        if left.peek().is_some() || columns > LONGEST_CANDIDATE {
            return None;
        }

        self.bonus.clear();
        let mut previous = Class::White;
        for (char, _) in &self.candidate {
            let class = Class::of(*char);
            self.bonus.push(class.bonus(previous));
            previous = class;
        }

        self.steps.clear();
        self.steps.resize(rows * columns, NOWHERE);
        for (row, (typed, wanted)) in self.query.iter().enumerate() {
            let (above, steps) = self.steps.split_at_mut(row * columns);
            let above = &above[row.saturating_sub(1) * columns..];
            for column in 0..columns {
                let mut step = NOWHERE;
                if let Some(before) = column.checked_sub(1).map(|before| steps[before]) {
                    let opened = if before.here > NONE { before.here + GAP_START } else { NONE };
                    let wider = if before.past > NONE { before.past + GAP_EXTENSION } else { NONE };
                    if opened >= wider && opened > NONE {
                        (step.past, step.from) = (opened, column - 1);
                    } else if wider > NONE {
                        (step.past, step.from) = (wider, before.from);
                    }
                }
                let (char, small) = self.candidate[column];
                if small == *wanted {
                    let bonus = self.bonus[column];
                    let this = MATCH + if char == *typed { CASE } else { 0 };
                    if row == 0 {
                        (step.here, step.run) = (this + bonus * FIRST_TIMES, bonus);
                    } else if let Some(before) = column.checked_sub(1).map(|before| above[before]) {
                        if before.here > NONE {
                            step.here = before.here + this + bonus.max(before.run).max(RUN);
                            (step.run, step.is_run) = (before.run, true);
                        }
                        if before.past > NONE && before.past + this + bonus > step.here {
                            step.here = before.past + this + bonus;
                            (step.run, step.is_run) = (bonus, false);
                        }
                    }
                }
                steps[column] = step;
            }
        }
        let last = &self.steps[(rows - 1) * columns..];
        let mut end = 0;
        for (column, step) in last.iter().enumerate() {
            if step.here > last[end].here {
                end = column;
            }
        }
        let longer = (columns - rows).min(MOST_FOR_LENGTH) as i32;
        (last[end].here > NONE).then(|| (last[end].here - longer, end))
    }
}

/// Of a name in any language, `$` with them.
pub(crate) fn is_name(char: char) -> bool {
    char == '_' || char == '$' || char.is_alphanumeric()
}

/// Goes with the letter before it: an accent of its own.
fn is_mark(char: char) -> bool {
    matches!(char, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}'
        | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

/// The most words taken from a text, and how much of it is read for them.
const MOST_WORDS: usize = 5_000;
const READ: usize = 1 << 20;

/// The words of a text to complete with: names of three letters or more, each
/// once, the nearest to `caret` first, without the one the caret is at. Of a
/// long text only what is around the caret is read.
pub(crate) fn words(text: &Rope, caret: usize) -> Vec<String> {
    let start = caret.saturating_sub(READ / 2);
    let end = (start + READ).min(text.len());
    let start = position::clamp(text, end.saturating_sub(READ));
    let end = position::clamp(text, end);
    let read = text.slice(start..end).to_string();
    let caret = caret - start;

    let (mut before, mut after) = (Vec::new(), Vec::new());
    let mut take = |word: Range<usize>| {
        let letters = &read[word.clone()];
        // One the edge of what is read goes through isn't whole.
        let is_cut = (word.start == 0 && start > 0) || (word.end == read.len() && end < text.len());
        if is_cut || letters.starts_with(|char: char| char.is_ascii_digit()) {
            return;
        }
        if letters.chars().nth(2).is_none() {
            return;
        }
        if word.end < caret {
            before.push(word);
        } else if word.start > caret {
            after.push(word);
        }
    };
    let mut word = None;
    for (at, char) in read.char_indices() {
        if is_name(char) || is_mark(char) {
            word.get_or_insert(at);
        } else if let Some(start) = word.take() {
            take(start..at);
        }
    }
    if let Some(start) = word {
        take(start..read.len());
    }

    let (mut before, mut after) =
        (before.into_iter().rev().peekable(), after.into_iter().peekable());
    let (mut words, mut seen) = (Vec::new(), HashSet::new());
    while words.len() < MOST_WORDS {
        let next = match (before.peek(), after.peek()) {
            (Some(back), Some(forth)) if forth.start - caret < caret - back.end => after.next(),
            (Some(_), _) => before.next(),
            (None, _) => after.next(),
        };
        let Some(word) = next else { break };
        let word = &read[word];
        if seen.insert(word) {
            words.push(word.to_owned());
        }
    }
    words
}

/// Deeper than this a snippet's defaults are taken as they are written.
const NESTED: usize = 16;

/// A snippet as plain text: its places have their defaults, and where the
/// caret goes, `$0`, or else the first place. None: after it.
pub(crate) fn expand(snippet: &str) -> (String, Option<usize>) {
    let mut out = String::new();
    let (first, last) = expand_into(snippet, NESTED, &mut out);
    (out, last.or(first))
}

fn expand_into(snippet: &str, depth: usize, out: &mut String) -> (Option<usize>, Option<usize>) {
    let (mut first, mut last) = (None, None);
    let mut rest = snippet;
    while let Some(char) = rest.chars().next() {
        let after = &rest[char.len_utf8()..];
        if char == '\\'
            && let Some(escaped) = after.chars().next()
        {
            out.push(escaped);
            rest = &after[escaped.len_utf8()..];
            continue;
        }
        let is_braced = after.starts_with('{');
        let digits = if is_braced { &after[1..] } else { after };
        let count = digits.bytes().take_while(u8::is_ascii_digit).count();
        if char != '$' || count == 0 {
            out.push(char);
            rest = after;
            continue;
        }
        let stop = if &digits[..count] == "0" { &mut last } else { &mut first };
        if &digits[..count] == "0" {
            *stop = Some(out.len());
        } else {
            stop.get_or_insert(out.len());
        }
        rest = &digits[count..];
        if !is_braced {
            continue;
        }
        if let Some(default) = rest.strip_prefix(':') {
            let end = closing(default);
            if depth > 0 {
                expand_into(&default[..end], depth - 1, out);
            } else {
                out.push_str(&default[..end]);
            }
            rest = default.get(end + 1..).unwrap_or_default();
            continue;
        }
        if let Some(choices) = rest.strip_prefix('|') {
            out.push_str(choices.split([',', '|']).next().unwrap_or_default());
        }
        rest = rest.split_once('}').map_or("", |(_, rest)| rest);
    }
    (first, last)
}

/// Where the brace that is open ends.
fn closing(text: &str) -> usize {
    let mut depth = 1;
    for (at, byte) in text.bytes().enumerate() {
        match byte {
            b'{' => depth += 1,
            b'}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return at;
        }
    }
    text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(candidate: &str, query: &str) -> Option<i32> {
        Matcher::new(query).score(candidate)
    }

    /// The letters that were matched, by their places.
    fn letters(candidate: &str, query: &str) -> Option<Vec<usize>> {
        let (_, places) = Matcher::new(query).matched(candidate)?;
        Some(places.into_iter().flatten().collect())
    }

    #[track_caller]
    fn ranks(query: &str, best_first: &[&str]) {
        let mut matcher = Matcher::new(query);
        let mut ranked = best_first.to_vec();
        ranked.reverse();
        ranked.sort_by_key(|one| std::cmp::Reverse(matcher.score(one)));
        assert_eq!(ranked, best_first, "{query}");
    }

    /// The Swift app's own cases.
    #[test]
    fn letters_in_their_order() {
        assert_eq!(score("goToLine", "xyz"), None);
        assert_eq!(score("ab", "abc"), None);
        assert_eq!(score("abc", "cb"), None);
        assert_eq!(score("anything", ""), Some(0));
        assert_eq!(letters("goToLine", "gtl"), Some(vec![0, 2, 4]));
        assert_eq!(letters("GOTOLINE", "gtl"), Some(vec![0, 2, 4]));
        assert_eq!(letters("get_user_name", "gun"), Some(vec![0, 4, 9]));
        assert_eq!(letters("😀ab", "ab"), Some(vec![4, 5]));
        assert_eq!(letters("İstanbul", "ist"), Some(vec![0, 1, 2, 3]));
        assert!(score("Şehir", "şeh").is_some());
    }

    #[test]
    fn the_best_is_first() {
        ranks("gtl", &["goToLine", "getTitleLabel", "gotoline"]);
        ranks("con", &["console", "constructor", "reconnect"]);
        ranks("fb", &["fooBar", "fab"]);
        ranks("main", &["main.swift", "Sources/main.swift", "domain.swift"]);
        ranks("gu", &["get_user", "gaugeUnit"]);
        // The case typed wins between two, then the shorter.
        ranks("Foo", &["Foo", "foo"]);
        ranks("abc", &["abc", "abcdef", "abcdefghijkl"]);
        // A run is more than letters here and there.
        ranks("line", &["lineNumber", "lastInputEvent"]);
    }

    /// What the Swift app's matcher gives, by its rules: 16 a letter, 10 twice
    /// for the first, 7 on a hump, 3 for each letter passed over, 1 a letter
    /// in its case, 1 off for each letter more.
    #[test]
    fn scores_by_hand() {
        assert_eq!(score("a", "a"), Some(16 + 20 + 1));
        assert_eq!(score("ab", "ab"), Some(37 + 16 + 10 + 1));
        assert_eq!(score("aB", "ab"), Some(37 + 16 + 10));
        assert_eq!(score("axB", "ab"), Some(37 - 3 + 16 + 7 - 1));
        assert_eq!(score("axxB", "ab"), Some(37 - 3 - 1 + 16 + 7 - 2));
        assert_eq!(score("ba", "a"), Some(16 + 1 - 1));
    }

    #[test]
    fn a_long_one_isnt_looked_at() {
        assert_eq!(score(&"a".repeat(LONGEST_CANDIDATE + 1), "a"), None);
        assert!(score(&"a".repeat(LONGEST_CANDIDATE), "a").is_some());
        let query = "a".repeat(LONGEST_QUERY + 1);
        assert_eq!(score(&query, &query), None);
    }

    /// The words near `|`.
    fn near(marked: &str) -> Vec<String> {
        let caret = marked.find('|').unwrap();
        words(&Rope::from_str(&marked.replacen('|', "", 1)), caret)
    }

    #[test]
    fn a_texts_words_the_nearest_first() {
        assert_eq!(
            near("alpha beta gam| delta epsilon beta"),
            ["delta", "beta", "epsilon", "alpha"]
        );
        let mut found = near("ab 12abc snake_case $scope|\n😀 şeyler değişken x1y2 abc-def a.b.c");
        found.sort_unstable();
        assert_eq!(found, ["abc", "def", "değişken", "snake_case", "x1y2", "şeyler"]);
        assert_eq!(near("|"), [""; 0]);
        assert_eq!(near("word|"), [""; 0]);
        assert_eq!(near("| cafe\u{301} e\u{301}\u{301}"), ["cafe\u{301}", "e\u{301}\u{301}"]);
    }

    #[test]
    fn of_a_long_text_what_is_near() {
        let all: Vec<_> = (0..200_000).map(|index| format!("name{index}")).collect();
        let text = Rope::from_str(&all.join(" "));
        let found = words(&text, text.len() / 2);
        assert_eq!(found.len(), MOST_WORDS);
        // A word the edge of what is read goes through is no word.
        let long = format!("{} here", "x".repeat(2 * READ));
        assert_eq!(words(&Rope::from_str(&long), long.len()), [""; 0]);
    }

    #[test]
    fn a_snippet_is_text_and_a_place_in_it() {
        let expanded = |snippet: &str| {
            let (text, at) = expand(snippet);
            let at = at.unwrap_or(text.len());
            format!("{}|{}", &text[..at], &text[at..])
        };
        assert_eq!(expanded("plain"), "plain|");
        assert_eq!(expanded("f($1)$0"), "f()|");
        assert_eq!(expanded("f($1, $2)"), "f(|, )");
        assert_eq!(expanded("f(${1:name}, ${2:of})"), "f(|name, of)");
        assert_eq!(expanded("if ${1:a} {\n\t$0\n}"), "if a {\n\t|\n}");
        assert_eq!(expanded("${1:f(${2:{x}})} end"), "|f({x}) end");
        assert_eq!(expanded("${1|one,two|} ${2} $$ $x \\$1 \\}"), "|one  $$ $x $1 }");
        assert_eq!(expanded("şş ${0:ğ}"), "şş |ğ");
        assert_eq!(expanded("${1:open"), "|open");
        assert_eq!(expanded("${1"), "|");
        assert_eq!(expanded("${name} $"), "${name} $|");
        let deep = "${1:".repeat(10_000);
        assert!(expand(&deep).0.len() < deep.len());
    }
}
