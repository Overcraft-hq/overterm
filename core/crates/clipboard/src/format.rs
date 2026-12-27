//! Sizes and lines as the history says them.

use unicode_segmentation::UnicodeSegmentation;

/// What a secret item shows until it is revealed.
pub const HIDDEN: &str = "••••••••";

/// A size as macOS' `ByteCountFormatter` says a file's, in English: thousands,
/// whole kilobytes, a digit after the point for megabytes, two from there on.
pub fn bytes(count: i64) -> String {
    const UNITS: [(u128, &str, u32); 6] = [
        (1_000, "KB", 0),
        (1_000_000, "MB", 1),
        (1_000_000_000, "GB", 2),
        (1_000_000_000_000, "TB", 2),
        (1_000_000_000_000_000, "PB", 2),
        (1_000_000_000_000_000_000, "EB", 2),
    ];
    let sign = if count < 0 { "-" } else { "" };
    let bytes = u128::from(count.unsigned_abs());
    match bytes {
        0 => return "Zero KB".into(),
        1 => return format!("{sign}1 byte"),
        2..1_000 => return format!("{sign}{bytes} bytes"),
        _ => {}
    }
    let last = UNITS.len() - 1;
    for (at, (unit, name, digits)) in UNITS.into_iter().enumerate() {
        let parts = 10_u128.pow(digits);
        // Halves go up, and what rounds to a thousand is one of the next.
        let amount = (bytes * parts * 2 + unit) / (unit * 2);
        if amount < 1_000 * parts || at == last {
            let (whole, rest) = (amount / parts, amount % parts);
            if rest == 0 {
                return format!("{sign}{whole} {name}");
            }
            let rest = format!("{rest:0width$}", width = digits as usize);
            return format!("{sign}{whole}.{} {name}", rest.trim_end_matches('0'));
        }
    }
    unreachable!("the last unit takes what is left")
}

/// One line of an item's text for its row: trimmed, its first `limit`
/// characters, line breaks and tabs as spaces.
pub fn line(text: &str, limit: usize) -> String {
    let trimmed = text.trim();
    let end = trimmed.grapheme_indices(true).nth(limit).map_or(trimmed.len(), |(at, _)| at);
    trimmed[..end].replace(['\n', '\t'], " ")
}
