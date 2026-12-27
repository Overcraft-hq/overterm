//! The values that are marked sensitive somewhere, looked for everywhere else.
//!
//! Terraform marks a value where a provider or a variable says so. The same
//! value may stand where nobody does: what a resource gives back of its input,
//! an object's address, what a program prints while a plan is applied.

use std::borrow::Cow;
use std::collections::BTreeSet;

use overterm_masking::MASK;

/// A shorter one stands in other texts by chance, and is an attribute's name by
/// chance; a value equal to it is masked all the same.
const SHORTEST: usize = 4;
/// As much of a long one as is looked for. What begins with so much of it is it.
const LONGEST: usize = 256;

/// Values that must not be shown. They stay in memory, and there is no `Debug`.
#[derive(Clone, Default)]
pub struct Hidden {
    whole: BTreeSet<String>,
    /// What is looked for inside texts, in the order of its bytes.
    parts: Vec<Part>,
    starts: Starts,
}

#[derive(Clone)]
struct Part {
    text: Box<str>,
    /// The longest other part that this one begins with.
    shorter: Option<usize>,
    /// There is more of it than is looked for.
    is_cut: bool,
}

impl Hidden {
    pub fn new(values: impl IntoIterator<Item = String>) -> Self {
        Self::of(values.into_iter().filter(|value| !value.is_empty()).flat_map(forms).collect())
    }

    /// The same for a text that comes a line at a time: a line of a longer one is
    /// hidden by itself too, unless it is as short as a word.
    pub fn by_line(&self) -> Self {
        const SHORTEST_LINE: usize = 8;
        let longer = self.whole.iter().filter(|value| value.contains('\n'));
        let lines = longer.flat_map(|value| value.lines()).map(str::trim);
        let lines = lines.filter(|line| line.len() >= SHORTEST_LINE).map(str::to_owned);
        Self::of(self.whole.iter().cloned().chain(lines).collect())
    }

    fn of(whole: BTreeSet<String>) -> Self {
        let mut parts: Vec<Part> = Vec::new();
        // In the order of its bytes, a text comes after all it begins with.
        let mut within: Vec<usize> = Vec::new();
        for value in whole.iter().filter(|value| value.len() >= SHORTEST) {
            let text = &value[..value.floor_char_boundary(LONGEST)];
            let is_cut = text.len() < value.len();
            if let Some(last) = parts.last_mut().filter(|last| &*last.text == text) {
                last.is_cut |= is_cut;
                continue;
            }
            while within.last().is_some_and(|&part| !text.starts_with(&*parts[part].text)) {
                within.pop();
            }
            let shorter = within.last().copied();
            within.push(parts.len());
            parts.push(Part { text: text.into(), shorter, is_cut });
        }
        let starts = Starts::of(&parts);
        Self { whole, parts, starts }
    }

    pub fn is_empty(&self) -> bool {
        self.whole.is_empty()
    }

    /// Whether `text` is one of them or has one in it.
    pub fn is_in(&self, text: &str) -> bool {
        self.whole.contains(text) || (0..text.len()).any(|at| self.longest_at(text, at).is_some())
    }

    /// `text` with a mask wherever one of them stands. For a name or a sentence:
    /// one too short to be looked for stays, though it be all there is.
    pub fn redact<'t>(&self, text: &'t str) -> Cow<'t, str> {
        let mut out = String::new();
        // What is copied, and where what is masked now ends.
        let (mut copied, mut end) = (0, None::<usize>);
        for at in 0..text.len() {
            if let Some(until) = end.filter(|&until| until == at) {
                (copied, end) = (until, None);
            }
            let Some(found) = self.longest_at(text, at) else { continue };
            if end.is_none() {
                out.push_str(&text[copied..at]);
                out.push_str(MASK);
            }
            // Two that overlap are one.
            end = end.max(Some(at + found));
        }
        match (end, copied) {
            (None, 0) => text.into(),
            (end, _) => {
                out.push_str(&text[end.unwrap_or(copied)..]);
                out.into()
            }
        }
    }

    /// How much of `text` from `at` on is one of them, the longest there is.
    fn longest_at(&self, text: &str, at: usize) -> Option<usize> {
        let rest = &text.as_bytes()[at..];
        if !self.starts.may_be(rest) {
            return None;
        }
        // All that `rest` begins with come before it, and the last of those
        // before it begins with every one of them.
        let after = self.parts.partition_point(|part| part.text.as_bytes() <= rest);
        let mut part = &self.parts[after.checked_sub(1)?];
        let same = part.text.bytes().zip(rest).take_while(|(a, b)| a == *b).count();
        while part.text.len() > same {
            part = &self.parts[part.shorter?];
        }
        Some(if part.is_cut { rest.len() } else { part.text.len() })
    }
}

