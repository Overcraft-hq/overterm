//! One connection, opened when the page or a console needs it (Swift's
//! `DatabaseSession`): its driver and tunnel, the catalog read a part at a
//! time, as the tree opens. What couldn't be read is said beside the part
//! it is of, never an empty list.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{AppContext as _, AsyncApp, Context, Entity, Task, WeakEntity};
use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::Connection;
use overterm_database::observability::{Payload, TimeRange};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::sql_schema_change::{self, SchemaChange, Target};
use overterm_database::store::Store;
use overterm_database_drivers::{Drivers, Opened, Secrets};
use overterm_database_http::observability::Observability;

use crate::hub::{Databases, secrets_of};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Closed,
    Opening,
    Open,
    Failed(String),
}

impl State {
    /// Said beside its row, so that its dot isn't all that says it.
    pub fn word(&self) -> &'static str {
        match self {
            State::Closed => "not connected",
            State::Opening => "connecting",
            State::Open => "connected",
            State::Failed(_) => "failed",
        }
    }
}

/// A part of the catalog, for what couldn't be read of it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Part {
    Schemas,
    Tables(String),
    Columns(String),
    /// A metric's labels, a Loki label's values, a Tempo tag's values.
    Values(String),
}

/// What a statement came to, and how long it took.
#[derive(Clone, Debug)]
pub enum Ran {
    Answered(QueryResult),
    Failed(DatabaseError),
}

pub struct Session {
    pub connection: Connection,
    pub state: State,
    pub schemas: Vec<String>,
    pub tables: HashMap<String, Vec<CatalogTable>>,
    pub columns: HashMap<String, Vec<CatalogColumn>>,
    /// An observability name's labels or values, by name.
    pub values: HashMap<String, Vec<String>>,
    /// What couldn't be read, in the server's words.
    pub gaps: HashMap<Part, String>,
    /// Parts being read.
    pub reading: HashSet<Part>,
    /// A statement runs.
    pub is_running: bool,
    opened: Option<Arc<Opened>>,
    running: Option<Task<()>>,
    hub: WeakEntity<Databases>,
    store: Arc<Mutex<Store>>,
    _opening: Option<Task<()>>,
    reads: Vec<Task<()>>,
}

impl Session {
    pub(crate) fn new(
        connection: Connection,
        hub: WeakEntity<Databases>,
        store: Arc<Mutex<Store>>,
    ) -> Self {
        Self {
            connection,
            state: State::Closed,
            schemas: Vec::new(),
            tables: HashMap::new(),
            columns: HashMap::new(),
            values: HashMap::new(),
            gaps: HashMap::new(),
            reading: HashSet::new(),
            is_running: false,
            opened: None,
            running: None,
            hub,
            store,
            _opening: None,
            reads: Vec::new(),
        }
    }

    pub fn is_open(&self) -> bool {
        self.state == State::Open
    }

    /// Opens it, if it isn't open or opening: the secrets from the keychain,
    /// the driver through its tunnel, then the schemas.
    pub fn open(&mut self, cx: &mut Context<Self>) {
        self.open_for(true, cx);
    }

