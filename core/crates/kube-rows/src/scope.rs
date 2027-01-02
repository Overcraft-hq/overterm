//! Where a list looks: in one namespace, in several, or in all of them.

use std::collections::BTreeSet;
use std::fmt;

use crate::kind::Kind;
use crate::status::Status;

/// The namespaces a list is of. However they were picked, the same ones are
/// the same scope.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct Scope(BTreeSet<Box<str>>);

/// How many namespaces are followed one by one. More are listed as one, across
/// the cluster, and only theirs kept.
pub const ONE_BY_ONE: usize = 10;

impl Scope {
    /// All of them.
    pub fn all() -> Self {
        Self::default()
    }

    /// Those of `names`; all of them for none.
    pub fn of<S: AsRef<str>>(names: impl IntoIterator<Item = S>) -> Self {
        Self(
            names
                .into_iter()
                .filter(|name| !name.as_ref().is_empty())
                .map(|name| name.as_ref().into())
                .collect(),
        )
    }

    /// The picked ones in order; none when it is all of them. Kept as these.
    pub fn names(&self) -> impl ExactSizeIterator<Item = &str> {
        self.0.iter().map(|name| &**name)
    }

    pub fn is_all(&self) -> bool {
        self.0.is_empty()
    }

    /// Whether its rows are of more than one namespace, and are to say which.
    pub fn spans(&self) -> bool {
        self.0.len() != 1
    }

    /// Whether an object of `namespace` is in it: one of no namespace always.
    pub fn includes(&self, namespace: Option<&str>) -> bool {
        self.is_all() || namespace.is_none_or(|namespace| self.0.contains(namespace))
    }

    /// What is asked for a list of `kind`: a list in each namespace, or one
    /// across the cluster (`None`).
    pub fn reads(&self, kind: &Kind) -> Vec<Option<&str>> {
        self.reads_by(kind, ONE_BY_ONE)
    }

    /// The same where no more than `most` are to be open for it, for other lists
    /// want theirs too ([`share`](crate::slots::share)).
    pub fn reads_by(&self, kind: &Kind, most: usize) -> Vec<Option<&str>> {
        if !kind.namespaced || self.is_all() || self.0.len() > most.min(ONE_BY_ONE) {
            return vec![None];
        }
        self.names().map(Some).collect()
    }

    /// Whether so many were picked that the whole cluster is listed for them,
    /// which may not be allowed ([`TooMany`]).
    pub fn is_kept_from_all(&self, kind: &Kind) -> bool {
        kind.namespaced && self.0.len() > ONE_BY_ONE
    }

    /// The namespace something that is in one goes to: `preferred` when it was
    /// picked, else the first; `None` for all.
    pub fn one<'a>(&'a self, preferred: Option<&'a str>) -> Option<&'a str> {
        preferred.filter(|name| self.0.contains(*name)).or_else(|| self.names().next())
    }

    /// Short: `All namespaces`, `shop`, `shop +2`.
    pub fn title(&self) -> String {
        match (self.names().next(), self.0.len()) {
            (None, _) => "All namespaces".into(),
            (Some(first), 1) => first.into(),
            (Some(first), count) => format!("{first} +{}", count - 1),
        }
    }
}

/// In a sentence: `all namespaces`, `namespace shop`, `namespaces api, shop`.
impl fmt::Display for Scope {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let names: Vec<_> = self.names().collect();
        match names.len() {
            0 => f.write_str("all namespaces"),
            1 => write!(f, "namespace {}", names[0]),
            _ => write!(f, "namespaces {}", names.join(", ")),
        }
    }
}

/// Too many namespaces to follow one by one, and the cluster may not be listed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TooMany {
    pub picked: usize,
    pub refused: Status,
}

impl fmt::Display for TooMany {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(
            f,
            "{} namespaces are more than the {ONE_BY_ONE} that are followed one by one, so the whole cluster is listed and only theirs \
             shown, and that isn't allowed here ({}). Pick {ONE_BY_ONE} or fewer.",
            self.picked, self.refused
        )
    }
}

impl std::error::Error for TooMany {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scope_has_one_spelling() {
        assert_eq!(Scope::of([""]), Scope::all());
        assert_eq!(Scope::of(["shop", "shop", ""]), Scope::of(["shop"]));
        let several = Scope::of(["payments", "acme-api", "shop"]);
        assert_eq!(several, Scope::of(["shop", "payments", "acme-api"]));
        assert_eq!(several.names().collect::<Vec<_>>(), ["acme-api", "payments", "shop"]);
        assert_eq!(Scope::of(several.names()), several, "as it is kept, and read back");
        assert_eq!(
            [several.title(), Scope::of(["shop"]).title(), Scope::all().title()],
            ["acme-api +2", "shop", "All namespaces"]
        );
        assert_eq!(several.to_string(), "namespaces acme-api, payments, shop");
        assert_eq!(
            [Scope::of(["shop"]).to_string(), Scope::all().to_string()],
            ["namespace shop", "all namespaces"]
        );
        assert!(several.spans() && Scope::all().spans() && !Scope::of(["shop"]).spans());
        assert!(
            several.includes(Some("shop"))
                && !several.includes(Some("default"))
                && several.includes(None)
        );
        assert_eq!(
            [several.one(Some("shop")), several.one(Some("elsewhere")), Scope::all().one(None)],
            [Some("shop"), Some("acme-api"), None]
        );
        assert_eq!(Scope::all().one(Some("shop")), None);
    }

    #[test]
    fn few_are_listed_one_by_one_and_many_as_one() {
        let (pods, nodes) = (Kind::pods(), Kind::new("", "v1", "nodes", false));
        let several = Scope::of(["shop", "acme-api"]);
        assert_eq!(several.reads(&pods), [Some("acme-api"), Some("shop")]);
        assert_eq!((several.reads(&nodes), Scope::all().reads(&pods)), (vec![None], vec![None]));
        let of = |count| Scope::of((0..count).map(|at| format!("n{at}")));
        assert_eq!((of(10).reads(&pods).len(), of(11).reads(&pods)), (10, vec![None]));
        assert!(
            !of(10).is_kept_from_all(&pods)
                && of(11).is_kept_from_all(&pods)
                && !of(11).is_kept_from_all(&nodes)
        );
        // Where several lists share what may be open.
        let names = Some(["acme-api", "shop"].map(Some).to_vec());
        assert_eq!(
            (Some(several.reads_by(&pods, 2)), several.reads_by(&pods, 1)),
            (names, vec![None])
        );
        assert_eq!(of(11).reads_by(&pods, 20), [None]);
        let refused = Status::of_answer(403, None, br#"{"message":"pods is forbidden"}"#);
        assert_eq!(
            TooMany { picked: 11, refused }.to_string(),
            "11 namespaces are more than the 10 that are followed one by one, so the whole cluster is listed and only theirs shown, \
             and that isn't allowed here (pods is forbidden). Pick 10 or fewer."
        );
    }
}
