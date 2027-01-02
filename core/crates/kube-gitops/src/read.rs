//! An object read as it goes by: only what a [`records!`] names, and nothing of
//! the rest is ever kept, looked at or turned into text.
//!
//! The names are the whole of what may be read, so they are in one place and a
//! test holds them to a list somebody went through. A value of another shape is
//! left out, as if its key were not there.

use std::borrow::Cow;
use std::marker::PhantomData;

use overterm_kube_rows::json::{Given, Key, Take, skip, text, whole};
use overterm_kube_rows::time;
use overterm_masking::{scrub, url};
use serde::Deserialize;
use serde::de::{DeserializeSeed, Deserializer, MapAccess, SeqAccess};
use serde_json::value::RawValue;

use crate::plain::plain;
use crate::{message, time as spans};

/// What can be made of a value; `None` where it has another shape.
pub(crate) trait Field: Sized {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error>;
}

/// A [`Field`] as `serde` hands it on.
pub(crate) struct Read<T>(pub(crate) Option<T>);

impl<'de, T: Field> Deserialize<'de> for Read<T> {
    fn deserialize<D: Deserializer<'de>>(value: D) -> Result<Self, D::Error> {
        T::read(value).map(Read)
    }
}

/// An object's keys, those that are read and no other.
pub(crate) trait Record: Default {
    fn take<'de, A: MapAccess<'de>>(&mut self, key: &str, object: &mut A) -> Result<(), A::Error>;
}

/// Reads a `T` where an object is.
pub(crate) fn record<'de, T: Record, D: Deserializer<'de>>(
    value: D,
) -> Result<Option<T>, D::Error> {
    struct Fill<'a, T>(&'a mut Option<T>);
    impl<'de, T: Record> Take<'de> for Fill<'_, T> {
        fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
            let record = self.0.insert(T::default());
            while let Some(Key(key)) = object.next_key()? {
                record.take(&key, &mut object)?;
            }
            Ok(())
        }
    }
    let mut out = None;
    Given(Fill(&mut out)).deserialize(value)?;
    Ok(out)
}

/// Hands each entry of a list to `each`, one of another shape as `None`: the
/// place it has in its list may say what it belongs to. `None` for what is no
/// list.
pub(crate) fn entries<'de, T: Field, D: Deserializer<'de>>(
    value: D,
    each: impl FnMut(Option<T>),
) -> Result<Option<()>, D::Error> {
    struct Every<'a, T, F>(&'a mut bool, F, PhantomData<T>);
    impl<'de, T: Field, F: FnMut(Option<T>)> Take<'de> for Every<'_, T, F> {
        fn list<A: SeqAccess<'de>>(mut self, mut list: A) -> Result<(), A::Error> {
            *self.0 = true;
            while let Some(Read(entry)) = list.next_element::<Read<T>>()? {
                self.1(entry);
            }
            Ok(())
        }
    }
    let mut is_list = false;
    Given(Every(&mut is_list, each, PhantomData)).deserialize(value)?;
    Ok(is_list.then_some(()))
}

