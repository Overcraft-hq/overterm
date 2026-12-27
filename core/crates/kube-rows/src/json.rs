//! JSON that nobody vouches for, read as it goes by.
//!
//! A value of another shape than expected is left out, as if its key were not
//! there, and never an error: one odd field of one object doesn't lose the
//! list. Only what is not JSON at all is refused. What is not asked for is
//! passed over without a stack, however deep it goes, and nothing of it is
//! kept; what is asked for is a few levels deep, and `serde_json` refuses more
//! than 128.
//!
//! For the crates beside this one that read other parts of a cluster's objects.

use std::borrow::Cow;
use std::collections::BTreeMap;
use std::fmt;

use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::value::RawValue;

use crate::url;

/// Who takes an object or a list, where one is expected.
pub trait Take<'de>: Sized {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while object.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(())
    }

    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        while list.next_element::<IgnoredAny>()?.is_some() {}
        Ok(())
    }
}

/// A value for `T` if it has the shape `T` takes, and for nobody otherwise.
pub struct Given<T>(pub T);

impl<'de, T: Take<'de>> DeserializeSeed<'de> for Given<T> {
    type Value = ();

    fn deserialize<D: Deserializer<'de>>(self, value: D) -> Result<(), D::Error> {
        value.deserialize_any(self)
    }
}

impl<'de, T: Take<'de>> Visitor<'de> for Given<T> {
    type Value = ();

    fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("any value")
    }

    fn visit_map<A: MapAccess<'de>>(self, object: A) -> Result<(), A::Error> {
        self.0.object(object)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, list: A) -> Result<(), A::Error> {
        self.0.list(list)
    }

    fn visit_bool<E>(self, _: bool) -> Result<(), E> {
        Ok(())
    }

    fn visit_i64<E>(self, _: i64) -> Result<(), E> {
        Ok(())
    }

    fn visit_u64<E>(self, _: u64) -> Result<(), E> {
        Ok(())
    }

    fn visit_f64<E>(self, _: f64) -> Result<(), E> {
        Ok(())
    }

    fn visit_str<E>(self, _: &str) -> Result<(), E> {
        Ok(())
    }

    fn visit_unit<E>(self) -> Result<(), E> {
        Ok(())
    }
}

/// An object's key, borrowed from the bytes unless it has an escape in it.
pub struct Key<'de>(pub Cow<'de, str>);

impl<'de> Deserialize<'de> for Key<'de> {
    fn deserialize<D: Deserializer<'de>>(key: D) -> Result<Self, D::Error> {
        struct AsKey;
        impl<'de> Visitor<'de> for AsKey {
            type Value = Key<'de>;

            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("a key")
            }

            fn visit_borrowed_str<E>(self, key: &'de str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Borrowed(key)))
            }

            fn visit_str<E>(self, key: &str) -> Result<Key<'de>, E> {
                Ok(Key(Cow::Owned(key.to_owned())))
            }
        }
        key.deserialize_str(AsKey)
    }
}

/// The next value as it is written.
pub(crate) fn raw<'de, A: MapAccess<'de>>(object: &mut A) -> Result<&'de RawValue, A::Error> {
    object.next_value()
}

/// The next value is passed over.
pub fn skip<'de, A: MapAccess<'de>>(object: &mut A) -> Result<(), A::Error> {
    object.next_value::<IgnoredAny>().map(|_| ())
}

/// A string's text; `None` for anything else.
pub fn text(raw: &RawValue) -> Option<Cow<'_, str>> {
    let inside = raw.get().strip_prefix('"')?.strip_suffix('"')?;
    if !inside.contains('\\') {
        return Some(Cow::Borrowed(inside));
    }
    // Half a surrogate pair is the one escape that says no character: such a
    // text stays as it was written.
    Some(serde_json::from_str(raw.get()).map_or(Cow::Borrowed(inside), Cow::Owned))
}

/// The next value's text, no longer than `most` bytes.
pub(crate) fn owned<'de, A: MapAccess<'de>>(
    object: &mut A,
    most: usize,
) -> Result<Option<String>, A::Error> {
    Ok(text(raw(object)?).map(|text| cut(&text, most).to_owned()))
}

/// A whole number, also one written `3.0`; `None` for anything else.
pub fn whole(raw: &RawValue) -> Option<i64> {
    let raw = raw.get();
    raw.parse().ok().or_else(|| {
        raw.parse::<f64>().ok().filter(|n| n.fract() == 0.0 && n.abs() < 1e15).map(|n| n as i64)
    })
}

/// The start of `text`, at most `most` bytes of it, whole characters.
pub(crate) fn cut(text: &str, most: usize) -> &str {
    &text[..text.floor_char_boundary(most)]
}

/// An object or a list as text: its keys in order, no spaces, slashes as they
/// are. With `careful`, the URLs in it lose their userinfo.
pub(crate) fn write_compact(raw: &RawValue, careful: bool, out: &mut String) {
    // A cell this long or deep is no cell to read, and every level is read
    // again from its start.
    const LONGEST: usize = 256 * 1024;
    const DEEPEST: usize = 32;
    let start = out.len();
    if raw.get().len() > LONGEST || write_value(raw, careful, DEEPEST, out).is_none() {
        out.truncate(start);
        out.push('…');
    }
}

fn write_value(raw: &RawValue, careful: bool, deeper: usize, out: &mut String) -> Option<()> {
    match raw.get().as_bytes().first()? {
        b'{' => {
            let inside: BTreeMap<Cow<str>, &RawValue> = serde_json::from_str(raw.get()).ok()?;
            out.push('{');
            for (at, (key, value)) in inside.into_iter().enumerate() {
                out.push_str(if at == 0 { "" } else { "," });
                write_text(&key, careful, out);
                out.push(':');
                write_value(value, careful, deeper.checked_sub(1)?, out)?;
            }
            out.push('}');
        }
        b'[' => {
            let inside: Vec<&RawValue> = serde_json::from_str(raw.get()).ok()?;
            out.push('[');
            for (at, value) in inside.into_iter().enumerate() {
                out.push_str(if at == 0 { "" } else { "," });
                write_value(value, careful, deeper.checked_sub(1)?, out)?;
            }
            out.push(']');
        }
        b'"' => write_text(&text(raw)?, careful, out),
        _ => out.push_str(raw.get()),
    }
    Some(())
}

fn write_text(text: &str, careful: bool, out: &mut String) {
    let text = if careful { url::without_credentials(text) } else { Cow::Borrowed(text) };
    out.push_str(&serde_json::Value::from(&*text).to_string());
}
