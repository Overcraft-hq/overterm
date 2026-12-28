//! The Server page over the driver's own connection (Swift's `MongoDriver`
//! monitoring); what its answers say is `monitor`'s.

use overterm_database::bson::{self, Document, Value};
use overterm_database::connection::Kind;
use overterm_database::console::mongo::{Action, Command};
use overterm_database::driver::Answer;
use overterm_database::monitoring::{
    LockWait, MonitorPart, Monitored, Monitoring, ServerOverview, Session, SessionStop, Sizes,
    SlowQuery,
};
use overterm_database::result::DatabaseError;

use super::{Failure, MongoDriver, ServerError, State, doc, documents, monitor, open_connection};

/// The collections Sizes reads the storage of.
const SIZED_COLLECTIONS: usize = 100;

/// A command whose `{ ok: 0 }` is told apart from a failure to ask it.
async fn ask(
    state: &mut State,
    body: Document,
    database: &str,
) -> Result<Result<Document, ServerError>, DatabaseError> {
    match open_connection(state)?.send(body, database, None).await {
        Ok(reply) => Ok(Ok(reply)),
        Err(Failure::Server(error)) => Ok(Err(error)),
        Err(failure) => Err(failure.into()),
    }
}

fn aggregate(stage: Document, collection: Option<&str>) -> Command {
    let name = collection.map_or(Value::Int32(1), |it| Value::String(it.to_string()));
    Command {
        database: None,
        collection: collection.map(str::to_string),
        method: "aggregate".into(),
        body: doc(vec![
            ("aggregate", name),
            ("pipeline", Value::Array(vec![Value::Document(stage)])),
            ("cursor", Value::Document(Document::default())),
        ]),
        action: Action::Cursor,
        limit: None,
    }
}

/// Every operation, other users' too where this user may see them.
async fn operations(state: &mut State, documentdb: bool) -> Result<Vec<Document>, DatabaseError> {
    if documentdb {
        let body = doc(vec![("currentOp", Value::Int32(1)), ("$all", Value::Bool(true))]);
        let reply = open_connection(state)?.send(body, "admin", None).await?;
        return Ok(super::documents_of(reply.get("inprog")));
    }
    let read = |all: bool| {
        let options =
            doc(vec![("allUsers", Value::Bool(all)), ("idleConnections", Value::Bool(false))]);
        aggregate(doc(vec![("$currentOp", Value::Document(options))]), None)
    };
    match documents(state, &read(true), "admin", 2000).await {
        Ok(found) => Ok(found),
        // Without the inprog privilege: this user's own.
        Err(_) => documents(state, &read(false), "admin", 2000).await,
    }
}

/// A collection's storage: `$collStats`, else the collStats command
/// (DocumentDB's, and older servers').
async fn collection_stats(
    state: &mut State,
    name: &str,
    database: &str,
    documentdb: bool,
) -> Option<Document> {
    if !documentdb {
        let stage = doc(vec![(
            "$collStats",
            Value::Document(doc(vec![("storageStats", Value::Document(Document::default()))])),
        )]);
        if let Ok(found) = documents(state, &aggregate(stage, Some(name)), database, 1).await
            && let Some(Value::Document(stats)) =
                found.first().and_then(|it| it.get("storageStats"))
        {
            return Some(stats.clone());
        }
    }
    let body = doc(vec![("collStats", Value::String(name.to_string()))]);
    ask(state, body, database).await.ok()?.ok()
}

fn own_connection(state: &State) -> Option<i64> {
    state.hello.as_ref().and_then(|it| it.get("connectionId")).and_then(Value::int)
}

