//! Tokens, as every agent's are counted here.

use std::ops::{Add, AddAssign};

/// None of them is part of another: what an agent counts inside its input is
/// taken out of it first.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Tokens {
    pub input: u64,
    /// What a model thought is in it.
    pub output: u64,
    pub cache_read: u64,
    /// Written into a cache that lives five minutes, and one that lives an
    /// hour: they cost different money.
    pub cache_write_5m: u64,
    pub cache_write_1h: u64,
}

impl Tokens {
    /// What the model was sent: its answer isn't in it.
    pub fn sent(&self) -> u64 {
        self.input + self.cache_read + self.cache_write_5m + self.cache_write_1h
    }

    pub fn total(&self) -> u64 {
        self.input + self.output + self.cache_read + self.cache_write_5m + self.cache_write_1h
    }
}

/// A number of tokens as a person reads it: 950, 1.2K, 12K, 3.4M, 1.2B.
pub fn words(count: u64) -> String {
    const UNITS: [(f64, &str); 3] = [(1e3, "K"), (1e6, "M"), (1e9, "B")];
    if count < 1000 {
        return count.to_string();
    }
    let count = count as f64;
    // By what it reads as: 999,960 are no "1000K".
    let unit = UNITS.iter().rposition(|(of, _)| count / of >= 0.9995).unwrap_or(0);
    let (of, letter) = UNITS[unit];
    let amount = count / of;
    let digits = usize::from(amount < 9.95 || letter == "B");
    format!("{amount:.digits$}{letter}")
}

impl Add for Tokens {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self {
            input: self.input + other.input,
            output: self.output + other.output,
            cache_read: self.cache_read + other.cache_read,
            cache_write_5m: self.cache_write_5m + other.cache_write_5m,
            cache_write_1h: self.cache_write_1h + other.cache_write_1h,
        }
    }
}

impl AddAssign for Tokens {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

impl std::iter::Sum for Tokens {
    fn sum<I: Iterator<Item = Self>>(all: I) -> Self {
        all.fold(Self::default(), Self::add)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_count_reads_as_short_as_it_can() {
        for (count, expected) in [
            (0, "0"),
            (999, "999"),
            (1000, "1.0K"),
            (1234, "1.2K"),
            (9949, "9.9K"),
            (9960, "10K"),
            (12_300, "12K"),
            (999_400, "999K"),
            (999_960, "1.0M"),
            (3_400_000, "3.4M"),
            (73_000_000, "73M"),
            (999_990_000, "1.0B"),
            (12_340_000_000, "12.3B"),
        ] {
            assert_eq!(words(count), expected, "{count}");
        }
    }
}
