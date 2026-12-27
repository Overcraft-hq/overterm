//! A word on a line that is typed into a terminal.

use std::fmt::Write;

/// `word` as zsh and bash read it back: as it is, where it has only what means
/// nothing to them, or in single quotes. PowerShell reads both the same, but for
/// a quote within the word.
///
/// Whoever named a context or a folder chose its characters. A line is typed, not
/// pasted: a terminal takes a `^U` in it as "forget what was typed", and what
/// comes after stands outside of the quotes. So a character that may act on the
/// line or hide in it is written as an escape (`$'…'`). A shell that doesn't know
/// those runs something wrong, and nothing of the word's.
pub fn quoted(word: &str) -> String {
    let is_plain = |c: char| c.is_ascii_alphanumeric() || "@%+=:,./-_".contains(c);
    // Not a list of those that do act: Unicode has more of them each year.
    let is_harmless = |c: char| c == ' ' || c.is_ascii_graphic() || c.is_alphanumeric();
    // zsh reads `=name` as where that program is.
    if !word.is_empty() && !word.starts_with('=') && word.chars().all(is_plain) {
        return word.to_owned();
    }
    if word.chars().all(is_harmless) {
        return format!("'{}'", word.replace('\'', r"'\''"));
    }
    let mut out = String::from("$'");
    for c in word.chars() {
        let written = match c {
            '\\' | '\'' => write!(out, "\\{c}"),
            _ if is_harmless(c) => write!(out, "{c}"),
            _ if c.is_ascii() => write!(out, "\\x{:02X}", u32::from(c)),
            _ if u32::from(c) < 0x1_0000 => write!(out, "\\u{:04X}", u32::from(c)),
            _ => write!(out, "\\U{:08X}", u32::from(c)),
        };
        debug_assert!(written.is_ok(), "a String takes everything");
    }
    out + "'"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_is_quoted_only_where_it_has_to_be() {
        for (word, is) in [
            ("dev", "dev"),
            ("arn:aws:eks:x:1:cluster/a-b_c@d", "arn:aws:eks:x:1:cluster/a-b_c@d"),
            ("", "''"),
            ("=ls", "'=ls'"),
            ("my profile", "'my profile'"),
            ("it's", r"'it'\''s'"),
            ("$(id)`id`;&|<>*?~!#", "'$(id)`id`;&|<>*?~!#'"),
            ("üretim", "'üretim'"),
            (r"a\b", r"'a\b'"),
        ] {
            assert_eq!(quoted(word), is);
        }
    }

    #[test]
    fn what_acts_on_a_line_is_never_on_it() {
        for (word, is) in [
            ("a\u{15}b", r"$'a\x15b'"),
            ("a\nb", r"$'a\x0Ab'"),
            ("a\x7f", r"$'a\x7F'"),
            ("\u{1b}[31m'x\\", r"$'\x1B[31m\'x\\'"),
            ("a\u{85}", r"$'a\u0085'"),
            ("a\u{202e}b", r"$'a\u202Eb'"),
            ("a\u{2028}b", r"$'a\u2028b'"),
            ("a\u{e0041}ü", r"$'a\U000E0041ü'"),
        ] {
            assert_eq!(quoted(word), is);
        }
    }
}
