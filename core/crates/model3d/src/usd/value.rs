//! A USD layer: a tree of prims, each with fields and properties, whichever
//! of its two ways it was written in.

use std::collections::HashMap;

use super::binary::Binary;
use crate::error::Result;
use crate::limits::Job;

/// What a field holds, as far as a drawing asks.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Value {
    /// `None`: no value here, nor any weaker one.
    Blocked,
    Bool(bool),
    Number(f64),
    /// A string or a token.
    Text(String),
    /// `@a/file.usd@`.
    Asset(String),
    /// A vector, a matrix (its rows one after another) or a quaternion (its
    /// real part first).
    Tuple(Vec<f64>),
    Numbers(Numbers),
    Words(Vec<String>),
    Links(Links),
    Map(Vec<(String, Value)>),
    /// A kind nothing here asks for.
    Other,
}

/// An array of numbers, or of vectors or matrices of them, `width` numbers
/// each.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Numbers {
    pub width: usize,
    pub values: Values,
}

/// Points take gigabytes as `f64`, and numbers of points don't fit `f32`.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Values {
    Whole(Vec<i32>),
    Real(Vec<f32>),
}

impl Values {
    pub fn len(&self) -> usize {
        match self {
            Self::Whole(values) => values.len(),
            Self::Real(values) => values.len(),
        }
    }

    pub fn push(&mut self, value: f64) {
        match self {
            Self::Real(values) => values.push(value as f32),
            Self::Whole(values) => {
                let whole = value as i32;
                if f64::from(whole) == value && !(whole == 0 && value.is_sign_negative()) {
                    values.push(whole);
                } else {
                    let mut real = Vec::with_capacity(values.capacity().max(values.len() + 1));
                    real.extend(values.iter().map(|value| *value as f32));
                    real.push(value as f32);
                    *self = Self::Real(real);
                }
            }
        }
    }
}

impl Numbers {
    pub fn vectors<const N: usize>(&self) -> Option<Vec<[f32; N]>> {
        if self.width != N {
            // An empty array doesn't say how wide its vectors are.
            return (self.values.len() == 0).then(Vec::new);
        }
        Some(match &self.values {
            Values::Whole(values) => {
                values.as_chunks::<N>().0.iter().map(|item| item.map(|part| part as f32)).collect()
            }
            Values::Real(values) => values.as_chunks::<N>().0.to_vec(),
        })
    }

    pub fn whole(self) -> Vec<i32> {
        match self.values {
            Values::Whole(values) => values,
            Values::Real(values) => values.into_iter().map(|value| value as i32).collect(),
        }
    }
}

/// Another prim, maybe in another file: a reference's, an inherited class's,
/// a relationship's target.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Link {
    /// Empty for this file.
    pub asset: String,
    /// Empty for the file's default prim.
    pub path: String,
    /// The number of the layer that says so, once layers are put together.
    pub from: usize,
}

/// A list that other layers may add to.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(super) struct Links {
    /// It replaces what weaker layers say.
    pub explicit: Option<Vec<Link>>,
    pub prepended: Vec<Link>,
    pub appended: Vec<Link>,
    pub deleted: Vec<Link>,
}

impl Links {
    /// This layer's opinion put over the weaker ones'.
    pub fn over(self, mut weaker: Vec<Link>) -> Vec<Link> {
        if let Some(explicit) = self.explicit {
            return explicit;
        }
        weaker.retain(|link| {
            ![&self.deleted, &self.prepended, &self.appended].iter().any(|list| list.contains(link))
        });
        let mut out = self.prepended;
        out.append(&mut weaker);
        out.extend(self.appended);
        out
    }
}

impl Value {
    pub fn text(self) -> Option<String> {
        match self {
            Self::Text(text) | Self::Asset(text) => Some(text),
            _ => None,
        }
    }

    pub fn number(&self) -> Option<f64> {
        match self {
            Self::Number(number) => Some(*number),
            Self::Bool(value) => Some(f64::from(u8::from(*value))),
            _ => None,
        }
    }

    pub fn tuple<const N: usize>(&self) -> Option<[f64; N]> {
        match self {
            Self::Tuple(values) => values.as_slice().try_into().ok(),
            _ => None,
        }
    }

    pub fn numbers(self) -> Option<Numbers> {
        match self {
            Self::Numbers(numbers) => Some(numbers),
            _ => None,
        }
    }

    pub fn words(self) -> Vec<String> {
        match self {
            Self::Words(words) => words,
            _ => Vec::new(),
        }
    }

    /// A list of links, however its writer said it: one alone, some between
    /// brackets, `None`.
    pub fn links(self) -> Links {
        let one = |asset: String| Link { asset, ..Link::default() };
        let explicit = match self {
            Self::Links(links) => return links,
            Self::Asset(asset) => vec![one(asset)],
            Self::Words(assets) => assets.into_iter().map(one).collect(),
            _ => Vec::new(),
        };
        Links { explicit: Some(explicit), ..Links::default() }
    }
}

#[derive(Debug, Default)]
pub(super) struct Prim {
    /// Its fields: a number [`Layer::field`] takes.
    pub fields: usize,
    pub children: Vec<(String, usize)>,
    pub by_name: HashMap<String, usize>,
    /// A property's fields.
    pub properties: HashMap<String, usize>,
    pub variants: Vec<Variant>,
}

/// What a prim is when `name` is chosen in `set`.
#[derive(Debug)]
pub(super) struct Variant {
    pub set: String,
    pub name: String,
    pub prim: usize,
}

impl Prim {
    pub fn add_child(&mut self, name: String, prim: usize) {
        if self.by_name.insert(name.clone(), prim).is_none() {
            self.children.push((name, prim));
        }
    }
}

pub(super) type Fields = HashMap<String, Value>;

pub(super) enum Data<'a> {
    Text(Vec<Fields>),
    Binary(Binary<'a>),
}

pub(super) struct Layer<'a> {
    /// The first is the layer itself.
    pub prims: Vec<Prim>,
    pub data: Data<'a>,
}

impl Layer<'_> {
    pub fn field(&self, fields: usize, name: &str, job: &Job) -> Result<Option<Value>> {
        match &self.data {
            Data::Text(all) => Ok(all.get(fields).and_then(|fields| fields.get(name)).cloned()),
            Data::Binary(binary) => binary.field(fields, name, job),
        }
    }
}
