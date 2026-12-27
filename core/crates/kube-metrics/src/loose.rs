//! JSON read as somebody else means it: a value of another shape is left out alone, as if
//! its key were not there, and an entry of a list too.

use serde::de::{Deserialize, Deserializer};
use serde_json::value::RawValue;

/// A field, if it has the shape of a `T`.
pub(crate) fn field<'de, T, D>(value: D) -> Result<Option<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    let raw = <&RawValue>::deserialize(value)?;
    Ok(serde_json::from_str(raw.get()).ok())
}

/// The entries of a list that have the shape of a `T`; none of what is no list.
pub(crate) fn list<'de, T, D>(value: D) -> Result<Vec<T>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    let raw = <&RawValue>::deserialize(value)?;
    let entries: Vec<&RawValue> = serde_json::from_str(raw.get()).unwrap_or_default();
    Ok(entries.into_iter().filter_map(|entry| serde_json::from_str(entry.get()).ok()).collect())
}
