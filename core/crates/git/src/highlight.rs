//! What changed inside a line of a diff that was edited rather than replaced
//! (Swift's `DiffHighlight`, but for its syntax colours, which are the
//! editor's): a run of removed lines paired with the added run after it, and
//! in each pair the part between what the two share at their start and end.
//! Ranges are UTF-16, as the Swift app draws them, and never cut a character.

use std::collections::BTreeMap;

use unicode_segmentation::UnicodeSegmentation;

use crate::diff::{Kind, Line};

/// A removed and an added line sharing less than this (percent of the
/// longer, in characters) were replaced, not edited: no mark.
pub const MIN_SHARED_PERCENT: usize = 40;
/// Lines longer than this (UTF-16) aren't compared: minified code.
pub const MAX_COMPARED_LENGTH: usize = 10_000;

/// A UTF-16 range: where it starts, and how long it is.
pub type Range16 = (usize, usize);

/// The part of each line that changed against its pair, by the line's id;
/// lines with none are left out.
pub fn changed(lines: &[Line]) -> BTreeMap<usize, Range16> {
    let mut changed = BTreeMap::new();
    for (removed, added) in pairs(lines) {
        let (old, new) = (&lines[removed].text, &lines[added].text);
        if utf16(old) > MAX_COMPARED_LENGTH || utf16(new) > MAX_COMPARED_LENGTH {
            continue;
        }
        let Some((old_range, new_range)) = changed_ranges(old, new) else { continue };
        if old_range.1 > 0 {
            changed.insert(lines[removed].id, old_range);
        }
        if new_range.1 > 0 {
            changed.insert(lines[added].id, new_range);
        }
    }
    changed
}

/// The removed and added lines to compare, by index in `lines`: in each
/// hunk, a run of removed lines and the run of added lines right after it,
/// paired in order. What is left of the longer run has no pair.
pub fn pairs(lines: &[Line]) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    let (mut removed, mut added) = (Vec::new(), Vec::new());
    let end_run =
        |pairs: &mut Vec<(usize, usize)>, removed: &mut Vec<usize>, added: &mut Vec<usize>| {
            pairs.extend(removed.iter().copied().zip(added.iter().copied()));
            removed.clear();
            added.clear();
        };
    for (at, line) in lines.iter().enumerate() {
        match line.kind {
            Kind::Removed => {
                // Removals after additions start another change.
                if !added.is_empty() {
                    end_run(&mut pairs, &mut removed, &mut added);
                }
                removed.push(at);
            }
            Kind::Added => added.push(at),
            // "\ No newline at end of file" may sit between the two runs.
            Kind::Meta if line.text.starts_with('\\') => {}
            Kind::Context | Kind::Hunk | Kind::Meta => {
                end_run(&mut pairs, &mut removed, &mut added)
            }
        }
    }
    end_run(&mut pairs, &mut removed, &mut added);
    pairs
}

/// What changed from `old` to `new`, as a UTF-16 range in each: what is left
/// between their common start and common end, counted in characters and
/// compared exactly (é as one scalar or as e and an accent differ). None when
/// nothing changed, or the two share under [`MIN_SHARED_PERCENT`] of the longer.
pub fn changed_ranges(old: &str, new: &str) -> Option<(Range16, Range16)> {
    let a: Vec<&str> = old.graphemes(true).collect();
    let b: Vec<&str> = new.graphemes(true).collect();
    let longest = a.len().max(b.len());
    let mut prefix = 0;
    while prefix < a.len() && prefix < b.len() && a[prefix] == b[prefix] {
        prefix += 1;
    }
    let mut suffix = 0;
    while suffix < a.len() - prefix
        && suffix < b.len() - prefix
        && a[a.len() - 1 - suffix] == b[b.len() - 1 - suffix]
    {
        suffix += 1;
    }
    let shared = prefix + suffix;
    if shared >= longest || shared * 100 < longest * MIN_SHARED_PERCENT {
        return None;
    }
    Some((range(&a, prefix, suffix), range(&b, prefix, suffix)))
}

fn range(characters: &[&str], prefix: usize, suffix: usize) -> Range16 {
    let location = characters[..prefix].iter().map(|it| utf16(it)).sum();
    let length = characters[prefix..characters.len() - suffix].iter().map(|it| utf16(it)).sum();
    (location, length)
}

fn utf16(text: &str) -> usize {
    text.encode_utf16().count()
}
