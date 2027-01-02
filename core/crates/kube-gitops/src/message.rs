//! What may be kept of a message.
//!
//! It ends where a [`manifest`] begins, for what failed is quoted in the error.
//! What is left loses the passwords of its addresses and what has the look of a
//! credential, and has an end.

use overterm_kube_rows::manifest;
use overterm_masking::excerpt;

use crate::plain::plain_lines;

/// The most characters where a message is read whole.
pub const WHOLE: usize = 4_096;
/// The most characters of one line of a list.
pub const LINE: usize = 300;

/// What may be kept of `text`, at most [`WHOLE`].
pub(crate) fn kept(text: &str) -> String {
    // First of all, or a mark of no width would hide a word that is looked for.
    excerpt(&manifest::without(&plain_lines(text)), WHOLE)
}

/// `text`, a message that was read, as one line of at most [`LINE`].
pub fn line(text: &str) -> String {
    let mut line = String::new();
    // A character is four bytes at most, so more of it is never looked at.
    let most = text.floor_char_boundary(LINE * 4 * 2);
    for word in text[..most].split_whitespace() {
        line.extend([if line.is_empty() { "" } else { " " }, word]);
    }
    let was_cut = most < text.len();
    match line.char_indices().nth(LINE - 1) {
        Some((at, last)) if was_cut || line.len() > at + last.len_utf8() => {
            line.truncate(at);
            line + "…"
        }
        _ if was_cut => line + "…",
        _ => line,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_ends_where_a_manifest_begins() {
        for manifest in [
            "\n  apiVersion: v1\n  kind: Secret\n  data:\n    pw: s3cr3t-sentinel",
            "\r\n  data:\r\n    pw: s3cr3t-sentinel",
            "\n  da\u{200b}ta:\n    pw: s3cr3t-sentinel",
            r#" {"apiVersion":"v1","data":{"pw":"s3cr3t-sentinel"}}"#,
        ] {
            assert_eq!(kept(&format!("it failed:{manifest}")), "it failed: … manifest omitted");
        }
        assert!(!kept("pass\u{200b}word=hunter22").contains("hunter22"), "it is seen as one word");
        let text = "no matches for kind \"Shop\"";
        assert_eq!(kept(text), text);
    }

    #[test]
    fn a_line_is_one_line_and_short() {
        assert_eq!(line(" one\n\ttwo  three "), "one two three");
        let long = line(&"żółw ".repeat(100_000));
        assert_eq!((long.chars().count(), long.ends_with('…')), (LINE, true));
        assert_eq!(line(&"x".repeat(LINE)), "x".repeat(LINE));
        assert_eq!(line(&"x".repeat(LINE + 1)), format!("{}…", "x".repeat(LINE - 1)));
        assert_eq!(line(&format!("a{}b", " ".repeat(10_000))), "a…");
    }
}
