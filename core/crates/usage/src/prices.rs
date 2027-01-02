//! What tokens would cost at list prices.
//!
//! An estimate, whatever it is shown as: most people pay for a plan and not for
//! tokens, and some pay a price of their own. A model that isn't in the table
//! has no price here, however much its name is like another's: the next one of a
//! family has cost more, less, and once a third.
//!
//! The table is what these pages said on 2026-12-27, for the standard speed and
//! no region:
//!
//! - <https://platform.claude.com/docs/en/about-claude/pricing>
//! - <https://developers.openai.com/api/docs/pricing>

use std::ops::{Add, AddAssign};

use crate::tokens::{self, Tokens};

/// Dollars, counted in thousand-millionths of one: then a token costs a whole
/// number, and the parts of a sum are the sum.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Default)]
pub struct Dollars(u64);

impl Dollars {
    const ONE: u64 = 1_000_000_000;

    /// `None` for nothing, for less, and for what is no number.
    pub fn of(amount: f64) -> Option<Self> {
        // So much more than anybody has that sums of it can still be counted.
        const MOST: f64 = 1e9;
        let parts = (amount.clamp(0.0, MOST) * Self::ONE as f64).round() as u64;
        (parts > 0).then_some(Self(parts))
    }

    pub fn amount(self) -> f64 {
        self.0 as f64 / Self::ONE as f64
    }

    /// "$4.13", "$1,205", "<$0.01", the same in every country.
    pub fn words(self) -> String {
        const CENT: u64 = Dollars::ONE / 100;
        if self.0 > 0 && self.0 < CENT {
            return "<$0.01".to_owned();
        }
        let cents = (self.0 + CENT / 2) / CENT;
        if cents < 100_000 {
            return format!("${}.{:02}", cents / 100, cents % 100);
        }
        let digits = ((self.0 + Self::ONE / 2) / Self::ONE).to_string();
        let mut words = "$".to_owned();
        for (place, digit) in digits.chars().enumerate() {
            if place > 0 && (digits.len() - place).is_multiple_of(3) {
                words.push(',');
            }
            words.push(digit);
        }
        words
    }
}

impl Add for Dollars {
    type Output = Self;

    fn add(self, other: Self) -> Self {
        Self(self.0 + other.0)
    }
}

impl AddAssign for Dollars {
    fn add_assign(&mut self, other: Self) {
        *self = *self + other;
    }
}

/// What a sum of tokens would cost, and what is not in it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Estimate {
    /// `None`: nothing in it has a price.
    pub dollars: Option<Dollars>,
    /// So many tokens are of models that have no price here. They are not in
    /// the money.
    pub unpriced: u64,
    /// Something couldn't be read that may belong to it.
    pub is_at_least: bool,
}

impl Estimate {
    /// "≈ $4.12", or "≈ $4.12 or more".
    pub fn words(&self) -> Option<String> {
        let words = self.dollars?.words();
        Some(if self.unpriced > 0 || self.is_at_least {
            // More than less than a cent is nothing that can be said.
            format!("≈ {} or more", words.replace("<$0.01", "$0.00"))
        } else if words.starts_with('<') {
            words
        } else {
            format!("≈ {words}")
        })
    }

    /// What goes beside every such number.
    pub fn note(&self) -> String {
        let note = "An estimate at list API prices from the agents’ own logs, not your bill.";
        match self.unpriced {
            0 => note.to_owned(),
            1 => format!("{note} One token has no price here and isn’t counted."),
            count => {
                let count = tokens::words(count);
                format!("{note} {count} tokens have no price here and aren’t counted.")
            }
        }
    }
}

/// What a token of each kind costs, in thousand-millionths of a dollar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Rates {
    input: u64,
    output: u64,
    cache_read: u64,
    /// Of Codex's models the one that lives half an hour. Its logs don't say
    /// how long, and that is what nobody asked to be otherwise.
    cache_write_5m: u64,
    cache_write_1h: u64,
}

impl Rates {
    /// From dollars for a million tokens, in the order of the table below.
    const fn of(per_million: [f64; 5]) -> Self {
        // A thousandth of a dollar for a million is one for a token, and no
        // price has a part that is smaller.
        const fn each(dollars: f64) -> u64 {
            (dollars * 1000.0 + 0.5) as u64
        }
        let [input, output, cache_read, cache_write_5m, cache_write_1h] = per_million;
        Self {
            input: each(input),
            output: each(output),
            cache_read: each(cache_read),
            cache_write_5m: each(cache_write_5m),
            cache_write_1h: each(cache_write_1h),
        }
    }
}

