//! Which columns a list shows.

use std::fmt;
use std::str::FromStr;

/// A column of a list: one of the server's, by its place in the Table, or one
/// that is put beside them. As it is kept: `c2`, `namespace`, `hint.status`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ColumnId {
    Cell(usize),
    /// Where rows of several namespaces are listed, as `kubectl get -A` has it.
    Namespace,
    /// Deployments', read off their counts.
    Status,
}

impl fmt::Display for ColumnId {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Cell(at) => write!(f, "c{at}"),
            Self::Namespace => f.write_str("namespace"),
            Self::Status => f.write_str("hint.status"),
        }
    }
}

impl FromStr for ColumnId {
    type Err = ();

    fn from_str(text: &str) -> Result<Self, ()> {
        match text {
            "namespace" => Ok(Self::Namespace),
            "hint.status" => Ok(Self::Status),
            _ => text.strip_prefix('c').and_then(|at| at.parse().ok()).map(Self::Cell).ok_or(()),
        }
    }
}
