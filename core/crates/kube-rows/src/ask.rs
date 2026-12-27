//! What is asked of the API server for a list and for its changes: paths and
//! headers as plain values. Who sends them is not here.
//!
//! Rows only are asked for, never the objects: of 10,000 pods that is one
//! hundredth of the bytes. Their metadata comes along across all namespaces,
//! for there it alone says which one a row is in, and where someone asks for
//! it.

use std::fmt::Write as _;

use crate::kind::{Kind, Known, escaped};
use crate::row::Keep;
use crate::rows::Limits;
use crate::selectors::Selectors;
use crate::status::Status;
use crate::table::{Malformed, Reader, Table};

/// A GET.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The path with its query, all in it escaped.
    pub path: String,
    pub accept: &'static str,
}

/// A Table; or, from a server that has none for the kind, its plain list.
const TABLE: &str = "application/json;as=Table;v=v1;g=meta.k8s.io, application/json";
/// A Table or nothing.
const ONLY_TABLE: &str = "application/json;as=Table;v=v1;g=meta.k8s.io";

/// What comes with each row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Carried {
    #[default]
    Nothing,
    /// For labels, for the time to the second.
    Metadata,
    /// For conditions, and only for a kind with few objects.
    Object,
}

/// A list of one kind, in one namespace or across the cluster.
#[derive(Clone, Debug)]
pub struct Listing {
    kind: Kind,
    namespace: Option<String>,
    selectors: Selectors,
    carried: Carried,
    keep: Option<Keep>,
}

/// How many rows a page has: `kubectl`'s own number.
const PAGE: &str = "500";

impl Listing {
    /// `namespace`: one of [`Scope::reads`](crate::scope::Scope::reads).
    pub fn new(kind: Kind, namespace: Option<&str>) -> Self {
        let namespace = namespace.filter(|_| kind.namespaced).map(Into::into);
        let (selectors, carried) = (Selectors::default(), Carried::Nothing);
        Self { kind, namespace, selectors, carried, keep: None }
    }

    /// Only what `selectors` hold.
    pub fn of(self, selectors: Selectors) -> Self {
        Self { selectors, ..self }
    }

    /// With more than the rows. A Secret's list never has more: its values, and
    /// `kubectl`'s copy of them among its annotations, are not asked for.
    pub fn with(self, carried: Carried) -> Self {
        Self { carried, ..self }
    }

    /// With the objects' metadata, and what `keep` makes of it kept in the rows.
    /// A Secret's rows keep nothing.
    pub fn keeping(self, keep: Keep) -> Self {
        Self { keep: Some(keep), ..self }
    }

    pub fn kind(&self) -> &Kind {
        &self.kind
    }

    /// Reads what comes back.
    pub fn reader(&self) -> Reader {
        Reader::new(&self.kind, self.namespace.as_deref()).keeping(self.keep)
    }

    /// A page of the list: the first, or the one that begins at `next`.
    pub fn page(&self, next: Option<&str>) -> Ask {
        self.ask(&[("limit", Some(PAGE)), ("continue", next)])
    }

    /// Its first `most` and no more, for what is only looked at and never kept: a
    /// server that has no Tables is not to send whole objects for that.
    pub fn first(&self, most: usize) -> Ask {
        Ask { accept: ONLY_TABLE, ..self.ask(&[("limit", Some(&most.to_string()))]) }
    }

    /// The changes since `version`. The server ends the watch after `seconds`,
    /// which is to differ from watch to watch: all ended at once, they would all
    /// begin again at once.
    pub fn watch(&self, version: &str, seconds: u32) -> Ask {
        let seconds = seconds.to_string();
        let from = [("resourceVersion", Some(version)), ("allowWatchBookmarks", Some("true"))];
        self.ask(&[[("watch", Some("1")), ("timeoutSeconds", Some(&seconds))], from].concat())
    }

    /// The list and its changes in one: every object there is, a bookmark that
    /// says these were all, then what changes. Not every server has it
    /// ([`serves_streams`]), and one may refuse it all the same
    /// ([`refuses_streams`]).
    pub fn stream(&self, seconds: u32) -> Ask {
        let seconds = seconds.to_string();
        let whole =
            [("sendInitialEvents", Some("true")), ("resourceVersionMatch", Some("NotOlderThan"))];
        let first = [
            ("watch", Some("1")),
            ("timeoutSeconds", Some(&*seconds)),
            ("allowWatchBookmarks", Some("true")),
        ];
        self.ask(&[&first[..], &whole].concat())
    }

