//! Text as Swift's `String` counts and compares it: by characters (grapheme
//! clusters), a prefix or suffix only at a character's edge, and its two
//! sets of white space.

use unicode_segmentation::UnicodeSegmentation;

/// Swift's `count`: characters, not bytes or scalars.
pub fn count(text: &str) -> usize {
    text.graphemes(true).count()
}

/// Swift's `prefix(n)`: the first `n` characters.
pub fn prefix(text: &str, n: usize) -> &str {
    match text.grapheme_indices(true).nth(n) {
        Some((index, _)) => &text[..index],
        None => text,
    }
}

/// Swift's `suffix(n)`: the last `n` characters.
pub fn suffix(text: &str, n: usize) -> &str {
    if n == 0 {
        return &text[text.len()..];
    }
    match text.grapheme_indices(true).rev().nth(n - 1) {
        Some((index, _)) => &text[index..],
        None => text,
    }
}

/// Whether a character begins at `index` (or the text ends there).
fn is_edge(text: &str, index: usize) -> bool {
    index == 0 || index == text.len() || text.grapheme_indices(true).any(|(at, _)| at == index)
}

/// Swift's `hasPrefix`: `start` ends where one of `text`'s characters does.
pub fn has_prefix(text: &str, start: &str) -> bool {
    text.starts_with(start) && is_edge(text, start.len())
}

/// Swift's `hasSuffix`: `end` begins where one of `text`'s characters does.
pub fn has_suffix(text: &str, end: &str) -> bool {
    text.ends_with(end) && is_edge(text, text.len() - end.len())
}

/// Foundation's `CharacterSet.whitespaces`: a tab and the space separators.
pub fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// `trimmingCharacters(in: .whitespaces)`: newlines stay.
pub fn trim_spaces(text: &str) -> &str {
    text.trim_matches(is_space)
}

/// `trimmingCharacters(in: .whitespacesAndNewlines)`: Unicode's white space.
pub fn trim(text: &str) -> &str {
    text.trim()
}

/// `split(separator: "\n", omittingEmptySubsequences: false)` on a Swift
/// string: by the character `\n`, which a `\r\n` is not — that pair is one
/// character of its own.
pub fn lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let bytes = text.as_bytes();
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' && (index == 0 || bytes[index - 1] != b'\r') {
            lines.push(&text[start..index]);
            start = index + 1;
        }
    }
    lines.push(&text[start..]);
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn characters_not_bytes() {
        assert_eq!(count("e\u{301}x"), 2);
        assert_eq!(prefix("e\u{301}xy", 1), "e\u{301}");
        assert_eq!(suffix("ab👍🏽", 1), "👍🏽");
        assert_eq!(suffix("ab", 0), "");
        assert_eq!(suffix("ab", 9), "ab");
        assert!(!has_prefix("e\u{301}", "e"));
        assert!(has_prefix("abc", ""));
        assert!(!has_suffix("ae\u{301}", "\u{301}"));
        assert_eq!(lines("a\r\nb\nc"), ["a\r\nb", "c"]);
        assert_eq!(lines(""), [""]);
        assert_eq!(trim_spaces("\t a \n"), "a \n");
    }
}
