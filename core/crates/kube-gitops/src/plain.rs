//! A cluster's text as it may be shown: what is seen is what there is.
//!
//! A mark that turns the direction of writing shows the end of a name as its
//! beginning, and one of no width hides that two names differ. A cluster has no
//! honest use for either.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// Control characters, those of format (direction, no width), what ends a line
/// or a paragraph, and what means something else in every font.
static UNSEEN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Co}]").expect("a pattern"));

/// `text` on one line, without what can't be seen in it. What would have been a
/// space of some kind is one, for two words are not another word.
pub(crate) fn plain(text: &str) -> Cow<'_, str> {
    if text.bytes().all(|byte| matches!(byte, b' '..=b'~')) {
        return Cow::Borrowed(text);
    }
    UNSEEN.replace_all(
        text,
        |found: &Captures| {
            if found[0].starts_with(char::is_whitespace) { " " } else { "" }
        },
    )
}

/// The same of a text of several lines, whatever ends each.
pub(crate) fn plain_lines(text: &str) -> String {
    let text = text.replace("\r\n", "\n");
    let lines = text.split(['\n', '\r', '\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}']);
    lines.map(plain).collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_seen_is_not_kept() {
        for (text, kept) in [
            ("shop", "shop"),
            ("", ""),
            ("żółw 商店 🐢", "żółw 商店 🐢"),
            // Shown as "gpj.exe" the other way round, or as the same name twice.
            ("exe.\u{202e}jpg", "exe.jpg"),
            ("sh\u{200b}op\u{feff}", "shop"),
            ("\u{2066}a\u{2069} \u{200f}b", "a b"),
            ("a\u{7}\u{1b}[31mb\0\u{7f}\u{9b}", "a[31mb"),
            ("a\u{e000}\u{10fffd}b\u{ad}", "ab"),
            ("a\tb\r\nc\u{2028}d\u{2029}e\u{85}f", "a b  c d e f"),
        ] {
            assert_eq!(plain(text), kept, "{text:?}");
        }
        assert_eq!(plain_lines("a\u{200b}\r\n\tb\n\n\u{202e}c\rd\u{2028}e"), "a\n b\n\nc\nd\ne");
    }
}
