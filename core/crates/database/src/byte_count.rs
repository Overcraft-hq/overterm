//! Sizes in the numbers and words of macOS' `ByteCountFormatter`, as English
//! writes them — Swift's `FilePreview.size` (`.file`: thousands) and
//! `OpsText.bytes` (`.binary`: 1,024s). Pinned to Swift 6.4's answers under
//! `en_US`, recorded in the tests, never the machine's locale.

/// A file's size: `1.5 MB`, `512 bytes`, `Zero KB`.
pub fn file(count: i64) -> String {
    string(count, 1000)
}

/// Memory and a server's sizes, in 1,024s: `1.4 MB`, `1,000 bytes`.
pub fn binary(count: i64) -> String {
    string(count, 1024)
}

fn string(count: i64, base: u128) -> String {
    if count == 0 {
        return "Zero KB".into();
    }
    let sign = if count < 0 { "-" } else { "" };
    let bytes = u128::from(count.unsigned_abs());
    if bytes == 1 {
        return format!("{sign}1 byte");
    }
    if bytes < base {
        return format!("{sign}{} bytes", grouped(bytes));
    }
    // KB without a fraction, MB with one, the rest with two.
    const NAMES: [(&str, u32); 6] =
        [("KB", 0), ("MB", 1), ("GB", 2), ("TB", 2), ("PB", 2), ("EB", 2)];
    let last = NAMES.len() - 1;
    let mut unit = base;
    for (at, (name, digits)) in NAMES.into_iter().enumerate() {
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
        unit *= base;
    }
    unreachable!("the last unit takes what is left")
}

/// `1,023`.
fn grouped(number: u128) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `ByteCountFormatter.string(fromByteCount:countStyle:)` under
    /// `-AppleLocale en_US`, Swift 6.4: the count, `.file`, `.binary`.
    const SWIFT: [(i64, &str, &str); 32] = [
        (0, "Zero KB", "Zero KB"),
        (1, "1 byte", "1 byte"),
        (2, "2 bytes", "2 bytes"),
        (999, "999 bytes", "999 bytes"),
        (1000, "1 KB", "1,000 bytes"),
        (1023, "1 KB", "1,023 bytes"),
        (1024, "1 KB", "1 KB"),
        (1500, "2 KB", "1 KB"),
        (8192, "8 KB", "8 KB"),
        (99_999, "100 KB", "98 KB"),
        (100_000, "100 KB", "98 KB"),
        (999_499, "999 KB", "976 KB"),
        (999_500, "1 MB", "976 KB"),
        (999_999, "1 MB", "977 KB"),
        (1_000_000, "1 MB", "977 KB"),
        (1_048_576, "1 MB", "1 MB"),
        (1_500_000, "1.5 MB", "1.4 MB"),
        (1_049_000, "1 MB", "1 MB"),
        (9_950_000, "10 MB", "9.5 MB"),
        (99_950_000, "100 MB", "95.3 MB"),
        (250_000_000, "250 MB", "238.4 MB"),
        (999_950_000, "1 GB", "953.6 MB"),
        (3_210_000_000, "3.21 GB", "2.99 GB"),
        (1_073_741_824, "1.07 GB", "1 GB"),
        (1_610_612_736, "1.61 GB", "1.5 GB"),
        (1_000_000_000_000, "1 TB", "931.32 GB"),
        (1_500_000_000_000, "1.5 TB", "1.36 TB"),
        (1_000_000_000_000_000, "1 PB", "909.49 TB"),
        (5_000_000_000_000_000_000, "5 EB", "4.34 EB"),
        (-1, "-1 byte", "-1 byte"),
        (-1500, "-2 KB", "-1 KB"),
        (-1_500_000, "-1.5 MB", "-1.4 MB"),
    ];

    #[test]
    fn sizes_as_swift_says_them() {
        for (count, as_file, as_binary) in SWIFT {
            assert_eq!(file(count), as_file, "{count}, .file");
            assert_eq!(binary(count), as_binary, "{count}, .binary");
        }
    }
}