/// What a model costs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Price {
    rates: Rates,
    /// A request with more input than this, whatever came out of a cache
    /// counted too, costs these for all that is in it.
    long: Option<(u64, Rates)>,
}

/// Where OpenAI's long requests begin.
const LONG: u64 = 272_000;

impl Price {
    const fn of(per_million: [f64; 5]) -> Self {
        Self { rates: Rates::of(per_million), long: None }
    }

    const fn over(self, input: u64, per_million: [f64; 5]) -> Self {
        Self { long: Some((input, Rates::of(per_million))), ..self }
    }

    /// With OpenAI's price for a long request: twice as much for what goes in,
    /// half as much again for what comes out.
    const fn and_long(self) -> Self {
        let Rates { input, output, cache_read, cache_write_5m, cache_write_1h } = self.rates;
        let rates = Rates {
            input: input * 2,
            output: output * 3 / 2,
            cache_read: cache_read * 2,
            cache_write_5m: cache_write_5m * 2,
            cache_write_1h: cache_write_1h * 2,
        };
        Self { long: Some((LONG, rates)), ..self }
    }

    /// What one request cost. Several together may seem a long one.
    pub fn of_request(&self, tokens: Tokens) -> Dollars {
        let Tokens { input, output, cache_read, cache_write_5m, cache_write_1h } = tokens;
        let sent = input + cache_read + cache_write_5m + cache_write_1h;
        let rates = match &self.long {
            Some((most, long)) if sent > *most => long,
            _ => &self.rates,
        };
        Dollars(
            input * rates.input
                + output * rates.output
                + cache_read * rates.cache_read
                + cache_write_5m * rates.cache_write_5m
                + cache_write_1h * rates.cache_write_1h,
        )
    }
}

