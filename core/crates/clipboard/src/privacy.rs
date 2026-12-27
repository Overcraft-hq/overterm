//! What looks like a credential in copied text. Over-matching costs one copy
//! not kept; under-matching writes a live token to disk, so it errs toward
//! skipping. Signalbox's rules, then Overterm's own (`overterm-masking`):
//! every token shape it hides elsewhere, what its scrubber masks but a bare
//! `name=value`, and a key copied on its own.

use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

/// Signalbox's `looksLikeSecret` patterns, as it has them.
pub const SIGNALBOX: [&str; 10] = [
    "gh[pousr]_[A-Za-z0-9]{16,}",
    "github_pat_[A-Za-z0-9_]{20,}",
    "sk-(ant-)?[A-Za-z0-9_-]{16,}",
    "xox[baprs]-[A-Za-z0-9-]{10,}",
    "AKIA[0-9A-Z]{16}",
    "ASIA[0-9A-Z]{16}",
    "AIza[0-9A-Za-z_-]{35}",
    r"eyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}",
    r"(?i)\bbearer\s+[A-Za-z0-9._-]{20,}",
    // A key-ish name = a long opaque value; 12 characters keep
    // `let token = try decoder…` out.
    r#"(?i)(api[_-]?key|secret|token|password|passwd)[a-z0-9_-]*["' ]*[=:]["' ]*[A-Za-z0-9/+_.-]{12,}"#,
];

static PATTERNS: LazyLock<Vec<Regex>> = LazyLock::new(|| {
    SIGNALBOX.iter().map(|pattern| Regex::new(pattern).expect("a pattern")).collect()
});

/// Past this many characters only a private key block is looked for: a whole
/// file isn't a credential, and the scrubber's blobs would find one in any
/// long text.
pub const LONG_TEXT: usize = 4_000;

/// Whether copied text looks like a password, a token or a key.
pub fn looks_like_secret(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.contains("-----BEGIN") && trimmed.contains("PRIVATE KEY") {
        return true;
    }
    // A token's shape is looked for in longer text too: a log line with a key.
    if trimmed.len() <= 200_000 && overterm_masking::tokens::mask_tokens(trimmed).1 > 0 {
        return true;
    }
    if trimmed.graphemes(true).nth(LONG_TEXT).is_some() {
        return false;
    }
    if PATTERNS.iter().any(|pattern| pattern.is_match(trimmed)) {
        return true;
    }
    if overterm_masking::has_credential(trimmed) {
        return true;
    }
    // A key copied alone: one word of base64, mixed as a key's random part is.
    !trimmed.contains(char::is_whitespace)
        && trimmed.len() <= 512
        && overterm_masking::looks_like_blob(trimmed)
}
