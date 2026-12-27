//! Kubernetes' quantities: `500m`, `1.5`, `128Mi`, `1e3`.

/// What follows a number, and what it makes of it. The longer ones first: `Mi` isn't an `i`
/// after megas.
const SUFFIXES: [(&str, f64); 15] = [
    ("Ki", 1024.0),
    ("Mi", 1_048_576.0),
    ("Gi", 1_073_741_824.0),
    ("Ti", 1_099_511_627_776.0),
    ("Pi", 1_125_899_906_842_624.0),
    ("Ei", 1_152_921_504_606_846_976.0),
    ("n", 1e-9),
    ("u", 1e-6),
    ("m", 1e-3),
    ("k", 1e3),
    ("M", 1e6),
    ("G", 1e9),
    ("T", 1e12),
    ("P", 1e15),
    ("E", 1e18),
];

/// Cores, bytes or a plain count, whatever it is a quantity of. `None` for what isn't one.
pub fn read(text: &str) -> Option<f64> {
    let text = text.trim();
    let suffix =
        SUFFIXES.iter().find_map(|(suffix, scale)| Some((text.strip_suffix(suffix)?, *scale)));
    let (number, scale) = suffix.unwrap_or((text, 1.0));
    // Rust reads `inf` and `nan` too, which no server means.
    let is_plain = |byte: u8| byte.is_ascii_digit() || b"+-.eE".contains(&byte);
    let value: f64 = number.bytes().all(is_plain).then(|| number.parse().ok()).flatten()?;
    Some(value * scale).filter(|value| value.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_quantity_is_its_number() {
        for (text, value) in [
            ("500m", 0.5),
            ("1", 1.0),
            (" 1.5 ", 1.5),
            ("0", 0.0),
            ("-1", -1.0),
            ("1234567n", 0.001_234_567),
            ("250u", 0.000_25),
            ("128Mi", 134_217_728.0),
            ("1Ki", 1024.0),
            ("1.5Gi", 1_610_612_736.0),
            ("1G", 1e9),
            ("2k", 2000.0),
            ("1e3", 1000.0),
            ("1E3", 1000.0),
            // Exa, for no exponent follows.
            ("1E", 1e18),
            ("12E-2", 0.12),
        ] {
            let read = read(text).unwrap_or_else(|| panic!("{text}"));
            assert!((read - value).abs() <= value.abs() * 1e-12, "{text}: {read}");
        }
    }

    #[test]
    fn what_is_none_is_none() {
        for text in [
            "", " ", "m", "Mi", "nan", "NaN", "inf", "infinity", "0x10", "1 Mi", "1,5", "1.2.3",
            "1ki", "Mi1", "1e999", "1e300E", "١", "--1", "1MiMi",
        ] {
            assert_eq!(read(text), None, "{text:?}");
        }
    }
}
