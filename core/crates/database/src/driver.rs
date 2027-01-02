//! One open connection to a database, as every engine's driver offers it
//! (Swift's `DatabaseDriver` and `DatabaseCancelling`). A driver holds a
//! socket, a file or a library's handle; one statement runs at a time, and
//! what it answers is the one shape every engine answers in: rows as text.
//!
//! The futures are plain: any executor may await them. A driver over a
//! library that blocks does that work on a thread of its own, never on the
//! caller's.

use std::future::Future;
use std::pin::Pin;

use crate::completion::{CatalogColumn, CatalogTable};
use crate::result::{DatabaseError, QueryResult};

/// What a driver's call comes to.
pub type Answer<'a, T> = Pin<Box<dyn Future<Output = Result<T, DatabaseError>> + Send + 'a>>;

/// What a driver says without failing: a dialect, a note, a maker of statements.
pub type Told<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

pub trait Driver: Send + Sync {
    fn connect(&self) -> Answer<'_, ()>;

    /// Ends the connection; a statement running is let go.
    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;

    /// One statement; at most `limit` rows are kept, the rest said by
    /// [`QueryResult::truncated`].
    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult>;

    /// Schemas (databases, datasets), the user's first.
    fn schemas(&self) -> Answer<'_, Vec<String>>;

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>>;

    /// Every column of a schema's tables — for the tree and completion at once.
    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>>;

    /// Asks the server to stop what this connection runs now, from beside the
    /// statement (DB-U3); `None` where this driver can't.
    fn cancel_running(&self) -> Option<Answer<'_, ()>> {
        None
    }

    /// Whether a transaction is open (DB-G8); `None` where it can't be known.
    fn in_transaction(&self) -> Option<bool> {
        None
    }

    /// The server's page, where this engine has one; `None`: no page.
    fn monitoring(&self) -> Option<&dyn crate::monitoring::Monitoring> {
        None
    }

    /// How its results' rows are edited (Swift's `DatabaseTableEditing`);
    /// `None`: they aren't — this engine, or this kind of it (Redshift's keys
    /// aren't enforced). A read-only connection still answers: its `apply`
    /// refuses.
    fn editing(&self) -> Option<&dyn crate::editing::TableEditing> {
        None
    }

    /// The driver itself, for what only its own type offers (Redis's SCAN
    /// a page at a time); `None` where nothing beyond this trait is reached.
    fn as_any(&self) -> Option<&dyn std::any::Any> {
        None
    }

    /// Its users and roles, listed and changed (Swift's
    /// `DatabaseUserManagement`); `None`: this engine has none to manage.
    fn user_management(&self) -> Option<&dyn crate::users::UserManagement> {
        None
    }
}

/// A name inside SQL — `'it''s'` — for the catalog's queries.
pub fn literal(text: &str) -> String {
    format!("'{}'", text.replace('\'', "''"))
}
