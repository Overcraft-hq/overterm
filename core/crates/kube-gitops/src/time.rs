//! How often and how long, as Flux says it: Go's durations, `10m`, `1h0m0s`,
//! `1.5h`. Moments and ages are `overterm_kube_rows::time`'s.

/// A duration of Go's in milliseconds; `None` for anything else, and for more
/// than Go can say.
pub fn span(text: &str) -> Option<i64> {
    const LONGEST: f64 = i64::MAX as f64 / 1e6;
    let mut rest = text.trim();
    let mut total = 0f64;
    while !rest.is_empty() {
        let unit = rest.find(|c: char| !c.is_ascii_digit() && c != '.')?;
        // Nothing but digits and a dot: no sign, no exponent, no `inf`.
        let number: f64 = rest[..unit].parse().ok()?;
        let end = rest[unit..].find(|c: char| c.is_ascii_digit() || c == '.');
        let (name, after) = rest[unit..].split_at(end.unwrap_or(rest.len() - unit));
        total += number
            * match name {
                "h" => 3_600_000.0,
                "m" => 60_000.0,
                "s" => 1_000.0,
                "ms" => 1.0,
                "us" | "µs" | "μs" => 1e-3,
                "ns" => 1e-6,
                _ => return None,
            };
        rest = after;
    }
    (!text.trim().is_empty() && total <= LONGEST).then_some(total.round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_duration_is_read_as_go_writes_it() {
        for (text, millis) in [
            ("10m", 600_000),
            ("1h0m0s", 3_600_000),
            ("1m30s", 90_000),
            ("500ms", 500),
            ("1.5h", 5_400_000),
            (" 5m ", 300_000),
            ("0s", 0),
            ("2562047h", 9_223_369_200_000),
        ] {
            assert_eq!(span(text), Some(millis), "{text}");
        }
        for text in
            ["soon", "", " ", "5", "m", "-5m", "1..5h", "5 m", "5d", "1e3s", "9999999999h", ".s"]
        {
            assert_eq!(span(text), None, "{text:?}");
        }
    }
}
