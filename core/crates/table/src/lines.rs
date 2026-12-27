//! JSON Lines: an object a line. Its keys are the columns, in the order they
//! are first met; a line that is no object is no row.

use std::borrow::Cow;
use std::fmt;

use serde::de::{Deserializer, IgnoredAny, MapAccess, Visitor};
use serde_json::value::RawValue;

/// A longer line is no row: it has to be in memory to be read.
pub(crate) const LINE: usize = 16 << 20;

/// Tells `each` of every key of the object in `line`. False where that is no
/// object; some keys may have been told by then.
pub(crate) fn keys(line: &[u8], mut each: impl FnMut(&str)) -> bool {
    walk::<IgnoredAny>(line, |key, _| each(key))
}

/// And of its value, as a cell shows it: a string without its quotes, null as
/// none, anything else as it is written.
pub(crate) fn values(line: &[u8], mut each: impl FnMut(&str, Option<Cow<str>>)) -> bool {
    walk::<&RawValue>(line, |key, value| {
        let written = value.get();
        let shown = match written.as_bytes().first() {
            Some(b'"') => serde_json::from_str::<String>(written).ok().map(Cow::Owned),
            _ if written == "null" => None,
            _ => Some(Cow::Borrowed(written)),
        };
        each(key, shown);
    })
}

fn walk<'a, V: serde::Deserialize<'a>>(line: &'a [u8], each: impl FnMut(&str, V)) -> bool {
    let mut from = serde_json::Deserializer::from_slice(line);
    let object = Object(each, std::marker::PhantomData);
    from.deserialize_map(object).is_ok() && from.end().is_ok()
}

struct Object<F, V>(F, std::marker::PhantomData<V>);

impl<'a, V: serde::Deserialize<'a>, F: FnMut(&str, V)> Visitor<'a> for Object<F, V> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("an object")
    }

    fn visit_map<M: MapAccess<'a>>(mut self, mut map: M) -> Result<(), M::Error> {
        while let Some(Key(key)) = map.next_key()? {
            (self.0)(&key, map.next_value()?);
        }
        Ok(())
    }
}

/// Borrowed where nothing in it is escaped.
struct Key<'a>(Cow<'a, str>);

impl<'a> serde::Deserialize<'a> for Key<'a> {
    fn deserialize<D: Deserializer<'a>>(from: D) -> Result<Self, D::Error> {
        struct Words;
        impl<'a> Visitor<'a> for Words {
            type Value = Key<'a>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a key")
            }

            fn visit_borrowed_str<E>(self, key: &'a str) -> Result<Key<'a>, E> {
                Ok(Key(Cow::Borrowed(key)))
            }

            fn visit_str<E>(self, key: &str) -> Result<Key<'a>, E> {
                Ok(Key(Cow::Owned(key.to_owned())))
            }
        }
        from.deserialize_str(Words)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(line: &str) -> Option<Vec<(String, Option<String>)>> {
        let mut all = Vec::new();
        values(line.as_bytes(), |key, value| all.push((key.into(), value.map(Into::into))))
            .then_some(all)
    }

    #[test]
    fn a_value_is_shown_as_it_is_written() {
        let line = r#"{"a":1.50,"b\n":"x\ty","n":null,"t":true,"l":[1, {"a":2}],"i":12345678901234567890}"#;
        let all = read(line).unwrap();
        let shown: Vec<_> = all.iter().map(|(key, value)| (&**key, value.as_deref())).collect();
        let expected = [
            ("a", Some("1.50")),
            ("b\n", Some("x\ty")),
            ("n", None),
            ("t", Some("true")),
            ("l", Some(r#"[1, {"a":2}]"#)),
            ("i", Some("12345678901234567890")),
        ];
        assert_eq!(shown, expected);
    }

    #[test]
    fn what_is_no_object_is_no_row() {
        for line in ["", "1", "[1]", "null", r#"{"a":1"#, r#"{"a":1} x"#, "{a:1}", "\u{FEFF}"] {
            assert_eq!(read(line), None, "{line}");
            assert!(!keys(line.as_bytes(), |_| ()), "{line}");
        }
        // Lists in one another, as deep as a line is long: no call for each.
        let deep = format!("{{\"a\":{}{}}}", "[".repeat(100_000), "]".repeat(100_000));
        let _ = keys(deep.as_bytes(), |_| ());
        let _ = read(&deep);
    }
}
