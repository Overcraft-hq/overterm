//! A list as it is followed: in one namespace, in several at once, or across
//! the cluster.
//!
//! Several namespaces are read one by one, each its own list and its own watch,
//! into the same rows. Nothing is shown until each has been heard from, so a
//! list doesn't grow under the eyes that begin to read it; one that refuses is
//! left out and said; one whose server is busy leaves its rows as they were,
//! and the list says it is not all current. Who asks the server, and when it
//! asks again, is [`Follow`](crate::follow::Follow).

use std::sync::Arc;

use crate::kind::Kind;
use crate::row::Id;
use crate::rows::{Change, Limits, Rows};
use crate::scope::{ONE_BY_ONE, Scope};
use crate::status::Status;
use crate::table::{Columns, Table};
use crate::watch::{Event, What};

#[derive(Debug)]
pub struct List {
    scope: Scope,
    rows: Rows,
    parts: Vec<Part>,
    shown: bool,
}

/// One read of a list.
#[derive(Debug, Default)]
struct Part {
    namespace: Option<Box<str>>,
    /// Where its watch goes on from.
    version: Option<String>,
    /// It said something: its rows, or that it won't.
    heard: bool,
    listed: bool,
    /// Its rows are coming one by one.
    filling: bool,
    busy: Option<Status>,
    refused: Option<Status>,
}

impl List {
    pub fn new(kind: Kind, scope: Scope) -> Self {
        Self::within(kind, scope, Limits::default())
    }

    pub fn within(kind: Kind, scope: Scope, limits: Limits) -> Self {
        Self::by(kind, scope, limits, ONE_BY_ONE)
    }

    /// One that is read by no more than `most` requests at once: of a scope of
    /// more namespaces the cluster's is asked for, and only theirs kept.
    pub fn by(kind: Kind, scope: Scope, limits: Limits, most: usize) -> Self {
        let part = |namespace: Option<&str>| Part {
            namespace: namespace.map(Into::into),
            ..Part::default()
        };
        let parts = scope.reads_by(&kind, most).into_iter().map(part).collect();
        Self { scope, rows: Rows::within(kind, limits), parts, shown: false }
    }

    pub fn kind(&self) -> &Kind {
        self.rows.kind()
    }

    pub fn scope(&self) -> &Scope {
        &self.scope
    }

    /// The reads it is made of, each the namespace it asks in (`None`: across
    /// the cluster). Below, a part is a place in here.
    pub fn parts(&self) -> impl ExactSizeIterator<Item = Option<&str>> {
        self.parts.iter().map(|part| part.namespace.as_deref())
    }

    /// The rows, once every part has been heard from and one at least has
    /// listed.
    pub fn rows(&self) -> Option<&Rows> {
        self.shown.then_some(&self.rows)
    }

    /// The columns as they are known: what a watch that goes on starts with.
    /// None after a list that came as events and had no rows, where the server
    /// didn't say them; a page of the list does.
    pub fn columns(&self) -> &Arc<Columns> {
        self.rows.columns()
    }

    /// How far `part` has come: its watch goes on from here. `None` where it has
    /// to be listed first.
    pub fn version(&self, part: usize) -> Option<&str> {
        let part = &self.parts[part];
        // Half a list is nothing to go on from.
        part.version.as_deref().filter(|_| !part.filling)
    }

    /// Why the rows are not all current: a part's server is busy, and is asked
    /// again.
    pub fn busy(&self) -> Option<&Status> {
        self.parts.iter().find_map(|part| part.busy.as_ref())
    }

    /// The parts that may not be listed, which are left out, and why.
    pub fn refused(&self) -> impl Iterator<Item = (Option<&str>, &Status)> {
        self.parts
            .iter()
            .filter_map(|part| Some((part.namespace.as_deref(), part.refused.as_ref()?)))
    }

    /// Whether there is nothing to show, for no part may be listed.
    pub fn is_refused(&self) -> bool {
        self.refused().count() == self.parts.len()
    }

