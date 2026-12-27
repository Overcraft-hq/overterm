//! ⌘F's and Go to File's rules (Swift's `FuzzyMatch`, `CheckoutSearch`,
//! `GoToFileQuery`, `PaneTextSearch` and `SpotlightModel`'s pure parts): file
//! names ranked by a fuzzy score, git grep's arguments and what it prints
//! read back, the panes that printed a query, and which rows each scope
//! shows. Running git is the caller's, through `overterm-git`.

pub mod checkout;
pub mod panes;
pub mod spotlight;

use icu_normalizer::DecomposingNormalizerBorrowed;
use unicode_segmentation::UnicodeSegmentation;

/// Subsequence matching with a score (Swift's `FuzzyMatch`): "ncl" finds "New
/// Claude Tab". Higher is better; none, no match. Consecutive letters and
/// letters starting a word count most; among equal matches the shorter wins.
pub fn fuzzy_score(query: &str, candidate: &str) -> Option<i64> {
    let lowered = query.to_lowercase();
    let query: Vec<&str> =
        lowered.graphemes(true).filter(|it| !it.chars().all(char::is_whitespace)).collect();
    if query.is_empty() {
        return Some(0);
    }
    let lowered = candidate.to_lowercase();
    let text: Vec<&str> = lowered.graphemes(true).collect();
    let is_letter = |grapheme: &str| grapheme.chars().next().is_some_and(char::is_alphabetic);
    let mut score: i64 = 0;
    let mut ti = 0;
    let mut previous: Option<usize> = None;
    for q in query {
        let mut found = false;
        while ti < text.len() {
            if text[ti] == q {
                if previous.is_some_and(|it| it + 1 == ti) {
                    score += 5;
                }
                if ti == 0 || !is_letter(text[ti - 1]) {
                    score += 8;
                }
                score += 1;
                previous = Some(ti);
                ti += 1;
                found = true;
                break;
            }
            ti += 1;
        }
        if !found {
            return None;
        }
    }
    Some(score * 100 - text.len() as i64)
}

/// Text as a case- and diacritic-insensitive search compares it.
pub(crate) fn folded(text: &str) -> String {
    let nfd = DecomposingNormalizerBorrowed::new_nfd();
    nfd.normalize(&text.to_lowercase())
        .chars()
        .filter(|c| {
            !matches!(c, '\u{300}'..='\u{36F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
        })
        .collect()
}

/// Foundation's `CharacterSet.whitespaces`.
pub(crate) fn is_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}