    fn ask(&self, items: &[(&str, Option<&str>)]) -> Ask {
        let is_secret = self.kind.known() == Known::Secrets;
        let across = self.kind.namespaced && self.namespace.is_none();
        // Across all namespaces only an object's metadata says where it is.
        let kept = self.keep.map_or(Carried::Nothing, |_| Carried::Metadata);
        let carried = match self.carried.max(kept) {
            _ if is_secret && !across => Carried::Nothing,
            Carried::Object if !is_secret => Carried::Object,
            Carried::Nothing if !across => Carried::Nothing,
            _ => Carried::Metadata,
        };
        let include = match carried {
            Carried::Nothing => "None",
            Carried::Metadata => "Metadata",
            Carried::Object => "Object",
        };
        let asked = [
            ("labelSelector", self.selectors.label.as_deref()),
            ("fieldSelector", self.selectors.field.as_deref()),
            ("includeObject", Some(include)),
        ];
        let mut path = self.kind.path(self.namespace.as_deref());
        for (at, (name, value)) in items
            .iter()
            .chain(&asked)
            .filter_map(|(name, value)| Some((name, (*value)?)))
            .enumerate()
        {
            let _ = write!(path, "{}{name}={}", if at == 0 { '?' } else { '&' }, escaped(value));
        }
        // The plain list of a server without Tables is whole objects.
        Ask { path, accept: if is_secret { ONLY_TABLE } else { TABLE } }
    }
}

/// Whether a server of Kubernetes 1.`minor` answers [`Listing::stream`] as it
/// comes: on in 1.32, off in 1.33, on again since.
pub fn serves_streams(minor: u32) -> bool {
    minor == 32 || minor >= 34
}

/// Whether `status` is how a server without streams refuses one: the list is
/// then asked for in pages.
pub fn refuses_streams(status: &Status) -> bool {
    matches!(status.code, 400 | 406 | 422)
}

/// A list read page by page.
#[derive(Debug)]
pub struct Pages {
    listing: Listing,
    reader: Reader,
    whole: Option<Table>,
    asked: usize,
    begun_again: usize,
    limits: Limits,
    bytes: usize,
}

impl Pages {
    pub fn new(listing: Listing) -> Self {
        let reader = listing.reader();
        Self {
            listing,
            reader,
            whole: None,
            asked: 0,
            begun_again: 0,
            limits: Limits::default(),
            bytes: 0,
        }
    }

    /// What is to be asked now.
    pub fn ask(&self) -> Ask {
        self.listing.page(self.whole.as_ref().and_then(|whole| whole.next.as_deref()))
    }

    /// The answer to it; the whole list once it was the last page. The version
    /// and the columns are the first page's: later ones go on from there.
    pub fn take(&mut self, answer: &[u8]) -> Result<Option<Table>, Malformed> {
        // A server may send a page with nothing in it, but not for ever.
        const MOST: usize = 10_000;
        let page = self.reader.read(answer, self.whole.as_ref().map(|whole| &whole.columns))?;
        self.bytes += page.rows.iter().map(|row| row.size()).sum::<usize>();
        self.asked += 1;
        let whole = match self.whole.take() {
            None => page,
            Some(mut whole) => {
                whole.rows.extend(page.rows);
                Table { next: page.next, ..whole }
            }
        };
        // Past what is kept nothing more is read: `Rows` says it is cut.
        let is_full = whole.rows.len() > self.limits.rows || self.bytes > self.limits.bytes;
        if whole.next.is_none() || is_full {
            return Ok(Some(Table { next: None, remaining: None, ..whole }));
        }
        if self.asked >= MOST {
            return Err(Malformed("a list that doesn't end".into()));
        }
        self.whole = Some(whole);
        Ok(None)
    }

    /// The server refused. Whether to ask again, from the start: the place of a
    /// next page is forgotten after some minutes.
    pub fn refused(&mut self, status: &Status) -> bool {
        let again = status.is_gone() && self.whole.is_some() && self.begun_again < 3;
        if again {
            self.begun_again += 1;
            (self.whole, self.bytes) = (None, 0);
        }
        again
    }
}
