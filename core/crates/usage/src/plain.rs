//! A log's text as it may be shown: what is seen is what there is.
//!
//! A mark that turns the direction of writing shows a command's end as its
//! beginning, and one of no width hides that two names differ, or splits a
//! secret so that nobody finds it.

use std::borrow::Cow;
use std::sync::LazyLock;

use regex::{Captures, Regex};

/// Control characters, those of format (direction, no width), what ends a line
/// or a paragraph, what means something else in every font, and what a font is
/// told to leave out.
static UNSEEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{Cc}\p{Cf}\p{Zl}\p{Zp}\p{Co}\p{Default_Ignorable_Code_Point}\u{2800}]")
        .expect("a pattern")
});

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_not_seen_is_not_kept() {
        for (text, kept) in [
            ("shop", "shop"),
            ("", ""),
            ("żółw 商店 🐢 ışık", "żółw 商店 🐢 ışık"),
            // Shown as "gpj.exe" the other way round, or as the same name twice.
            ("exe.\u{202e}jpg", "exe.jpg"),
            ("sh\u{200b}op\u{feff}\u{3164}\u{e0041}\u{fe0f}\u{34f}", "shop"),
            ("\u{2066}a\u{2069} \u{200f}b\u{61c}", "a b"),
            ("a\u{7}\u{1b}[31mb\0\u{7f}\u{9b}", "a[31mb"),
            ("a\u{e000}\u{10fffd}b\u{ad}", "ab"),
            ("a\tb\r\nc\u{2028}d\u{2029}e\u{85}f", "a b  c d e f"),
        ] {
            assert_eq!(plain(text), kept, "{text:?}");
        }
    }
}