    /// The same for who may be no person: nothing is started then that it is reached by.
    pub fn open_for(&mut self, a_person: bool, cx: &mut Context<Self>) {
        if matches!(self.state, State::Open | State::Opening) {
            return;
        }
        let drivers = match self.hub.update(cx, |it, _| it.drivers()) {
            Ok(Ok(drivers)) => drivers,
            Ok(Err(why)) => return self.fail(why, cx),
            Err(_) => return,
        };
        self.state = State::Opening;
        self.gaps.clear();
        let (connection, store) = (self.connection.clone(), self.store.clone());
        let reaches = self.hub.read_with(cx, |it, _| it.reaches()).ok().flatten();
        let reaches = reaches.and_then(|it| it(&connection, a_person, cx));
        self._opening = Some(cx.spawn(async move |this, cx| {
            let reached = match reaches {
                Some(reaches) => reaches.await.map_err(DatabaseError::failed),
                None => Ok(connection),
            };
            let opening = cx.background_spawn(async move {
                let connection = reached?;
                let secrets = secrets_of(&store, &connection.id).map_err(DatabaseError::failed)?;
                let opened = open(&drivers, &connection, &secrets).await?;
                let schemas = opened.driver.schemas().await;
                Ok::<_, DatabaseError>((opened, schemas))
            });
            let answer = opening.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok((opened, schemas)) => {
                        this.opened = Some(Arc::new(opened));
                        this.state = State::Open;
                        match schemas {
                            Ok(schemas) => this.schemas = schemas,
                            Err(error) => {
                                this.gaps.insert(Part::Schemas, error.to_string());
                            }
                        }
                    }
                    Err(error) => this.state = State::Failed(error.to_string()),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn fail(&mut self, why: String, cx: &mut Context<Self>) {
        self.state = State::Failed(why);
        cx.notify();
    }

    /// Lets the driver go; a statement running is let go with it.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        self._opening = None;
        self.reads.clear();
        self.running = None;
        if let Some(opened) = self.opened.take() {
            cx.background_spawn(async move { opened.driver.close().await }).detach();
        }
        self.state = State::Closed;
        self.schemas.clear();
        self.tables.clear();
        self.columns.clear();
        self.gaps.clear();
        self.reading.clear();
        self.is_running = false;
        cx.notify();
    }

    /// A schema's tables, read once; again after a refresh.
    pub fn read_tables(&mut self, schema: &str, cx: &mut Context<Self>) {
        let part = Part::Tables(schema.to_owned());
        if self.tables.contains_key(schema) || self.reading.contains(&part) {
            return;
        }
        let Some(opened) = self.opened.clone() else { return };
        self.reading.insert(part.clone());
        self.gaps.remove(&part);
        let wanted = schema.to_owned();
        let read = cx.background_spawn(async move { opened.driver.tables(&wanted).await });
        let schema = schema.to_owned();
        self.reads.push(cx.spawn(async move |this, cx| {
            let answer = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading.remove(&part);
                match answer {
                    Ok(tables) => {
                        this.tables.insert(schema, tables);
                    }
                    Err(error) => {
                        this.gaps.insert(part, error.to_string());
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Every column of a schema, once — completion's; again after a refresh.
    pub fn read_columns(&mut self, schema: &str, cx: &mut Context<Self>) {
        let part = Part::Columns(schema.to_owned());
        if self.columns.contains_key(schema) || self.reading.contains(&part) {
            return;
        }
        let Some(opened) = self.opened.clone() else { return };
        self.reading.insert(part.clone());
        self.gaps.remove(&part);
        let wanted = schema.to_owned();
        let read = cx.background_spawn(async move { opened.driver.columns(&wanted).await });
        let schema = schema.to_owned();
        self.reads.push(cx.spawn(async move |this, cx| {
            let answer = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading.remove(&part);
                match answer {
                    Ok(columns) => {
                        this.columns.insert(schema, columns);
                    }
                    Err(error) => {
                        this.gaps.insert(part, error.to_string());
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Whether a read of the schema failed: completion asks no more of it at
    /// every key — Retry, its row opened again or a reconnect does.
    pub fn failed(&self, schema: &str) -> bool {
        self.gaps.contains_key(&Part::Tables(schema.to_owned()))
            || self.gaps.contains_key(&Part::Columns(schema.to_owned()))
    }

    /// Whether the schema's reads have answered, one way or the other.
    pub fn settled(&self, schema: &str) -> bool {
        self.failed(schema)
            || (self.tables.contains_key(schema) && self.columns.contains_key(schema))
    }

    /// The schema completion and unqualified names are about.
    pub fn schema(&self) -> Option<String> {
        overterm_database::completion::starting_schema(&self.connection, &self.schemas)
    }

    /// A Prometheus metric's labels, a Loki label's values, a Tempo tag's
    /// values — read as the panel opens it (Swift's `ObservabilityCatalog`).
    pub fn read_values(&mut self, name: &str, cx: &mut Context<Self>) {
        let part = Part::Values(name.to_owned());
        if self.values.contains_key(name) || self.reading.contains(&part) {
            return;
        }
        let Some(opened) = self.opened.clone() else { return };
        self.reading.insert(part.clone());
        self.gaps.remove(&part);
        let wanted = name.to_owned();
        let read = cx.background_spawn(async move {
            let driver = opened.driver.as_any().and_then(|it| it.downcast_ref::<Observability>());
            match driver {
                Some(driver) => driver.values(&wanted).await,
                None => Err(DatabaseError::failed("Only Prometheus, Loki and Tempo have values.")),
            }
        });
        let name = name.to_owned();
        self.reads.push(cx.spawn(async move |this, cx| {
            let answer = read.await;
            let _ = this.update(cx, |this, cx| {
                this.reading.remove(&part);
                match answer {
                    Ok(values) => {
                        this.values.insert(name, values);
                    }
                    Err(error) => {
                        this.gaps.insert(part, error.to_string());
                    }
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Reads the schemas again, and forgets the tables.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let Some(opened) = self.opened.clone() else { return self.open(cx) };
        self.tables.clear();
        self.columns.clear();
        self.values.clear();
        self.gaps.clear();
        let read = cx.background_spawn(async move { opened.driver.schemas().await });
        self.reads.push(cx.spawn(async move |this, cx| {
            let answer = read.await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(schemas) => this.schemas = schemas,
                    Err(error) => {
                        this.gaps.insert(Part::Schemas, error.to_string());
                    }
                }
                cx.notify();
            });
        }));
    }

    /// One statement, at most `limit` rows kept. The answer comes to `then`;
    /// none comes where it is stopped. `false`: it isn't open, or a statement
    /// runs already.
    pub fn run(
        &mut self,
        sql: String,
        limit: usize,
        cx: &mut Context<Self>,
        then: impl FnOnce(Ran, &mut gpui::App) + 'static,
    ) -> bool {
        let change = sql_schema_change::engine(self.connection.kind)
            .map(|engine| sql_schema_change::of(&sql, engine));
        let session = cx.weak_entity();
        self.run_with(
            move |opened| async move {
                opened.driver.execute(&sql, limit).await.map(|result| (result, None))
            },
            cx,
            move |ran, _, cx| {
                if let (Ran::Answered(_), Some(change)) = (&ran, change) {
                    let _ = session.update(cx, |it, cx| it.forget(&change, cx));
                }
                then(ran, cx)
            },
        )
    }

    /// A statement run elsewhere on this connection — an agent's —: what it
    /// changed of the catalog read again, as for one run here.
    pub fn ran_elsewhere(&mut self, sql: &str, cx: &mut Context<Self>) {
        if let Some(engine) = sql_schema_change::engine(self.connection.kind) {
            self.forget(&sql_schema_change::of(sql, engine), cx);
        }
    }

    /// What a statement changed of the catalog read is dropped, and read again
    /// where it had been: the tree and completion see a table just made.
    fn forget(&mut self, change: &SchemaChange, cx: &mut Context<Self>) {
        if change.is_none() {
            return;
        }
        let schemas: Vec<String> = if change.everything || change.schema_list {
            self.tables.keys().chain(self.columns.keys()).cloned().collect()
        } else {
            let default = self.schema();
            change
                .targets
                .iter()
                .filter_map(|target| match target {
                    Target::Table { schema, .. } | Target::Schema(schema) => {
                        schema.clone().or_else(|| default.clone())
                    }
                })
                .collect()
        };
        for schema in schemas {
            let had_tables = self.tables.remove(&schema).is_some();
            let had_columns = self.columns.remove(&schema).is_some();
            self.gaps.remove(&Part::Tables(schema.clone()));
            self.gaps.remove(&Part::Columns(schema.clone()));
            if had_tables {
                self.read_tables(&schema, cx);
            }
            if had_columns {
                self.read_columns(&schema, cx);
            }
        }
        cx.notify();
    }

    /// A Prometheus, Loki or Tempo query over `range` as of `now`: its rows,
    /// and what they were made from for the result's view (Swift's
    /// `execute(_:limit:range:)`). Another driver answers as [`Session::run`].
    pub fn observe(
        &mut self,
        sql: String,
        (limit, range, now): (usize, TimeRange, f64),
        cx: &mut Context<Self>,
        then: impl FnOnce(Ran, Option<Payload>, &mut gpui::App) + 'static,
    ) -> bool {
        self.run_with(
            move |opened| async move {
                let driver =
                    opened.driver.as_any().and_then(|it| it.downcast_ref::<Observability>());
                match driver {
                    Some(driver) => driver
                        .observe(&sql, limit, range, now)
                        .await
                        .map(|it| (it.result, it.payload)),
                    None => opened.driver.execute(&sql, limit).await.map(|it| (it, None)),
                }
            },
            cx,
            then,
        )
    }

    fn run_with<F>(
        &mut self,
        work: impl FnOnce(Arc<Opened>) -> F + Send + 'static,
        cx: &mut Context<Self>,
        then: impl FnOnce(Ran, Option<Payload>, &mut gpui::App) + 'static,
    ) -> bool
    where
        F: Future<Output = Result<(QueryResult, Option<Payload>), DatabaseError>> + Send,
    {
        let Some(opened) = self.opened.clone() else { return false };
        if self.is_running {
            return false;
        }
        self.is_running = true;
        cx.notify();
        let started = Instant::now();
        let work = cx.background_spawn(async move { work(opened).await });
        self.running = Some(cx.spawn(async move |this, cx| {
            let (ran, payload) = match work.await {
                Ok((mut result, payload)) => {
                    if result.duration.is_zero() {
                        result.duration = started.elapsed();
                    }
                    (Ran::Answered(result), payload)
                }
                Err(error) => (Ran::Failed(error), None),
            };
            let _ = this.update(cx, |this, cx| {
                this.is_running = false;
                this.running = None;
                cx.notify();
            });
            cx.update(|cx| then(ran, payload, cx));
        }));
        true
    }

    /// Stops what runs: the server is asked to stop it where the driver can,
    /// and its answer isn't waited for. Whether the server was asked.
    pub fn stop(&mut self, cx: &mut Context<Self>) -> bool {
        self.running = None;
        self.is_running = false;
        cx.notify();
        let Some(opened) = self.opened.clone() else { return false };
        if opened.driver.cancel_running().is_none() {
            return false;
        }
        cx.background_spawn(async move {
            if let Some(cancel) = opened.driver.cancel_running() {
                let _ = cancel.await;
            }
        })
        .detach();
        true
    }

    /// A driver made by a test, open.
    #[cfg(test)]
    pub(crate) fn opened_with(&mut self, opened: Opened, cx: &mut Context<Self>) {
        self.opened = Some(Arc::new(opened));
        self.state = State::Open;
        cx.notify();
    }

    /// The driver, while it is open: for what reads beside the statements.
    pub fn opened(&self) -> Option<Arc<Opened>> {
        self.opened.clone()
    }
}

/// The driver of a session that somebody else opens or has open, waited for as long as
/// `patience` says.
pub(crate) async fn opened(
    session: &Entity<Session>,
    patience: Duration,
    cx: &mut AsyncApp,
) -> Result<Arc<Opened>, String> {
    let started = Instant::now();
    loop {
        let now = session.read_with(cx, |it, _| (it.state.clone(), it.opened()));
        match now {
            (State::Open, Some(opened)) => return Ok(opened),
            (State::Failed(why), _) => return Err(why),
            _ if started.elapsed() > patience => {
                return Err("The connection didn't open.".into());
            }
            _ => cx.background_executor().timer(Duration::from_millis(50)).await,
        }
    }
}

/// The driver opened and connected; closed again when connecting fails.
pub(crate) async fn open(
    drivers: &Drivers,
    connection: &Connection,
    secrets: &Secrets,
) -> Result<Opened, DatabaseError> {
    let opened = drivers.open(connection, secrets).await?;
    if let Err(error) = opened.driver.connect().await {
        opened.driver.close().await;
        return Err(error);
    }
    Ok(opened)
}