/// Records, each with the keys that are read of it. Every field is an `Option`.
macro_rules! records {
    ($($(#[$note:meta])* $name:ident { $($(#[$on:meta])* $field:ident: $type:ty = $key:literal,)* })*) => {
        $(
            $(#[$note])*
            #[derive(Debug, Default)]
            pub(crate) struct $name { $($(#[$on])* pub(crate) $field: Option<$type>,)* }

            impl $crate::read::Record for $name {
                fn take<'de, A: serde::de::MapAccess<'de>>(
                    &mut self,
                    key: &str,
                    object: &mut A,
                ) -> Result<(), A::Error> {
                    match key {
                        $($key => self.$field = object.next_value::<$crate::read::Read<$type>>()?.0,)*
                        _ => $crate::read::pass_over(object)?,
                    }
                    Ok(())
                }
            }

            impl $crate::read::Field for $name {
                fn read<'de, D: serde::de::Deserializer<'de>>(
                    value: D,
                ) -> Result<Option<Self>, D::Error> {
                    $crate::read::record(value)
                }
            }
        )*

        /// Every key that is read, by the record it is read into.
        #[cfg(test)]
        pub(crate) const KEYS: &[(&str, &[&str])] = &[$((stringify!($name), &[$($key),*])),*];
    };
}
pub(crate) use records;

pub(crate) fn pass_over<'de, A: MapAccess<'de>>(object: &mut A) -> Result<(), A::Error> {
    skip(object)
}

/// The longest name, path or revision: one that is longer is none, for the start
/// of it would be another.
const LONGEST: usize = 4 * 1024;

/// `text` as it may be shown, if it is a name's or an address's length.
fn word(text: &str) -> Option<Cow<'_, str>> {
    let text = match plain(text) {
        Cow::Borrowed(text) => Cow::Borrowed(text.trim()),
        Cow::Owned(text) => Cow::Owned(text.trim().to_owned()),
    };
    (!text.is_empty() && text.len() <= LONGEST).then_some(text)
}
/// How many entries of a list are kept. No object has so many sources,
/// conditions or dependencies; one that says it has is hostile.
const MOST: usize = 256;

/// A value's text, whatever `made` makes of it; `None` for what is no text.
fn of_text<'de, T, D: Deserializer<'de>>(
    value: D,
    made: impl FnOnce(&str) -> Option<T>,
) -> Result<Option<T>, D::Error> {
    let raw = <&RawValue>::deserialize(value)?;
    Ok(text(raw).and_then(|text| made(&text)))
}

/// A name, a word, a path. An address in it loses its password.
impl Field for String {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        of_text(value, |text| Some(url::without_credentials(&word(text)?).into_owned()))
    }
}

/// Where something is fetched from or deployed to: without its user and
/// password, and what signs in in its query masked.
#[derive(Debug, Default)]
pub(crate) struct Address(pub(crate) String);

impl Field for Address {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        of_text(value, |text| {
            let text = word(text)?;
            let address = url::without_userinfo(&text);
            let (place, query) =
                address.split_at(address.find(['?', '#']).unwrap_or(address.len()));
            Some(Self(format!("{place}{}", scrub(query))))
        })
    }
}

/// A text that somebody else reads, and that is worth nothing where they can't:
/// as it is written, for what isn't seen in it makes it another.
#[derive(Debug, Default)]
pub(crate) struct Verbatim(pub(crate) String);

impl Field for Verbatim {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        of_text(value, |text| (text.len() <= LONGEST).then(|| Self(text.to_owned())))
    }
}

/// What somebody says of how it went: as much of it as may be kept.
#[derive(Debug, Default)]
pub(crate) struct Message(pub(crate) String);

impl Field for Message {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        of_text(value, |text| Some(Self(message::kept(text))).filter(|kept| !kept.0.is_empty()))
    }
}

/// A moment, in milliseconds since 1970.
#[derive(Debug, Default)]
pub(crate) struct Moment(pub(crate) i64);

impl Field for Moment {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        of_text(value, |text| time::parse(text).map(Self))
    }
}

/// How long, in milliseconds.
#[derive(Debug, Default)]
pub(crate) struct Span(pub(crate) i64);

impl Field for Span {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        of_text(value, |text| spans::span(text).map(Self))
    }
}

impl Field for i64 {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        <&RawValue>::deserialize(value).map(whole)
    }
}

impl Field for bool {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        Ok(match <&RawValue>::deserialize(value)?.get() {
            "true" => Some(true),
            "false" => Some(false),
            _ => None,
        })
    }
}

/// That something is there, and nothing of what it is.
#[derive(Debug, Default)]
pub(crate) struct There;

impl Field for There {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        Ok((<&RawValue>::deserialize(value)?.get() != "null").then_some(Self))
    }
}

impl<T: Field> Field for Box<T> {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        Ok(T::read(value)?.map(Self::new))
    }
}

/// The first [`MOST`]; one of another shape as an empty one.
impl<T: Field + Default> Field for Vec<T> {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        let mut kept = Self::new();
        let read = entries(value, |entry: Option<T>| {
            if kept.len() < MOST {
                kept.push(entry.unwrap_or_default());
            }
        })?;
        Ok(read.map(|()| kept))
    }
}
