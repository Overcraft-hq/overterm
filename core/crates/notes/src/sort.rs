//! A value's place in a sorted column. Kinds that can't be compared each have
//! their place, so that a column of several has one order.

use std::cmp::{Ordering, Reverse};

use crate::names::Order;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Place {
    Number(Real),
    Duration(Real),
    Date(jiff::Timestamp),
    Words(Order),
    Nothing,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct Real(pub f64);

impl PartialEq for Real {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Real {}

impl PartialOrd for Real {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Real {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.total_cmp(&other.0)
    }
}

/// Up or down. Nothing is last, whichever way.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Directed {
    Up(Place),
    Down(Reverse<Place>),
    Nothing,
}

impl Place {
    pub fn directed(self, is_descending: bool) -> Directed {
        match self {
            Self::Nothing => Directed::Nothing,
            place if is_descending => Directed::Down(Reverse(place)),
            place => Directed::Up(place),
        }
    }
}
