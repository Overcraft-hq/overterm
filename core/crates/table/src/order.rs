//! Rows in the order of a column: numbers by what they are, words as a file
//! manager sorts names, and what is empty last, whichever way.

use std::cmp::Ordering;

/// What a cell is sorted by.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Key {
    Number(f64),
    Words(Box<str>),
    Nothing,
}

/// Bytes of a cell that its place depends on: more would only take memory.
const WORDS: usize = 64;

impl Key {
    pub fn of(cell: Option<&str>) -> Self {
        let Some(cell) = cell.map(str::trim).filter(|cell| !cell.is_empty()) else {
            return Self::Nothing;
        };
        // "inf" and "nan" are words to whoever wrote them.
        let begins = |byte: &u8| byte.is_ascii_digit() || b"+-.".contains(byte);
        let number = cell.as_bytes().first().filter(|byte| begins(byte));
        match number.and_then(|_| cell.parse::<f64>().ok()).filter(|number| number.is_finite()) {
            Some(number) => Self::Number(number),
            None => Self::Words(cell[..cell.floor_char_boundary(WORDS.min(cell.len()))].into()),
        }
    }

    pub fn order(&self, other: &Self, is_descending: bool) -> Ordering {
        let turned = |order: Ordering| if is_descending { order.reverse() } else { order };
        match (self, other) {
            (Self::Nothing, Self::Nothing) => Ordering::Equal,
            (Self::Nothing, _) => Ordering::Greater,
            (_, Self::Nothing) => Ordering::Less,
            (Self::Number(a), Self::Number(b)) => turned(a.total_cmp(b)),
            (Self::Number(_), Self::Words(_)) => turned(Ordering::Less),
            (Self::Words(_), Self::Number(_)) => turned(Ordering::Greater),
            (Self::Words(a), Self::Words(b)) => turned(words(a, b)),
        }
    }
}

/// "item 9" before "Item 10".
fn words(a: &str, b: &str) -> Ordering {
    let (mut one, mut two) = (a, b);
    while let (Some(x), Some(y)) = (one.chars().next(), two.chars().next()) {
        let order = if x.is_ascii_digit() && y.is_ascii_digit() {
            let (digits, others);
            (digits, one) = one.split_at(number(one));
            (others, two) = two.split_at(number(two));
            let [digits, others] = [digits, others].map(|all| all.trim_start_matches('0'));
            digits.len().cmp(&others.len()).then_with(|| digits.cmp(others))
        } else {
            (one, two) = (&one[x.len_utf8()..], &two[y.len_utf8()..]);
            x.to_lowercase().cmp(y.to_lowercase())
        };
        if order.is_ne() {
            return order;
        }
    }
    one.len().cmp(&two.len()).then_with(|| a.cmp(b))
}

/// How many digits it begins with.
fn number(text: &str) -> usize {
    text.bytes().take_while(u8::is_ascii_digit).count()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sorted(cells: &[&str], is_descending: bool) -> Vec<String> {
        let mut all: Vec<_> = cells.iter().map(|cell| (Key::of(Some(cell)), *cell)).collect();
        all.sort_by(|a, b| a.0.order(&b.0, is_descending));
        all.into_iter().map(|(_, cell)| cell.to_owned()).collect()
    }

    #[test]
    fn numbers_words_and_what_is_empty() {
        let cells = ["b", "10", "", "9", "item 10", "Item 9", "-1.5e3", "nan", "item 09a", "ä"];
        let up = ["-1.5e3", "9", "10", "b", "Item 9", "item 09a", "item 10", "nan", "ä", ""];
        assert_eq!(sorted(&cells, false), up);
        let mut down: Vec<_> = up[..9].iter().rev().copied().collect();
        down.push("");
        assert_eq!(sorted(&cells, true), down);
        assert_eq!(Key::of(None), Key::Nothing);
    }
}
