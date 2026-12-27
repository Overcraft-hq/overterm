//! Text put in order as a person expects, the way the Swift app orders a
//! column (`localizedStandardCompare`) and a JSON export's keys: case and
//! accents count only where all else is equal, digits as numbers, spaces and
//! punctuation before digits, digits before letters.
//!
//! Unicode's root collation, the parts a column of names and values meets: the
//! Latin letters with their accents, the ASCII punctuation in its order; any
//! other letter after them by its code point.

use std::cmp::Ordering;

use icu_normalizer::DecomposingNormalizerBorrowed;

/// The ASCII punctuation and symbols in the root collation's order, after the
/// spaces and before the digits.
const PUNCTUATION: &str = "_-,;:!?.'\"()[]{}@*/\\&#%`^+<=>|~$";

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Primary {
    Space(u32),
    Punctuation(usize),
    Symbol(u32),
    /// Its digits without the leading zeros: shorter is smaller.
    Number(usize, Vec<u8>),
    Letter(String),
}

struct Element {
    primary: Primary,
    /// Its accents, as combining marks.
    secondary: Vec<char>,
    /// Leading zeros a number was written with.
    zeros: usize,
    /// Upper case.
    tertiary: bool,
}

fn elements(text: &str) -> Vec<Element> {
    let nfd = DecomposingNormalizerBorrowed::new_nfd();
    let chars: Vec<char> = nfd.normalize(text).chars().collect();
    let mut out: Vec<Element> = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            let digits: Vec<u8> = chars[start..i].iter().map(|it| *it as u8).collect();
            let zeros = digits.iter().take_while(|it| **it == b'0').count().min(digits.len() - 1);
            let value = digits[zeros..].to_vec();
            out.push(Element {
                primary: Primary::Number(value.len(), value),
                secondary: Vec::new(),
                zeros,
                tertiary: false,
            });
            continue;
        }
        i += 1;
        if is_mark(c) {
            if let Some(last) = out.last_mut() {
                last.secondary.push(c);
            }
            continue;
        }
        if (c.is_control() && !c.is_whitespace())
            || matches!(c, '\u{200B}'..='\u{200F}' | '\u{FEFF}' | '\u{AD}')
        {
            continue;
        }
        if c == 'ß' || c == 'ẞ' {
            for _ in 0..2 {
                out.push(Element {
                    primary: Primary::Letter("s".into()),
                    secondary: Vec::new(),
                    zeros: 0,
                    tertiary: c == 'ẞ',
                });
            }
            continue;
        }
        let primary = if c.is_alphabetic() {
            Primary::Letter(c.to_lowercase().collect())
        } else if c.is_whitespace() {
            Primary::Space(u32::from(c))
        } else if let Some(at) = PUNCTUATION.find(c) {
            Primary::Punctuation(at)
        } else {
            Primary::Symbol(u32::from(c))
        };
        out.push(Element { primary, secondary: Vec::new(), zeros: 0, tertiary: c.is_uppercase() });
    }
    out
}

fn is_mark(c: char) -> bool {
    matches!(c, '\u{0300}'..='\u{036F}' | '\u{1AB0}'..='\u{1AFF}' | '\u{1DC0}'..='\u{1DFF}' | '\u{20D0}'..='\u{20FF}' | '\u{FE20}'..='\u{FE2F}')
}

/// `a` against `b` as a person expects them in order.
pub fn standard_compare(a: &str, b: &str) -> Ordering {
    let (x, y) = (elements(a), elements(b));
    let level = |key: &dyn Fn(&Element) -> Vec<u32>| x.iter().map(key).cmp(y.iter().map(key));
    x.iter()
        .map(|it| &it.primary)
        .cmp(y.iter().map(|it| &it.primary))
        .then_with(|| level(&|it| it.secondary.iter().map(|c| u32::from(*c)).collect()))
        .then_with(|| level(&|it| vec![u32::from(it.tertiary)]))
        .then_with(|| level(&|it| vec![it.zeros as u32]))
        .then_with(|| a.encode_utf16().cmp(b.encode_utf16()))
}

#[cfg(test)]
mod tests {
    use super::standard_compare;

    /// The order Swift's `localizedStandardCompare` gave these, on macOS.
    #[test]
    fn the_order_swift_gives() {
        let swift = [
            "", " ", "_", "-1", "1", "01", "a", "A", "a 1", "a b", "a-b", "a.b", "a1", "a9b",
            "a10b", "ab", "aB", "Ab", "AB", "b", "B", "e", "E", "é", "f", "ü", "x 2", "x2", "x02",
            "X2", "x10", "z", "Z",
        ];
        let mut sorted = swift.to_vec();
        sorted.reverse();
        sorted.sort_by(|a, b| standard_compare(a, b));
        assert_eq!(sorted, swift);
        let keys = [
            "", "_x", "1", "01", "001", "a", "A", "a 1", "a b", "a-b", "a.b", "a1", "a9b", "a10b",
            "ab", "aB", "Ab", "AB", "b", "B", "e", "E", "é", "f", "ss", "ß", "ü", "x_", "x1", "x2",
            "x02", "X2", "x2a", "x10", "z",
        ];
        let mut sorted = keys.to_vec();
        sorted.reverse();
        sorted.sort_by(|a, b| standard_compare(a, b));
        assert_eq!(sorted, keys);
    }
}