    /// `part`'s whole list, which came at `now` (milliseconds since 1970).
    pub fn list(&mut self, part: usize, mut table: Table, now: i64) {
        table.rows.retain(|row| self.scope.includes(row.namespace()));
        self.parts[part].version = table.version.take().filter(|version| !version.is_empty());
        self.rows.list(self.parts[part].namespace.as_deref(), table, now);
        self.listed(part);
    }

    /// `part`'s list is about to come as events: those of a watch that begins
    /// with every object there is. If they stop before a bookmark says these
    /// were all, there is no [`version`](Self::version), and it is to be listed.
    pub fn begin(&mut self, part: usize) {
        let part = &mut self.parts[part];
        (part.filling, part.version) = (true, None);
        self.rows.begin(part.namespace.as_deref());
    }

    /// `part`'s events, which came at `now`, and the columns they go by
    /// ([`Decoder::columns`](crate::watch::Decoder::columns)). An error is what
    /// the server ended the watch with: what came before it is taken, and what
    /// is to be done about it is the caller's.
    pub fn take(
        &mut self,
        part: usize,
        events: Vec<Event>,
        columns: &Arc<Columns>,
        now: i64,
    ) -> Result<(), Status> {
        if events.is_empty() {
            return Ok(());
        }
        self.rows.lay_out(columns);
        let mut changes = Vec::with_capacity(events.len());
        let at = &mut self.parts[part];
        at.busy = None;
        let here = |id: Id| {
            self.scope.includes(id.namespace)
                && (at.namespace.is_none() || id.namespace == at.namespace.as_deref())
        };
        let (mut ends, mut failed) = (false, None);
        for Event { version, what } in events {
            at.version = version.filter(|version| !version.is_empty()).or(at.version.take());
            match what {
                What::Added(row) | What::Modified(row) if here(row.id()) => {
                    changes.push(Change::Put(row))
                }
                What::Deleted(row) if here(row.id()) => {
                    changes.push(Change::Gone(row.id().to_owned()))
                }
                What::Added(_) | What::Modified(_) | What::Deleted(_) => {}
                What::Bookmark { ends_first_list } => {
                    if ends_first_list && at.filling {
                        // What comes after may already take one of them away.
                        self.rows.change(std::mem::take(&mut changes), now);
                        self.rows.end(at.namespace.as_deref());
                        (at.filling, ends) = (false, true);
                    }
                }
                What::Failed(status) => {
                    failed = Some(status);
                    break;
                }
            }
        }
        self.rows.change(changes, now);
        if ends {
            self.listed(part);
        }
        failed.map_or(Ok(()), Err)
    }

    /// `part`'s watch goes on: its rows are current again.
    pub fn go_on(&mut self, part: usize) {
        self.parts[part].busy = None;
    }

    /// `part`'s server is busy or failing: its rows stay, and it is asked again.
    pub fn wait(&mut self, part: usize, status: Status) {
        self.parts[part].busy = Some(status);
        self.hear(part);
    }

    /// `part`'s version is too old: it is to be listed again. Its rows stay
    /// until then.
    pub fn forget(&mut self, part: usize) {
        self.parts[part].version = None;
    }

    /// `part` may not be listed.
    pub fn refuse(&mut self, part: usize, status: Status) {
        let at = &mut self.parts[part];
        let namespace = at.namespace.take();
        match &namespace {
            Some(namespace) => self.rows.leave(namespace),
            None => self.rows.list(None, Table::default(), 0),
        }
        *at = Part { namespace, refused: Some(status), ..Part::default() };
        self.hear(part);
    }

    fn listed(&mut self, part: usize) {
        let at = &mut self.parts[part];
        (at.listed, at.filling, at.busy, at.refused) = (true, false, None, None);
        self.hear(part);
    }

    fn hear(&mut self, part: usize) {
        self.parts[part].heard = true;
        self.shown |=
            self.parts.iter().all(|part| part.heard) && self.parts.iter().any(|part| part.listed);
    }
}
