//! A text as it may be drawn or given to somebody: on one line, with nothing in
//! it that can't be seen.

use std::borrow::Cow;
use std::fmt::Write;

/// How long a value is where many are listed.
pub const SHORT: usize = 200;

/// `text` with every character that shows nothing, or that turns the direction
/// of what follows, written as its number. The key of a `for_each` may hold
/// anything.
pub fn escaped(text: &str) -> Cow<'_, str> {
    if !text.contains(is_unseen) {
        return text.into();
    }
    let mut out = String::with_capacity(text.len() + 16);
    for letter in text.chars() {
        match is_unseen(letter) {
            true => write!(out, "\\u{{{:04X}}}", u32::from(letter)).expect("a String takes it"),
            false => out.push(letter),
        }
    }
    out.into()
}

fn is_unseen(letter: char) -> bool {
    letter.is_control()
        || matches!(letter,
            '\u{AD}' | '\u{61C}' | '\u{180E}' | '\u{200B}'..='\u{200F}' | '\u{2028}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
            | '\u{E0000}'..='\u{E0FFF}')
}

/// `text`, or as many characters of it with an `…` after them.
pub fn cut(text: &str, most: usize) -> Cow<'_, str> {
    match text.char_indices().nth(most) {
        Some((at, _)) => format!("{}…", &text[..at]).into(),
        None => text.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_cannot_be_seen_is_said() {
        assert_eq!(escaped("a\u{202E}b\u{200B}c"), "a\\u{202E}b\\u{200B}c");
        assert_eq!(escaped("a\r\nb\u{85}\u{E0041}"), "a\\u{000D}\\u{000A}b\\u{0085}\\u{E0041}");
        assert_eq!(escaped("ağ é 日本 👩‍🚀"), "ağ é 日本 👩\\u{200D}🚀");
        assert!(matches!(escaped("plain ••••••"), Cow::Borrowed(_)));
    }

    #[test]
    fn a_character_may_carry_no_more_than_the_length() {
        assert_eq!(cut("abc", 3), "abc");
        assert_eq!(cut("abcd", 3), "abc…");
        let one = format!("a{}", "\u{301}".repeat(100_000));
        assert_eq!(cut(&one, 5).chars().count(), 6);
    }
}
