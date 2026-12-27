//! What the logs' JSON is read with. It is others' and it moves: a number may
//! come as `4` or `4.0`, a field that was there may be `null`, and neither may
//! cost the rest of the line.

use std::fmt;

use memchr::memmem;
use serde::de::{Deserialize, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};

/// How the agents begin a line.
const BEGINNINGS: [&str; 3] = [r#"{"parentUuid":"#, r#"{"type":""#, r#"{"timestamp":""#];

/// A line's object. An agent that was stopped in the middle of a line leaves
/// its beginning there, and what is written next goes on behind it: that one is
/// whole and it is read.
pub(crate) fn object<'a, T: Deserialize<'a>>(line: &'a [u8]) -> Option<T> {
    if let Ok(whole) = serde_json::from_slice(line) {
        return Some(whole);
    }
    // One inside another object has that one's end behind it, and is none.
    let mut places: Vec<usize> = BEGINNINGS
        .iter()
        .flat_map(|beginning| memmem::find_iter(line, beginning).take(16))
        .filter(|&at| at > 0)
        .collect();
    places.sort_unstable();
    places.into_iter().find_map(|at| serde_json::from_slice(&line[at..]).ok())
}

/// A number, whatever it is written as. What is none is not said.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Number(pub Option<f64>);

impl Number {
    /// A count of tokens: never less than none.
    pub(crate) fn count(self) -> u64 {
        // Beyond what a count may be, `as` stops at the ends.
        self.0.unwrap_or(0.0) as u64
    }
}

impl<'de> Deserialize<'de> for Number {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(AnyNumber)
    }
}

struct AnyNumber;

impl<'de> Visitor<'de> for AnyNumber {
    type Value = Number;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a number")
    }

    fn visit_u64<E>(self, value: u64) -> Result<Number, E> {
        Ok(Number(Some(value as f64)))
    }

    fn visit_i64<E>(self, value: i64) -> Result<Number, E> {
        Ok(Number(Some(value as f64)))
    }

    fn visit_f64<E>(self, value: f64) -> Result<Number, E> {
        Ok(Number(Some(value)))
    }

    fn visit_bool<E>(self, _: bool) -> Result<Number, E> {
        Ok(Number(None))
    }

    fn visit_unit<E>(self) -> Result<Number, E> {
        Ok(Number(None))
    }

    fn visit_str<E>(self, text: &str) -> Result<Number, E> {
        Ok(Number(text.trim().parse().ok().filter(|number: &f64| number.is_finite())))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Number, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(Number(None))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Number, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(Number(None))
    }
}

/// `null` where there should be something is as if it weren't there.
pub(crate) fn or_default<'de, D, T>(from: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::deserialize(from)?.unwrap_or_default())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_read_however_it_is_written() {
        let read = |text| serde_json::from_str::<Vec<Number>>(text).unwrap();
        let numbers = read(r#"[4, 4.5, -3, "7", null, true, "x", [1, 2], {"a": 1}, 1e300]"#);
        let counts: Vec<u64> = numbers.iter().map(|number| number.count()).collect();
        assert_eq!(counts, [4, 4, 0, 7, 0, 0, 0, 0, 0, u64::MAX]);
        assert_eq!(numbers[1].0, Some(4.5));
        assert_eq!(numbers[4].0, None);
    }

    #[test]
    fn what_was_written_behind_a_line_that_was_cut_is_read() {
        #[derive(serde::Deserialize)]
        struct Line {
            n: u32,
        }
        let read = |line: &[u8]| object::<Line>(line).map(|line| line.n);
        assert_eq!(read(br#"{"n":1}"#), Some(1));
        let cut = [
            &br#"{"type":"user","n":1,"message":{"content":[{"type":"text","text":"ka"#[..],
            &"ğ".as_bytes()[..1],
            br#"{"type":"assistant","n":2,"message":{"content":[{"type":"text"}]}}"#,
        ];
        assert_eq!(read(&cut.concat()), Some(2));
        let inside = br#"{"type":"user","n":"none","message":{"type":"text","n":3}}"#;
        assert_eq!(read(inside), None, "one inside another isn't a line");
        assert_eq!(read(b"\0\0\0\0"), None, "what a disk leaves when the power goes");
    }
}
