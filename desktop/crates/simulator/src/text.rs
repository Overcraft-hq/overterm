//! Text as Swift reads it: lengths in characters a person sees as one
//! (`String.count`), and its sets of blanks.

use unicode_segmentation::UnicodeSegmentation;

/// `String.count`: grapheme clusters.
pub(crate) fn count(text: &str) -> usize {
    text.graphemes(true).count()
}

/// `String(text.prefix(n))`: the first `n` grapheme clusters.
pub(crate) fn prefix(text: &str, n: usize) -> &str {
    match text.grapheme_indices(true).nth(n) {
        Some((at, _)) => &text[..at],
        None => text,
    }
}

/// `CharacterSet.whitespaces`: tab and the space separators (Zs).
pub(crate) fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// `Character.isNewline`, for one scalar (`\r\n` is two of them here, and
/// an empty piece between them is passed over by every caller).
pub(crate) fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\u{B}' | '\u{C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// `trimmingCharacters(in: .whitespacesAndNewlines)`: the same set as
/// Unicode's White_Space, which `char::is_whitespace` is.
pub(crate) fn trimmed(text: &str) -> &str {
    text.trim_matches(char::is_whitespace)
}

/// `split(whereSeparator: \.isNewline)`: the lines, none of them empty.
pub(crate) fn lines(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_newline).filter(|it| !it.is_empty())
}

/// `text` cut to `limit` characters, the last of them `…` when it was longer.
pub(crate) fn shortened(text: &str, limit: usize) -> String {
    if count(text) > limit { format!("{}…", prefix(text, limit - 1)) } else { text.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_character_is_what_a_person_sees_as_one() {
        assert_eq!(count("e\u{301}x"), 2);
        assert_eq!(prefix("e\u{301}xy", 1), "e\u{301}");
        assert_eq!(prefix("ab", 5), "ab");
        assert_eq!(shortened("abcd", 3), "ab…");
        assert_eq!(shortened("abc", 3), "abc");
    }
}
