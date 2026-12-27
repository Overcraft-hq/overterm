//! A value as it stands in the JSON, before anything is masked. It borrows from
//! the bytes and is gone when they have been read; it has no `Debug`.

use std::borrow::{Borrow, Cow};
use std::collections::BTreeMap;

use serde::Deserialize;
use serde_json::value::RawValue;

/// How deep a value goes. Terraform's own are seldom ten levels deep; each level
/// is gone over once more than the one above it.
const DEEPEST: usize = 64;

#[derive(PartialEq)]
pub(crate) enum Json<'a> {
    Null,
    Bool(bool),
    /// As it is written, digit by digit.
    Number(&'a str),
    Text(Cow<'a, str>),
    List(Vec<Json<'a>>),
    Object(BTreeMap<Key<'a>, Json<'a>>),
}

/// A name in an object, borrowed where nothing in it is escaped.
#[derive(Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Key<'a>(#[serde(borrow)] pub(crate) Cow<'a, str>);

impl Borrow<str> for Key<'_> {
    fn borrow(&self) -> &str {
        &self.0
    }
}

/// A value nobody can say anything of: too deep, or no text.
pub(crate) struct Unreadable;

impl From<serde_json::Error> for Unreadable {
    /// What `serde_json` says may quote the value.
    fn from(_: serde_json::Error) -> Self {
        Self
    }
}

impl<'a> Json<'a> {
    pub(crate) fn read(raw: &'a RawValue) -> Result<Self, Unreadable> {
        Self::at(raw, DEEPEST)
    }

    /// What isn't there is `null`, as Terraform has it.
    pub(crate) fn of(raw: Option<&'a RawValue>) -> Result<Self, Unreadable> {
        raw.map_or(Ok(Self::Null), Self::read)
    }

    fn at(raw: &'a RawValue, left: usize) -> Result<Self, Unreadable> {
        let text = raw.get();
        Ok(match text.as_bytes().first() {
            Some(b'n') => Self::Null,
            Some(b't') => Self::Bool(true),
            Some(b'f') => Self::Bool(false),
            Some(b'"') => Self::Text(serde_json::from_str::<Key>(text)?.0),
            Some(b'[' | b'{') if left == 0 => return Err(Unreadable),
            Some(b'[') => {
                let items: Vec<&RawValue> = serde_json::from_str(text)?;
                Self::List(
                    items
                        .into_iter()
                        .map(|item| Self::at(item, left - 1))
                        .collect::<Result<_, _>>()?,
                )
            }
            Some(b'{') => {
                let fields: BTreeMap<Key, &RawValue> = serde_json::from_str(text)?;
                let read = |(key, field)| Ok((key, Self::at(field, left - 1)?));
                Self::Object(fields.into_iter().map(read).collect::<Result<_, Unreadable>>()?)
            }
            _ => Self::Number(text),
        })
    }

    pub(crate) fn is_null(&self) -> bool {
        matches!(self, Self::Null)
    }

    pub(crate) fn field(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Object(fields) => fields.get(name),
            _ => None,
        }
    }

    pub(crate) fn text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// A number that counts something.
    pub(crate) fn count(&self) -> Option<usize> {
        match self {
            Self::Number(number) => number.parse().ok(),
            _ => None,
        }
    }
}

/// What one of Terraform's mirrors says of a value: `true` where the value it
/// stands beside is sensitive (or not known yet), lists and objects as the value
/// has them, down to where that is so.
#[derive(Clone, Copy)]
pub(crate) enum Mark<'t, 'a> {
    None,
    Whole,
    Inside(&'t Json<'a>),
}

impl<'t, 'a> Mark<'t, 'a> {
    /// What `mirror` says of `value`. A mirror that doesn't fit its value, a list
    /// beside an object, marks all of it: which part was meant can't be told.
    pub(crate) fn of(mirror: &'t Json<'a>, value: &Json) -> Self {
        match (mirror, value) {
            (Json::Bool(true), _) => Self::Whole,
            (Json::List(marks), Json::List(items)) => {
                let beyond = marks.get(items.len()..).unwrap_or_default();
                match beyond.iter().any(marks_any) {
                    true => Self::Whole,
                    false => Self::Inside(mirror),
                }
            }
            (Json::Object(_), Json::Object(_)) => Self::Inside(mirror),
            _ if marks_any(mirror) => Self::Whole,
            _ => Self::None,
        }
    }

    pub(crate) fn is_whole(self) -> bool {
        matches!(self, Self::Whole)
    }

    pub(crate) fn item(self, index: usize, item: &Json) -> Self {
        self.further(item, |mirror| match mirror {
            Json::List(marks) => marks.get(index),
            _ => None,
        })
    }

    pub(crate) fn field(self, name: &str, field: &Json) -> Self {
        self.further(field, |mirror| match mirror {
            Json::Object(marks) => marks.get(name),
            _ => None,
        })
    }

    fn further(self, value: &Json, down: impl Fn(&'t Json<'a>) -> Option<&'t Json<'a>>) -> Self {
        match self {
            Self::Inside(mirror) => down(mirror).map_or(Self::None, |mark| Self::of(mark, value)),
            // What is marked whole is marked in every part.
            all => all,
        }
    }

    /// The names it marks, in whole or in part.
    pub(crate) fn names(self) -> impl Iterator<Item = &'t str> {
        let marks = match self {
            Self::Inside(Json::Object(marks)) => Some(marks),
            _ => None,
        };
        let marked = marks.into_iter().flatten().filter(|(_, mark)| marks_any(mark));
        marked.map(|(name, _)| &*name.0)
    }
}

fn marks_any(mirror: &Json) -> bool {
    match mirror {
        Json::Bool(marked) => *marked,
        Json::List(marks) => marks.iter().any(marks_any),
        Json::Object(marks) => marks.values().any(marks_any),
        _ => false,
    }
}

/// Hands on every text and number of `value` that `mark` marks.
pub(crate) fn marked(value: &Json, mark: Mark, found: &mut impl FnMut(&str)) {
    match (value, mark) {
        (_, Mark::None) => {}
        (Json::List(items), _) => {
            for (index, item) in items.iter().enumerate() {
                marked(item, mark.item(index, item), found);
            }
        }
        (Json::Object(fields), _) => {
            for (name, field) in fields {
                marked(field, mark.field(&name.0, field), found);
            }
        }
        (Json::Text(text), Mark::Whole) => found(text),
        (Json::Number(number), Mark::Whole) => found(number),
        _ => {}
    }
}