/// Dollars for a million tokens: input, output, read from a cache, written into
/// one that lives five minutes and into one that lives an hour. OpenAI's live
/// half an hour and half a day; before GPT-5.6 what is written costs what any
/// input does, and somebody has to pay for it: it was taken out of the input
/// when the log was read (`codex`).
const PRICES: &[(&[&str], Price)] = &[
    (&["claude-fable-5-2", "claude-mythos-5-2"], Price::of([8.0, 40.0, 0.20, 10.0, 16.0])),
    (&["claude-fable-5-1", "claude-mythos-5-1"], Price::of([10.0, 50.0, 0.25, 12.50, 20.0])),
    (&["claude-fable-5", "claude-mythos-5"], Price::of([10.0, 50.0, 1.0, 12.50, 20.0])),
    (&["claude-opus-5-6", "claude-opus-5-5"], Price::of([4.0, 20.0, 0.20, 5.0, 8.0])),
    (
        &[
            "claude-opus-5",
            "claude-opus-4-8",
            "claude-opus-4-7",
            "claude-opus-4-6",
            "claude-opus-4-5",
        ],
        Price::of([5.0, 25.0, 0.50, 6.25, 10.0]),
    ),
    (&["claude-opus-4-1", "claude-opus-4"], Price::of([15.0, 75.0, 1.50, 18.75, 30.0])),
    (&["claude-sonnet-5-6", "claude-sonnet-5-5"], Price::of([2.0, 10.0, 0.10, 2.50, 4.0])),
    (&["claude-sonnet-5"], Price::of([2.0, 10.0, 0.20, 2.50, 4.0])),
    (
        &["claude-sonnet-4-6", "claude-sonnet-4-5", "claude-sonnet-4"],
        Price::of([3.0, 15.0, 0.30, 3.75, 6.0]),
    ),
    (
        &["claude-haiku-5-5"],
        Price::of([0.10, 0.50, 0.01, 0.125, 0.20]).over(100_000, [0.50, 2.50, 0.05, 0.625, 1.0]),
    ),
    (&["claude-haiku-4-5"], Price::of([1.0, 5.0, 0.10, 1.25, 2.0])),
    (&["gpt-6.3-astra", "gpt-6.2-astra"], Price::of([8.0, 40.0, 0.40, 10.0, 20.0]).and_long()),
    (&["gpt-6-astra"], Price::of([10.0, 50.0, 1.0, 12.50, 25.0]).and_long()),
    (&["gpt-6.2-sol", "gpt-6.1-sol"], Price::of([2.0, 10.0, 0.10, 2.50, 5.0]).and_long()),
    (&["gpt-6-sol"], Price::of([2.0, 10.0, 0.20, 2.50, 5.0]).and_long()),
    (&["gpt-6.1-terra"], Price::of([1.0, 5.0, 0.05, 1.25, 2.50]).and_long()),
    (&["gpt-6-luna"], Price::of([0.10, 0.50, 0.01, 0.125, 0.25]).and_long()),
    (&["gpt-6.2-cyber"], Price::of([40.0, 200.0, 2.0, 50.0, 100.0]).and_long()),
    (&["gpt-6-cyber"], Price::of([20.0, 100.0, 2.0, 25.0, 50.0]).and_long()),
    // "gpt-5.6" is OpenAI's own other name for it.
    (&["gpt-5.6-sol", "gpt-5.6"], Price::of([5.0, 30.0, 0.50, 6.25, 12.50]).and_long()),
    (&["gpt-5.6-terra"], Price::of([2.0, 12.0, 0.20, 2.50, 5.0]).and_long()),
    (&["gpt-5.6-luna"], Price::of([0.20, 1.20, 0.02, 0.25, 0.50]).and_long()),
    (&["gpt-5.6-cyber"], Price::of([12.50, 75.0, 1.25, 15.625, 31.25])),
    (&["gpt-5.5"], Price::of([5.0, 30.0, 0.50, 5.0, 5.0]).and_long()),
    // No cache makes these cheaper.
    (&["gpt-5.5-pro", "gpt-5.4-pro"], Price::of([30.0, 180.0, 30.0, 30.0, 30.0]).and_long()),
    (&["gpt-5.4"], Price::of([2.50, 15.0, 0.25, 2.50, 2.50]).and_long()),
    (&["gpt-5.4-mini"], Price::of([0.75, 4.50, 0.075, 0.75, 0.75])),
    (&["gpt-5.4-nano"], Price::of([0.20, 1.25, 0.02, 0.20, 0.20])),
    (&["gpt-5.3-codex", "gpt-5.2"], Price::of([1.75, 14.0, 0.175, 1.75, 1.75])),
    (&["gpt-5.1"], Price::of([1.25, 10.0, 0.125, 1.25, 1.25])),
    // Shut down and no longer on the page: from the Swift app's table of
    // 2026-10-15. The models' own pages still say the same.
    (&["gpt-5"], Price::of([1.25, 10.0, 0.125, 1.25, 1.25])),
    (&["o4-mini"], Price::of([1.10, 4.40, 0.275, 1.10, 1.10])),
];

/// `None`: the model has no price here.
pub(crate) fn of(model: &str) -> Option<&'static Price> {
    let name = without_date(model).to_ascii_lowercase();
    let (_, price) = PRICES.iter().find(|(names, _)| names.contains(&name.as_str()))?;
    Some(price)
}

/// `claude-opus-4-5-20251101` and `gpt-5-2025-08-07` are one day's of what
/// stands before it.
fn without_date(model: &str) -> &str {
    let is_date = |text: &str, shape: &str| {
        text.bytes().zip(shape.bytes()).all(|(byte, of)| match of {
            b'0' => byte.is_ascii_digit(),
            of => byte == of,
        })
    };
    for shape in ["-00000000", "-0000-00-00"] {
        if let Some(start) = model.len().checked_sub(shape.len())
            && let Some((name, date)) = model.split_at_checked(start)
            && is_date(date, shape)
        {
            return name;
        }
    }
    model
}

/// As a person calls it: "opus 5.5", "haiku 4.5", "gpt 5.6 sol".
pub fn short_name(model: &str) -> String {
    let name = without_date(model);
    let name = name.strip_prefix("anthropic/").unwrap_or(name);
    let name = name.strip_prefix("claude-").unwrap_or(name);
    let is_number = |part: &str| !part.is_empty() && part.bytes().all(|it| it.is_ascii_digit());
    let mut short = String::with_capacity(name.len());
    let mut last = None;
    for part in name.split('-') {
        if let Some(last) = last {
            short.push(if is_number(last) && is_number(part) { '.' } else { ' ' });
        }
        short.push_str(part);
        last = Some(part);
    }
    short
}

#[cfg(test)]
mod tests;
