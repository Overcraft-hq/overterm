//! A server's page (Swift's `DatabaseMonitoring` and what it reads): the
//! headline numbers, sessions, slow queries, who waits on whom, sizes — each
//! part as far as the engine says it, a missing source said with the line
//! that turns it on, never an empty table without a reason.
//!
//! A driver that has a page answers [`Driver::monitoring`](crate::driver::Driver::monitoring)
//! with itself as a [`Monitoring`]; the rest keep its default, `None`, and no
//! page shows. Every read goes through the driver's own connection, and
//! nothing is read unless asked: the page asks only while it shows.

use crate::driver::Answer;
use crate::result::DatabaseError;

/// The page's tabs — a driver says which its engine has.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MonitorPart {
    Overview,
    Activity,
    SlowQueries,
    Locks,
    Sizes,
}

impl MonitorPart {
    pub fn title(self) -> &'static str {
        match self {
            MonitorPart::Overview => "Overview",
            MonitorPart::Activity => "Activity",
            MonitorPart::SlowQueries => "Slow Queries",
            MonitorPart::Locks => "Locks",
            MonitorPart::Sizes => "Sizes",
        }
    }
}

/// One headline number: version, uptime, connections of max…
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerFact {
    pub title: String,
    pub value: String,
    pub detail: Option<String>,
}

impl ServerFact {
    pub fn new(title: &str, value: impl Into<String>, detail: Option<String>) -> ServerFact {
        ServerFact { title: title.to_string(), value: value.into(), detail }
    }
}

/// What a measure counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MeasureUnit {
    Count,
    Ratio,
    Seconds,
    PerSecond,
}

/// One of the Overview's numbers as a number (DB-N2): connections, a rate, a
/// hit ratio, a lag — what the page draws over time while it shows.
#[derive(Clone, Debug, PartialEq)]
pub struct ServerMeasure {
    pub name: String,
    pub value: f64,
    pub unit: MeasureUnit,
    /// Its ceiling, drawn as a line: max_connections, maxclients.
    pub limit: Option<f64>,
    /// A counter since the server started: drawn as its rate a second.
    pub cumulative: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ServerOverview {
    pub facts: Vec<ServerFact>,
    /// What the engine wants said beside them (a privilege missing…).
    pub notes: Vec<String>,
    pub measures: Vec<ServerMeasure>,
}

/// Why the engine has nothing to give for a part, and the setting or
/// statement that turns it on, when there is one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MonitorGap {
    pub reason: String,
    pub fix: Option<String>,
}

/// A read that may find its source missing (an extension, a schema, a privilege).
#[derive(Clone, Debug, PartialEq)]
pub enum Monitored<T> {
    Value(T),
    Unavailable(MonitorGap),
}

impl<T> Monitored<T> {
    fn gap(reason: &str) -> Monitored<T> {
        Monitored::Unavailable(MonitorGap { reason: reason.to_string(), fix: None })
    }
}

/// A session or connection, as the engine lists it: who, from where, doing what.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    /// What cancelling it names: a backend's pid, a thread's id.
    pub id: String,
    pub user: Option<String>,
    /// A session may have no database (a document store's, a replication one).
    pub database: Option<String>,
    pub client: Option<String>,
    pub application: Option<String>,
    /// active, idle, idle in transaction, Sleep, Query…
    pub state: Option<String>,
    pub statement: Option<String>,
    /// How long the statement has run — or, idle, how long it has been idle.
    pub seconds: Option<f64>,
    /// What it waits on (a lock, IO, a client).
    pub waiting: Option<String>,
    /// This connection's own session: never cancelled from here.
    pub is_own: bool,
}

impl Session {
    /// Whether it is doing something now, not sitting idle.
    pub fn is_active(&self) -> bool {
        match &self.state {
            Some(state) => !["idle", "sleep", "daemon"].contains(&state.to_lowercase().as_str()),
            None => self.statement.as_deref().is_some_and(|it| !it.is_empty()),
        }
    }
}

/// A statement as the engine's own record of statements sums it up.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SlowQuery {
    pub id: String,
    pub statement: String,
    pub calls: i64,
    /// Seconds, all calls together.
    pub total: f64,
    /// Seconds, a call.
    pub mean: f64,
    pub rows: Option<i64>,
    pub database: Option<String>,
    pub user: Option<String>,
    /// What else the engine's record says of it.
    pub detail: Option<String>,
}

/// A session waiting on another.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LockWait {
    pub waiting: String,
    pub waiting_user: Option<String>,
    pub waiting_statement: Option<String>,
    pub blocking: String,
    pub blocking_user: Option<String>,
    pub blocking_statement: Option<String>,
    /// The lock: its mode and what it is on.
    pub lock: Option<String>,
    pub seconds: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SizeEntry {
    /// A database, a table, an index (its table in `detail`).
    pub name: String,
    pub schema: Option<String>,
    pub bytes: i64,
    /// What else the engine says: rows (estimated), the index's table.
    pub detail: Option<String>,
    /// What `bytes` counts when it isn't bytes — "nodes", "messages".
    pub unit: Option<String>,
}

