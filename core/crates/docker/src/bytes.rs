//! Sizes as Docker's lists say them, in the numbers and words of macOS'
//! `ByteCountFormatter`: memory in binary units, files and images in
//! decimal, as English writes numbers.

/// `12.5 MB`, `512 bytes`, `1,000 bytes`; `memory` counts in 1,024s.
pub fn string(count: i64, memory: bool) -> String {
    let base: u128 = if memory { 1024 } else { 1000 };
    let sign = if count < 0 { "-" } else { "" };
    let bytes = u128::from(count.unsigned_abs());
    match bytes {
        1 => return format!("{sign}1 byte"),
        _ if bytes < base => return format!("{sign}{} bytes", grouped(bytes)),
        _ => {}
    }
    const NAMES: [(&str, u32); 6] =
        [("KB", 0), ("MB", 1), ("GB", 2), ("TB", 2), ("PB", 2), ("EB", 2)];
    let last = NAMES.len() - 1;
    let mut unit = base;
    for (at, (name, digits)) in NAMES.into_iter().enumerate() {
        let parts = 10_u128.pow(digits);
        // Halves go up, and what rounds to a thousand is one of the next.
        let amount = (bytes * parts * 2 + unit) / (unit * 2);
        if amount < 1_000 * parts || at == last {
            return format!("{sign}{} {name}", with_digits(amount, digits));
        }
        unit *= base;
    }
    unreachable!("the last unit takes what is left")
}

fn with_digits(amount: u128, digits: u32) -> String {
    let parts = 10_u128.pow(digits);
    let (whole, rest) = (amount / parts, amount % parts);
    if rest == 0 {
        return whole.to_string();
    }
    let rest = format!("{rest:0width$}", width = digits as usize);
    format!("{whole}.{}", rest.trim_end_matches('0'))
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
