//! What may be kept of a message.
//!
//! What failed to build or to be applied is quoted in the error, and that may be
//! a Secret: so a message ends where a manifest begins. What is left loses the
//! passwords of its addresses and what has the look of a credential, and has an
//! end.

use std::sync::LazyLock;

use overterm_masking::excerpt;
use regex::Regex;

use crate::plain::plain_lines;

/// The most characters where a message is read whole.
pub const WHOLE: usize = 4_096;
/// The most characters of one line of a list.
pub const LINE: usize = 300;

/// What may be kept of `text`, at most [`WHOLE`].
pub(crate) fn kept(text: &str) -> String {
    // First of all, or a mark of no width would hide a word that is looked for.
    excerpt(&without_manifest(&plain_lines(text)), WHOLE)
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

/// Where a manifest begins: at the start of a line, of a line that is quoted
/// (`\n`), or as JSON, whose quotes may be quoted too.
static MANIFEST: LazyLock<Regex> = LazyLock::new(|| {
    let field = "(?:apiVersion|kind|data|stringData|binaryData|metadata)";
    let line = r"(?:^|\\r|\\n)[ \t]*";
    let pattern =
        format!(r#"(?m){line}(?:-[ \t]+)?{field}:|{line}---|(?:\{{\s*)?\\*"{field}\\*"\s*:"#);
    Regex::new(&pattern).expect("a pattern")
});

fn without_manifest(text: &str) -> String {
    match MANIFEST.find(text) {
        Some(found) => {
            let before = text[..found.start()].trim();
            format!("{before} … manifest omitted").trim_start().to_owned()
        }
        None => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_ends_where_a_manifest_begins() {
        for manifest in [
            "\n  apiVersion: v1\n  kind: Secret\n  data:\n    pw: s3cr3t-sentinel",
            "\n---\nkind: Secret\nstringData:\n  pw: s3cr3t-sentinel",
            "\n- apiVersion: v1\n  stringData: {pw: s3cr3t-sentinel}",
            "\nmetadata:\n  annotations: {pw: s3cr3t-sentinel}",
            "\r\n  data:\r\n    pw: s3cr3t-sentinel",
            "\u{2028}  data:\u{2028}    pw: s3cr3t-sentinel",
            "\n  da\u{200b}ta:\n    pw: s3cr3t-sentinel",
            r"\napiVersion: v1\nstringData:\n  pw: s3cr3t-sentinel",
            r#" {"apiVersion":"v1","data":{"pw":"s3cr3t-sentinel"}}"#,
            r#" "{\"data\":{\"pw\":\"s3cr3t-sentinel\"}}""#,
            r#" {"spec":1, "stringData" : {"pw":"s3cr3t-sentinel"}}"#,
        ] {
            let kept = kept(&format!("the build failed:{manifest}"));
            assert!(kept.starts_with("the build failed:"), "{kept}");
            assert!(kept.ends_with("… manifest omitted"), "{kept}");
            assert!(!kept.contains("s3cr3t"), "{kept}");
        }
        assert_eq!(kept("kind: Secret"), "… manifest omitted");
        assert!(!kept("pass\u{200b}word=hunter22").contains("hunter22"), "it is seen as one word");
        for text in ["no matches for kind \"Shop\"", "bad metadata: x", "the data: none", "a -- b"]
        {
            assert_eq!(kept(text), text);
        }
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