impl SizeEntry {
    /// As the page and the agents say it.
    pub fn size(&self) -> String {
        match &self.unit {
            Some(unit) => format!("{} {unit}", self.bytes),
            None => crate::byte_count::binary(self.bytes),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Sizes {
    pub databases: Vec<SizeEntry>,
    pub tables: Vec<SizeEntry>,
    pub indexes: Vec<SizeEntry>,
    /// What couldn't be read, and why.
    pub notes: Vec<String>,
}

/// One way a session is stopped, as the menu and the confirmation say it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionStop {
    /// What [`Monitoring::stop_session`] is called with.
    pub terminate: bool,
    /// The menu item: "Terminate Transaction…".
    pub menu: String,
    /// The confirmation's question.
    pub title: String,
    /// What is sent, as the confirmation shows it.
    pub command: String,
    /// What it does.
    pub effect: String,
    pub button: String,
}

/// A driver whose engine says what it is doing. Each read is its own call,
/// so a page asks only for the tab it shows; what the engine can't say has
/// its default, said.
///
/// A trait beside [`Driver`](crate::driver::Driver) rather than more of its
/// methods: most engines have no page, and those that do fill it in parts.
/// The page reaches it through `Driver::monitoring`, so a boxed driver —
/// what the factory makes — answers without the shell knowing its type, and
/// `parts` is the driver's own: one driver may serve kinds with different
/// pages (PostgreSQL and Redshift).
pub trait Monitoring: Send + Sync {
    /// The page's tabs; empty, no page.
    fn parts(&self) -> Vec<MonitorPart>;

    fn overview(&self) -> Answer<'_, ServerOverview>;

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async { Ok(Monitored::gap("This engine doesn't list its sessions.")) })
    }

    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async { Ok(Monitored::gap("This engine keeps no record of slow queries.")) })
    }

    fn locks(&self) -> Answer<'_, Monitored<Vec<LockWait>>> {
        Box::pin(async { Ok(Monitored::gap("This engine doesn't say who waits on whom.")) })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async { Ok(Monitored::gap("This engine doesn't say its sizes.")) })
    }

    /// Stops a session's statement — or, `terminate`, ends the session.
    /// Refused on a read-only connection and on the connection's own session.
    fn stop_session<'a>(&'a self, _session: &'a str, _terminate: bool) -> Answer<'a, ()> {
        Box::pin(async { Err(DatabaseError::failed("Sessions can't be cancelled here.")) })
    }

    /// The engine's own consistency check, run on request; `None` where it has none.
    fn integrity_check(&self) -> Answer<'_, Option<String>> {
        Box::pin(async { Ok(None) })
    }

    /// How a session is stopped on this engine; `None`: the SQL engines' two.
    fn session_stops(&self, _session: &Session) -> Option<Vec<SessionStop>> {
        None
    }
}

/// A ratio as the page says it: `42.5%`.
pub fn percent(ratio: f64) -> String {
    format!("{:.1}%", ratio * 100.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Nothing;

    impl Monitoring for Nothing {
        fn parts(&self) -> Vec<MonitorPart> {
            vec![MonitorPart::Overview]
        }

        fn overview(&self) -> Answer<'_, ServerOverview> {
            Box::pin(async { Ok(ServerOverview::default()) })
        }
    }

    #[test]
    fn what_an_engine_cant_say_is_said() {
        let page = Nothing;
        let Monitored::Unavailable(gap) = futures_lite(page.activity()).unwrap() else {
            panic!("no sessions here")
        };
        assert_eq!(gap.reason, "This engine doesn't list its sessions.");
        assert_eq!(
            futures_lite(page.stop_session("1", true)).unwrap_err().to_string(),
            "Sessions can't be cancelled here."
        );
        assert_eq!(futures_lite(page.integrity_check()).unwrap(), None);
        assert_eq!(MonitorPart::SlowQueries.title(), "Slow Queries");
        assert_eq!(percent(0.425), "42.5%");
        let active = Session { state: Some("Sleep".into()), ..Session::default() };
        assert!(!active.is_active());
        assert!(Session { statement: Some("SELECT 1".into()), ..Session::default() }.is_active());
        let entry = SizeEntry { bytes: 1_500_000, ..SizeEntry::default() };
        assert_eq!(entry.size(), "1.4 MB");
        assert_eq!(SizeEntry { unit: Some("nodes".into()), ..entry }.size(), "1500000 nodes");
    }

    /// The defaults answer at once: polled once, with no waker needed.
    fn futures_lite<T>(mut answer: Answer<'_, T>) -> Result<T, DatabaseError> {
        use std::task::{Context, Poll, Waker};
        match answer.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
            Poll::Ready(value) => value,
            Poll::Pending => panic!("a default waited"),
        }
    }
}