/// MongoDB's and DocumentDB's Server page. DocumentDB sends its profiler to
/// CloudWatch and says nothing of who waits on a lock: those tabs aren't
/// there (the overview says so).
impl Monitoring for MongoDriver {
    fn parts(&self) -> Vec<MonitorPart> {
        if self.config.kind == Kind::Documentdb {
            vec![MonitorPart::Overview, MonitorPart::Activity, MonitorPart::Sizes]
        } else {
            vec![
                MonitorPart::Overview,
                MonitorPart::Activity,
                MonitorPart::SlowQueries,
                MonitorPart::Locks,
                MonitorPart::Sizes,
            ]
        }
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        let documentdb = self.config.kind == Kind::Documentdb;
        self.with(move |state| {
            Box::pin(async move {
                let mut notes = Vec::new();
                let status = match ask(state, doc(vec![("serverStatus", Value::Int32(1))]), "admin").await? {
                    Ok(status) => status,
                    Err(error) => {
                        notes.push(format!(
                            "serverStatus was refused ({}) — it needs the clusterMonitor role.",
                            error.message
                        ));
                        Document::default()
                    }
                };
                if documentdb {
                    notes.push("DocumentDB writes slow operations to CloudWatch Logs (the profiler parameter of the cluster's parameter group) and doesn't say who waits on a lock — neither is here.".into());
                }
                let hello = state.hello.clone().unwrap_or_default();
                let mut overview = monitor::overview(&status, &hello, documentdb);
                overview.notes.extend(notes);
                Ok(overview)
            })
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        let documentdb = self.config.kind == Kind::Documentdb;
        self.with(move |state| {
            Box::pin(async move {
                let found = operations(state, documentdb).await?;
                Ok(Monitored::Value(monitor::activity(&found, own_connection(state))))
            })
        })
    }

    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        self.with(move |state| {
            Box::pin(async move {
                let mongos = state
                    .hello
                    .as_ref()
                    .and_then(|it| it.get("msg"))
                    .is_some_and(|it| matches!(it, Value::String(text) if text == "isdbgrid"));
                if mongos {
                    return Ok(Monitored::gap(
                        "A mongos has no profiler of its own: each shard's is read on the shard.",
                    ));
                }
                // MongoDB 8's (and Atlas') record of every query shape, when it has one.
                let shapes = aggregate(doc(vec![("$queryStats", Value::Document(Document::default()))]), None);
                if let Ok(stats) = documents(state, &shapes, "admin", 2000).await
                    && !stats.is_empty()
                {
                    return Ok(Monitored::Value(monitor::query_stats(&stats)));
                }
                let database = state.current.clone();
                let level = match ask(state, doc(vec![("profile", Value::Int32(-1))]), &database).await? {
                    Ok(level) => level,
                    Err(error) => {
                        return Ok(Monitored::gap(&format!(
                            "The profiler's level couldn't be read on {database}: {}",
                            error.message
                        )));
                    }
                };
                let projection = doc(
                    ["ns", "op", "command", "millis", "nreturned", "queryHash", "user"]
                        .into_iter()
                        .map(|it| (it, Value::Int32(1)))
                        .collect(),
                );
                let read = Command {
                    database: None,
                    collection: Some("system.profile".into()),
                    method: "find".into(),
                    body: doc(vec![
                        ("find", Value::String("system.profile".into())),
                        ("sort", Value::Document(doc(vec![("ts", Value::Int32(-1))]))),
                        ("projection", Value::Document(projection)),
                    ]),
                    action: Action::Cursor,
                    limit: Some(1000),
                };
                let entries = match documents(state, &read, &database, 1000).await {
                    Ok(entries) => entries,
                    Err(error) => {
                        return Ok(Monitored::gap(&format!(
                            "{database}.system.profile couldn't be read: {error}"
                        )));
                    }
                };
                if entries.is_empty() && level.get("was").and_then(Value::int).unwrap_or(0) == 0 {
                    return Ok(Monitored::Unavailable(overterm_database::monitoring::MonitorGap {
                        reason: format!("The profiler of {database} is off: MongoDB keeps no record of its slow operations. Turn it on for operations slower than 100 ms (mongosh's db.setProfilingLevel(1, {{ slowms: 100 }})):"),
                        fix: Some(format!(
                            "db.getSiblingDB({}).runCommand({{ profile: 1, slowms: 100 }})",
                            bson::quoted(&database)
                        )),
                    }));
                }
                Ok(Monitored::Value(monitor::profiled(&entries)))
            })
        })
    }

    fn locks(&self) -> Answer<'_, Monitored<Vec<LockWait>>> {
        let documentdb = self.config.kind == Kind::Documentdb;
        self.with(move |state| {
            Box::pin(async move {
                Ok(Monitored::Value(monitor::locks(&operations(state, documentdb).await?)))
            })
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        let documentdb = self.config.kind == Kind::Documentdb;
        self.with(move |state| {
            Box::pin(async move {
                let mut sizes = Sizes::default();
                match ask(state, doc(vec![("listDatabases", Value::Int32(1))]), "admin").await {
                    Ok(Ok(reply)) => sizes.databases = monitor::databases(&reply),
                    _ => sizes
                        .notes
                        .push("The databases' sizes need the listDatabases privilege.".into()),
                }
                let database = state.current.clone();
                let collections: Vec<_> = super::collections(state, &database)
                    .await?
                    .into_iter()
                    .filter(|it| !it.is_view)
                    .collect();
                let mut stats = Vec::new();
                for collection in collections.iter().take(SIZED_COLLECTIONS) {
                    if let Some(found) =
                        collection_stats(state, &collection.name, &database, documentdb).await
                    {
                        stats.push((collection.name.clone(), found));
                    }
                }
                let (tables, indexes) = monitor::collections(&stats, &database);
                sizes.tables = tables;
                sizes.indexes = indexes;
                let more = if collections.len() > SIZED_COLLECTIONS {
                    format!(" — the first {SIZED_COLLECTIONS} of {}", collections.len())
                } else {
                    String::new()
                };
                sizes.notes.push(format!(
                    "Collections and indexes of {database}, the console's database{more}."
                ));
                Ok(Monitored::Value(sizes))
            })
        })
    }

    /// killOp: an operation stops; a session isn't ended from here.
    fn stop_session<'a>(&'a self, session: &'a str, terminate: bool) -> Answer<'a, ()> {
        if self.config.read_only {
            return Box::pin(async { Err(DatabaseError::ReadOnly("killOp".into())) });
        }
        if terminate {
            return Box::pin(async {
                Err(DatabaseError::failed(
                    "MongoDB stops an operation (killOp); it doesn't end a session from here.",
                ))
            });
        }
        if session == "?" {
            return Box::pin(async {
                Err(DatabaseError::failed("MongoDB didn't say which operation holds the lock."))
            });
        }
        let operation = monitor::operation_id(session);
        self.with(move |state| {
            Box::pin(async move {
                let body = doc(vec![("killOp", Value::Int32(1)), ("op", operation)]);
                super::command(state, body, "admin").await.map(|_| ())
            })
        })
    }

    fn session_stops(&self, session: &Session) -> Option<Vec<SessionStop>> {
        Some(monitor::session_stops(session))
    }
}