/// A value as others write it too: without the space around it, and as it stands
/// inside a text of JSON, as Terraform's `jsonencode` and others make one.
fn forms(value: String) -> Vec<String> {
    let mut forms = Vec::new();
    let trimmed = value.trim();
    if trimmed.len() >= SHORTEST {
        let quoted = serde_json::to_string(trimmed).unwrap_or_default();
        let quoted = quoted.trim_start_matches('"').strip_suffix('"').unwrap_or_default();
        if quoted != trimmed {
            forms.push(quoted.to_owned());
        }
        let encoded =
            quoted.replace('<', "\\u003c").replace('>', "\\u003e").replace('&', "\\u0026");
        if encoded != quoted {
            forms.push(encoded);
        }
        if trimmed.len() < value.len() {
            forms.push(trimmed.to_owned());
        }
    }
    forms.push(value);
    forms
}

/// Which four bytes one of them may begin with: most places of a text are
/// passed over by this alone.
#[derive(Clone, Default)]
struct Starts(Vec<u64>);

impl Starts {
    const BITS: u32 = 16;

    fn of(parts: &[Part]) -> Self {
        if parts.is_empty() {
            return Self::default();
        }
        let mut bits = vec![0; 1 << (Self::BITS - 6)];
        for place in parts.iter().filter_map(|part| Self::place(part.text.as_bytes())) {
            bits[place >> 6] |= 1 << (place & 63);
        }
        Self(bits)
    }

    fn place(bytes: &[u8]) -> Option<usize> {
        let start = u32::from_le_bytes(*bytes.first_chunk()?);
        Some((start.wrapping_mul(0x9E37_79B1) >> (32 - Self::BITS)) as usize)
    }

    fn may_be(&self, bytes: &[u8]) -> bool {
        Self::place(bytes).is_some_and(|place| {
            self.0.get(place >> 6).is_some_and(|bits| bits >> (place & 63) & 1 == 1)
        })
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    fn hidden(values: &[&str]) -> Hidden {
        Hidden::new(values.iter().map(|&value| value.to_owned()))
    }

    #[test]
    fn it_is_masked_before_what_looks_like_a_credential() {
        let hidden = hidden(&["acme-pw-1234", "pw"]);
        let text = "url https://u:acme-pw-1234@acme.example/x";
        assert_eq!(hidden.redact(text), "url https://u:••••••@acme.example/x");
        assert_eq!(hidden.redact("acme-pw-1234 and acme-pw-1234."), "•••••• and ••••••.");
        assert_eq!(hidden.redact("pw stays: too short"), "pw stays: too short");
        assert!(hidden.is_in("pw"), "but a value that is no more than it is one");
        assert!(hidden.is_in("xxacme-pw-1234yy"));
        assert!(!hidden.is_in("acme-pw-123"));
        assert_eq!(Hidden::default().redact("acme"), "acme");
        assert!(!Hidden::default().is_in("acme"));
    }

    #[test]
    fn the_longest_is_masked_and_two_that_overlap_are_one() {
        let nested = hidden(&["acme-long-secret", "acme"]);
        assert_eq!(nested.redact("[acme-long-secret] [acme-long]"), "[••••••] [••••••-long]");
        let overlapping = hidden(&["abcd-ef", "ef-ghijkl"]);
        assert_eq!(overlapping.redact("x abcd-ef-ghijkl y"), "x •••••• y");
        assert_eq!(overlapping.redact("abcd-efef-ghijkl"), "••••••••••••", "one after the other");
        // The one right before a text in their order isn't one it begins with.
        assert_eq!(hidden(&["acme", "acme-a", "acme-b"]).redact("acme-c"), "••••••-c");
        assert_eq!(hidden(&["şifre-ü"]).redact("a şifre-ü ü"), "a •••••• ü");
    }

    #[test]
    fn it_is_found_as_others_write_it() {
        let key = "-----BEGIN KEY-----\nabc<\"d\n-----END KEY-----\n";
        let hidden = hidden(&[key]);
        for text in [
            key.to_owned(),
            format!("x {} y", key.trim()),
            serde_json::to_string(key).unwrap(),
            serde_json::to_string(key).unwrap().replace('<', "\\u003c"),
        ] {
            assert!(hidden.is_in(&text), "{text}");
            assert!(!hidden.redact(&text).contains("abc"), "{text}");
        }
    }

    #[test]
    fn a_long_one_is_known_by_how_it_begins() {
        let long = "0123456789".repeat(100);
        let hidden = hidden(&[&long]);
        assert!(hidden.is_in(&format!("a {long}")));
        assert!(hidden.is_in(&long[..LONGEST]) && !hidden.is_in(&long[..LONGEST - 1]));
        assert_eq!(hidden.redact(&format!("a {long} b")), "a ••••••", "and hides all after it");
    }

    proptest! {
        #[test]
        fn nothing_of_them_is_left(
            values in prop::collection::vec("[ab]{1,6}|[aü\"]{2,5}", 0..6),
            text in "[abü\" ]{0,40}",
        ) {
            let hidden = Hidden::new(values.clone());
            let plainly = values.iter().any(|value| {
                *value == text || value.len() >= SHORTEST && text.contains(&**value)
            });
            prop_assert!(!plainly || hidden.is_in(&text));
            let shown = hidden.redact(&text);
            prop_assert!(shown == text || hidden.is_in(&text));
            for value in values.iter().filter(|value| value.len() >= SHORTEST) {
                prop_assert!(!shown.contains(&**value), "{} in {}", value, shown);
            }
        }
    }
}
