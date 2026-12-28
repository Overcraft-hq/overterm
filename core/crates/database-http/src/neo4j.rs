//! Neo4j over its HTTP transactional API (Swift's `Neo4jDriver`): a statement
//! is a POST to `/db/<database>/tx/commit` with Basic auth, its rows and graph
//! back as JSON (`overterm_database::console::cypher::answer`). Where that API
//! is off, the Query API (`/db/<database>/query/v2`, 5.19 and later, Aura). A
//! read-only connection is Neo4j's own read access mode — and a clause that
//! writes is refused before it is sent. The tree: databases → labels and
//! relationship types (`[:TYPE]`) → their property keys with their types.
//!
//! A `MATCH (n:Label) RETURN n`'s nodes come as rows of their properties, to
//! be edited (`neo4j_edit`); a Save is one explicit transaction (`/tx`).

use std::collections::{BTreeMap, HashMap};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use overterm_database::byte_count;
use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::Connection;
use overterm_database::console::cypher;
use overterm_database::driver::{Answer, Driver};
use overterm_database::monitoring::{
    LockWait, MonitorGap, MonitorPart, Monitored, Monitoring, ServerFact, ServerOverview, Session,
    SessionStop, SizeEntry, Sizes, SlowQuery,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_net::{Method, Net, Request};
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::http::{Http, Place, escaped, text};
use crate::neo4j_edit;
use crate::neo4j_monitor as page;

/// Which HTTP API answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Api {
    /// Every Neo4j 4 and 5 server.
    Transactional,
    /// 5.19 and later, Aura, where the transactional one is off.
    Query,
}

pub struct Neo4j {
    config: Connection,
    password: Zeroizing<String>,
    http: Http,
    /// Where statements run: the connection's database (else `neo4j`), until a `:use`.
    database: Mutex<String>,
    api: Mutex<Api>,
    /// Each label's property types as the catalog has seen them, by
    /// database and label: what an edited cell is written as.
    edit_types: Mutex<HashMap<(String, String), PropertyTypes>>,
}

/// A label's properties and the types each was seen with.
type PropertyTypes = BTreeMap<String, Vec<String>>;

/// No such API at that address: the other may be there.
struct Missing(String);

enum Failure {
    Missing(Missing),
    Said(DatabaseError),
}

impl From<DatabaseError> for Failure {
    fn from(error: DatabaseError) -> Failure {
        Failure::Said(error)
    }
}

fn first_error(data: &[u8]) -> Option<(String, String)> {
    cypher::answer(data, 0).ok()?.errors.into_iter().next()
}

/// `String`, `Long`, `StringArray` — `Value` dropped.
fn short(kind: &str) -> String {
    kind.strip_suffix("Value").unwrap_or(kind).to_owned()
}

fn types(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_array)
        .map(|it| it.iter().filter_map(Value::as_str).map(short).collect::<Vec<_>>().join(" | "))
        .unwrap_or_default()
}

impl Neo4j {
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        server_name: Option<&str>,
    ) -> Result<Neo4j, DatabaseError> {
        let place = Place::of(&connection);
        let http = Http::new(net, &connection, place, server_name, Duration::from_secs(300))?;
        let database = if connection.database.is_empty() {
            "neo4j".into()
        } else {
            connection.database.clone()
        };
        Ok(Neo4j {
            config: connection,
            password: password.unwrap_or_default(),
            http,
            database: Mutex::new(database),
            api: Mutex::new(Api::Transactional),
            edit_types: Mutex::new(HashMap::new()),
        })
    }

    pub fn database(&self) -> String {
        self.database.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn api(&self) -> Api {
        *self.api.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// One statement in its own transaction, the raw answer; the Query API
    /// tried where the transactional one isn't.
    pub async fn post(
        &self,
        statement: &str,
        database: &str,
        graph: bool,
    ) -> Result<Vec<u8>, DatabaseError> {
        let api = self.api();
        match self.post_to(statement, database, graph, api).await {
            Ok(data) => Ok(data),
            Err(Failure::Said(error)) => Err(error),
            Err(Failure::Missing(missing)) if api == Api::Transactional => {
                match self.post_to(statement, database, graph, Api::Query).await {
                    Ok(data) => {
                        *self.api.lock().unwrap_or_else(PoisonError::into_inner) = Api::Query;
                        Ok(data)
                    }
                    Err(Failure::Said(error)) => Err(error),
                    Err(Failure::Missing(_)) => Err(DatabaseError::failed(missing.0)),
                }
            }
            Err(Failure::Missing(missing)) => Err(DatabaseError::failed(missing.0)),
        }
    }

    async fn post_to(
        &self,
        statement: &str,
        database: &str,
        graph: bool,
        api: Api,
    ) -> Result<Vec<u8>, Failure> {
        let name = escaped(database);
        let path = match api {
            Api::Transactional => format!("/db/{name}/tx/commit"),
            Api::Query => format!("/db/{name}/query/v2"),
        };
        let mut request = Request::new(Method::POST, self.http.path(&path, &[]))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json");
        if let Some(basic) = Http::basic(&self.config.user, &self.password) {
            request = request.header("Authorization", basic);
        }
        let body = match api {
            Api::Transactional => {
                if self.config.read_only {
                    request = request.header("access-mode", "READ");
                }
                let contents: &[&str] = if graph { &["row", "graph"] } else { &["row"] };
                json!({"statements": [{"statement": statement, "resultDataContents": contents, "includeStats": true}]})
            }
            Api::Query => json!({
                "statement": statement,
                "accessMode": if self.config.read_only { "Read" } else { "Write" },
                "includeCounters": true,
            }),
        };
        let response = self.http.send(request.body(body.to_string().into_bytes())).await?;
        let said = first_error(&response.body);
        match response.status {
            200..300 => Ok(response.body),
            401 | 403 => {
                let (code, message) = said.unwrap_or_else(|| {
                    ("Neo.ClientError.Security.Unauthorized".into(), response.status.to_string())
                });
                Err(DatabaseError::failed(cypher::explain(&code, &message)).into())
            }
            404 if said.is_none() => {
                let place = Place::of(&self.config);
                Err(Failure::Missing(Missing(format!(
                    "Neo4j has no HTTP API at {}:{} — its HTTP port (7474, 7473 with TLS), not Bolt's (7687)?",
                    place.host, place.port
                ))))
            }
            _ => Err(DatabaseError::failed(match said {
                Some((code, message)) => cypher::explain(&code, &message),
                None => self.http.said(&response),
            })
            .into()),
        }
    }

    /// The rows' raw values, for the catalog.
    pub async fn rows(
        &self,
        statement: &str,
        database: &str,
    ) -> Result<Vec<Vec<Value>>, DatabaseError> {
        let data = self.post(statement, database, false).await?;
        if let Some((code, message)) = cypher::answer(&data, 0)?.errors.into_iter().next() {
            return Err(DatabaseError::failed(cypher::explain(&code, &message)));
        }
        Ok(cypher::raw_rows(&data))
    }

    async fn run(&self, text: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let mut statement = text.trim().to_owned();
        if statement.is_empty() {
            return Err(DatabaseError::failed("No statement."));
        }
        if self.config.read_only && !cypher::only_reads(&statement) {
            return Err(DatabaseError::ReadOnly(cypher::verb(&statement)));
        }
        let started = Instant::now();
        let mut database = self.database();
        if let Some((used, rest)) = cypher::use_database(&statement) {
            database = used.clone();
            if rest.is_empty() {
                self.rows("RETURN 1", &used).await?;
                *self.database.lock().unwrap_or_else(PoisonError::into_inner) = used.clone();
                return Ok(QueryResult::said(format!("Using {used}.")));
            }
            statement = rest;
        }
        while statement.ends_with(';') {
            statement.pop();
        }
        let data = self.post(&statement, &database, true).await?;
        // `MATCH (n:Label) RETURN n`: its nodes as rows of their properties, to be edited.
        let flat = neo4j_edit::node_query(&statement)
            .and_then(|query| neo4j_edit::flatten(&data, &query.variable, limit));
        let mut result = match flat {
            Some(flat) => flat,
            None => {
                let answer = cypher::answer(&data, limit)?;
                if let Some((code, message)) = answer.errors.into_iter().next() {
                    return Err(DatabaseError::failed(cypher::explain(&code, &message)));
                }
                answer.result
            }
        };
        if !result.has_rows() && result.message.is_none() {
            result.message = Some("Done".into());
        }
        result.duration = started.elapsed();
        Ok(result)
    }

    fn names(rows: Vec<Vec<Value>>) -> Vec<String> {
        rows.into_iter()
            .filter_map(|row| row.into_iter().next()?.as_str().map(str::to_owned))
            .collect()
    }
}

fn table(schema: &str, name: String) -> CatalogTable {
    CatalogTable { schema: schema.to_owned(), name, is_view: false, detail: None }
}

impl Driver for Neo4j {
    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn editing(&self) -> Option<&dyn overterm_database::editing::TableEditing> {
        Some(self)
    }

    fn user_management(&self) -> Option<&dyn overterm_database::users::UserManagement> {
        Some(self)
    }

    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move { self.rows("RETURN 1", &self.database()).await.map(|_| ()) })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move { self.http.close() })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(self.run(sql, limit))
    }

    /// The databases this user sees, the connection's first; `system` left out.
    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            let database = self.database();
            let mut names: Vec<String> = self
                .rows("SHOW DATABASES YIELD name RETURN DISTINCT name ORDER BY name", "system")
                .await
                .map(Neo4j::names)
                .unwrap_or_default()
                .into_iter()
                .filter(|it| it != "system")
                .collect();
            if !names.contains(&database) {
                names.insert(0, database.clone());
            }
            names.sort_by(|a, b| ((*a != database), a).cmp(&((*b != database), b)));
            Ok(names)
        })
    }

    /// Labels, then relationship types as `[:TYPE]`.
    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            let labels = Neo4j::names(
                self.rows("CALL db.labels() YIELD label RETURN label ORDER BY label", schema)
                    .await?,
            );
            let kinds = Neo4j::names(
                self.rows(
                    "CALL db.relationshipTypes() YIELD relationshipType RETURN relationshipType ORDER BY relationshipType",
                    schema,
                )
                .await?,
            );
            Ok(labels
                .into_iter()
                .map(|name| table(schema, name))
                .chain(kinds.into_iter().map(|name| table(schema, format!("[:{name}]"))))
                .collect())
        })
    }

    /// Each label's and type's property keys, with the types Neo4j has seen.
    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            let mut columns = Vec::new();
            let nodes = self
                .rows(
                    "CALL db.schema.nodeTypeProperties() YIELD nodeLabels, propertyName, propertyTypes, mandatory RETURN nodeLabels, propertyName, propertyTypes, mandatory",
                    schema,
                )
                .await?;
            for row in nodes {
                let (Some(property), true) = (row.get(1).and_then(Value::as_str), row.len() >= 4)
                else {
                    continue;
                };
                let kind = types(row.get(2));
                let nullable = row[3].as_bool() != Some(true);
                for label in row[0].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    columns.push(CatalogColumn {
                        table: label.to_owned(),
                        name: property.to_owned(),
                        kind: kind.clone(),
                        nullable,
                    });
                }
            }
            let relationships = self
                .rows(
                    "CALL db.schema.relTypeProperties() YIELD relType, propertyName, propertyTypes, mandatory RETURN relType, propertyName, propertyTypes, mandatory",
                    schema,
                )
                .await?;
            for row in relationships {
                let (Some(property), Some(kind), true) = (
                    row.get(1).and_then(Value::as_str),
                    row.first().and_then(Value::as_str),
                    row.len() >= 4,
                ) else {
                    continue;
                };
                // `:`KNOWS`` → [:KNOWS]
                let name = kind.trim_matches(':').trim_matches('`').replace("``", "`");
                columns.push(CatalogColumn {
                    table: format!("[:{name}]"),
                    name: property.to_owned(),
                    kind: types(row.get(2)),
                    nullable: row[3].as_bool() != Some(true),
                });
            }
            Ok(columns)
        })
    }
}

/// The components' statement: the server's name, versions and edition.
const COMPONENTS: &str =
    "CALL dbms.components() YIELD name, versions, edition RETURN name, versions, edition";

impl Neo4j {
    /// A statement's rows as records by column name, either API's.
    pub async fn records(
        &self,
        statement: &str,
        database: &str,
    ) -> Result<Vec<Map<String, Value>>, DatabaseError> {
        let data = self.post(statement, database, false).await?;
        if let Some((code, message)) = cypher::answer(&data, 0)?.errors.into_iter().next() {
            return Err(DatabaseError::failed(cypher::explain(&code, &message)));
        }
        Ok(page::records(&data))
    }

    async fn transactions(&self) -> Result<Monitored<Vec<page::Transaction>>, DatabaseError> {
        match self.records(page::SHOW_TRANSACTIONS, &self.database()).await {
            Ok(rows) => Ok(Monitored::Value(page::transactions(&rows, &self.config.user))),
            Err(error) => {
                let message = error.to_string();
                if ["Permission denied", "not allowed", "Forbidden"]
                    .iter()
                    .any(|it| message.contains(it))
                {
                    return Ok(Monitored::Unavailable(MonitorGap {
                        reason: format!(
                            "This user sees only its own transactions, or none: {message}"
                        ),
                        fix: Some("GRANT SHOW TRANSACTION (*) ON DATABASE * TO <role>".into()),
                    }));
                }
                Err(error)
            }
        }
    }

    /// The store's size from JMX, where the server says it (4.x; 5.x only
    /// with its metrics exported to JMX).
    async fn store_size(&self, database: &str) -> Option<i64> {
        let rows = self
            .records(
                "CALL dbms.queryJmx('org.neo4j:*') YIELD name, attributes RETURN name, attributes",
                database,
            )
            .await
            .ok()?;
        page::store_size(&rows, database)
    }

    async fn count(&self, statement: &str, database: &str) -> Option<Value> {
        self.records(statement, database).await.ok()?.into_iter().next()?.remove("c")
    }
}

/// Neo4j's Server page over its HTTP API (Swift's `Neo4jDriver`
/// monitoring): `SHOW TRANSACTIONS`, `dbms.components()`, the count store.
impl Monitoring for Neo4j {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![
            MonitorPart::Overview,
            MonitorPart::Activity,
            MonitorPart::SlowQueries,
            MonitorPart::Locks,
            MonitorPart::Sizes,
        ]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            let database = self.database();
            let mut facts = Vec::new();
            if let Some(component) =
                self.records(COMPONENTS, "system").await.ok().and_then(|it| it.into_iter().next())
            {
                let versions = component.get("versions").and_then(Value::as_array).map(|it| {
                    it.iter().filter_map(|it| text(Some(it))).collect::<Vec<_>>().join(", ")
                });
                facts.push(ServerFact::new(
                    component.get("name").and_then(Value::as_str).unwrap_or("Neo4j"),
                    versions.unwrap_or_else(|| "—".into()),
                    component
                        .get("edition")
                        .and_then(Value::as_str)
                        .map(|it| format!("{it} edition")),
                ));
            }
            if let Ok(databases) = self
                .records(
                    "SHOW DATABASES YIELD name, currentStatus RETURN name, currentStatus",
                    "system",
                )
                .await
            {
                let online = databases
                    .iter()
                    .filter(|it| it.get("currentStatus").and_then(Value::as_str) == Some("online"))
                    .count();
                facts.push(ServerFact::new(
                    "Databases",
                    databases.len().to_string(),
                    Some(format!("{online} online")),
                ));
            }
            let nodes = self.count("MATCH (n) RETURN count(n) AS c", &database).await;
            let relationships =
                self.count("MATCH ()-[r]->() RETURN count(r) AS c", &database).await;
            let said = |value: Option<Value>| text(value.as_ref()).unwrap_or_else(|| "—".into());
            facts.push(ServerFact::new("Nodes", said(nodes), Some(format!("in {database}"))));
            facts.push(ServerFact::new(
                "Relationships",
                said(relationships),
                Some(format!("in {database}")),
            ));
            if let Ok(Monitored::Value(running)) = self.transactions().await {
                facts.push(ServerFact::new(
                    "Transactions",
                    running.len().to_string(),
                    Some("open now, every database".into()),
                ));
            }
            if let Some(store) = self.store_size(&database).await {
                facts.push(ServerFact::new(
                    "Store",
                    byte_count::binary(store),
                    Some(format!("{database} on disk")),
                ));
            }
            let notes = vec!["Slow Queries are the statements running now, by how long they have run: Neo4j keeps its record of finished ones in query.log on the server's disk (db.logs.query.threshold), which isn't read over HTTP.".into()];
            Ok(ServerOverview { facts, notes, measures: Vec::new() })
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async move {
            Ok(match self.transactions().await? {
                Monitored::Value(all) => {
                    Monitored::Value(all.iter().map(page::Transaction::session).collect())
                }
                Monitored::Unavailable(gap) => Monitored::Unavailable(gap),
            })
        })
    }

    /// Neo4j's record of finished statements is a file on the server: the
    /// ones running now, longest first as the page sorts them.
    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async move {
            Ok(match self.transactions().await? {
                Monitored::Value(all) => Monitored::Value(page::running(&all)),
                Monitored::Unavailable(gap) => Monitored::Unavailable(gap),
            })
        })
    }

    fn locks(&self) -> Answer<'_, Monitored<Vec<LockWait>>> {
        Box::pin(async move {
            Ok(match self.transactions().await? {
                Monitored::Value(all) => Monitored::Value(page::waits(&all)),
                Monitored::Unavailable(gap) => Monitored::Unavailable(gap),
            })
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            let database = self.database();
            let names = |rows: Vec<Map<String, Value>>, key: &str| -> Vec<String> {
                rows.iter()
                    .filter_map(|it| it.get(key).and_then(Value::as_str).map(str::to_string))
                    .collect()
            };
            let labels = names(
                self.records("CALL db.labels() YIELD label RETURN label ORDER BY label", &database)
                    .await?,
                "label",
            );
            let types = names(
                self.records(
                    "CALL db.relationshipTypes() YIELD relationshipType RETURN relationshipType ORDER BY relationshipType",
                    &database,
                )
                .await?,
                "relationshipType",
            );
            let mut sizes = Sizes::default();
            let number = |value: Option<Value>| {
                value.and_then(|it| it.as_i64().or_else(|| it.as_f64().map(|it| it as i64)))
            };
            // The count store answers each of these without reading the graph.
            for label in labels.iter().take(200) {
                let statement = format!("MATCH (n:{}) RETURN count(n) AS c", cypher::name(label));
                if let Some(count) = number(self.count(&statement, &database).await) {
                    sizes.tables.push(SizeEntry {
                        name: label.clone(),
                        schema: None,
                        bytes: count,
                        detail: Some("label".into()),
                        unit: Some("nodes".into()),
                    });
                }
            }
            for kind in types.iter().take(200) {
                let statement =
                    format!("MATCH ()-[r:{}]->() RETURN count(r) AS c", cypher::name(kind));
                if let Some(count) = number(self.count(&statement, &database).await) {
                    sizes.tables.push(SizeEntry {
                        name: format!("[:{kind}]"),
                        schema: None,
                        bytes: count,
                        detail: Some("relationship type".into()),
                        unit: Some("relationships".into()),
                    });
                }
            }
            sizes.tables.sort_by_key(|it| std::cmp::Reverse(it.bytes));
            if labels.len() > 200 || types.len() > 200 {
                sizes.notes.push("The first 200 labels and 200 types are counted.".into());
            }
            match self.store_size(&database).await {
                Some(store) => sizes.databases.push(SizeEntry {
                    name: database.clone(),
                    schema: None,
                    bytes: store,
                    detail: Some("store".into()),
                    unit: None,
                }),
                None => sizes.notes.push("Counts, not bytes: Neo4j 5 says a store's size in its metrics (server.metrics.jmx.enabled), not over HTTP.".into()),
            }
            Ok(Monitored::Value(sizes))
        })
    }

    fn stop_session<'a>(&'a self, session: &'a str, _terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("TERMINATE TRANSACTION".into()));
            }
            if let Monitored::Value(all) = self.transactions().await?
                && all.iter().any(|it| it.id == session && it.is_own)
            {
                return Err(DatabaseError::failed("That is this page's own transaction."));
            }
            let statement = format!("TERMINATE TRANSACTION {}", page::string(session));
            let rows = self.records(&statement, &self.database()).await?;
            if let Some(message) =
                rows.first().and_then(|it| it.get("message")).and_then(Value::as_str)
                && message.to_lowercase() != "transaction terminated."
            {
                return Err(DatabaseError::failed(message));
            }
            Ok(())
        })
    }

    fn session_stops(&self, session: &Session) -> Option<Vec<SessionStop>> {
        Some(page::session_stops(session))
    }
}

// MARK: Editing nodes, users

impl Neo4j {
    /// The server's edition, lower-cased (`community`, `enterprise`).
    pub async fn edition(&self) -> Option<String> {
        let rows = self.records(COMPONENTS, "system").await.ok()?;
        rows.first()?.get("edition")?.as_str().map(str::to_lowercase)
    }

    /// Each property's types as the catalog has seen them on nodes with the label.
    async fn property_types(
        &self,
        label: &str,
        database: &str,
    ) -> Result<BTreeMap<String, Vec<String>>, DatabaseError> {
        let key = (database.to_owned(), label.to_owned());
        if let Some(known) =
            self.edit_types.lock().unwrap_or_else(PoisonError::into_inner).get(&key)
        {
            return Ok(known.clone());
        }
        let rows = self
            .records(
                "CALL db.schema.nodeTypeProperties() YIELD nodeLabels, propertyName, propertyTypes RETURN nodeLabels, propertyName, propertyTypes",
                database,
            )
            .await?;
        let types = neo4j_edit::types(&rows, label);
        self.edit_types.lock().unwrap_or_else(PoisonError::into_inner).insert(key, types.clone());
        Ok(types)
    }

    /// A request on an explicit transaction, its answer read.
    async fn transaction(
        &self,
        method: Method,
        path: &str,
        statements: Option<&[String]>,
    ) -> Result<neo4j_edit::TransactionAnswer, DatabaseError> {
        let mut request = Request::new(method, self.http.path(path, &[]))
            .header("Content-Type", "application/json")
            .header("Accept", "application/json");
        if let Some(basic) = Http::basic(&self.config.user, &self.password) {
            request = request.header("Authorization", basic);
        }
        if let Some(statements) = statements {
            let body = json!({"statements": statements.iter().map(|it| json!({"statement": it})).collect::<Vec<_>>()});
            request = request.body(body.to_string().into_bytes());
        }
        let response = self.http.send(request).await?;
        if !(200..300).contains(&response.status) {
            return Err(DatabaseError::failed(self.http.said(&response)));
        }
        Ok(neo4j_edit::transaction_answer(&response.body))
    }
}

impl overterm_database::editing::TableEditing for Neo4j {
    /// Never read: its statements are Cypher (`edit_statements`).
    fn edit_dialect(
        &self,
    ) -> overterm_database::driver::Told<'_, overterm_database::dialect::Dialect> {
        Box::pin(async {
            overterm_database::dialect::Dialect::new(overterm_database::dialect::Engine::Postgres)
        })
    }

    fn key<'a>(
        &'a self,
        _table: &'a overterm_database::dialect::TableName,
    ) -> Answer<'a, Option<overterm_database::editing::TableKey>> {
        Box::pin(async { Ok(None) })
    }

    fn editable_result<'a>(
        &'a self,
        statement: &'a str,
        result: &'a QueryResult,
    ) -> Answer<
        'a,
        Option<
            Result<
                overterm_database::editing::EditableResult,
                overterm_database::editing::EditRefusal,
            >,
        >,
    > {
        use overterm_database::editing::{EditRefusal, EditableResult, KeyKind, TableKey};
        Box::pin(async move {
            let said = |text: &str| Ok(Some(Err(EditRefusal::Said(text.into()))));
            let Some(query) = neo4j_edit::node_query(statement) else {
                return said(neo4j_edit::REFUSAL);
            };
            if self.api() != Api::Transactional {
                return said(
                    "Nodes are edited over Neo4j's transactional HTTP API, which this server has off.",
                );
            }
            let key_column = neo4j_edit::key_column(&query.variable);
            if result.columns.first() != Some(&key_column) {
                return said("Only a result whose every row is a node is edited.");
            }
            let database = query.database.clone().unwrap_or_else(|| self.database());
            let types = match self.property_types(&query.label, &database).await {
                Ok(types) => types,
                Err(error) => return said(&error.to_string()),
            };
            let mut read_only = std::collections::BTreeSet::from([key_column.clone()]);
            for column in result.columns.iter().skip(1) {
                if neo4j_edit::writable(types.get(column)).is_none() {
                    read_only.insert(column.clone());
                }
            }
            let mut key = TableKey::new(
                overterm_database::dialect::TableName { schema: Some(database), name: query.label },
                KeyKind::Identity("elementId".into()),
                vec![key_column],
            );
            key.read_only_columns = read_only;
            Ok(Some(Ok(EditableResult {
                key,
                columns: result.columns.clone(),
                key_indexes: vec![0],
                removes_fields: false,
                types: Vec::new(),
            })))
        })
    }

    fn edit_statements<'a>(
        &'a self,
        edits: &'a overterm_database::editing::PendingEdits,
        rows: &'a [Vec<Option<String>>],
        result: &'a overterm_database::editing::EditableResult,
    ) -> Answer<
        'a,
        Result<
            Vec<overterm_database::editing::EditStatement>,
            overterm_database::editing::EditRefusal,
        >,
    > {
        Box::pin(async move {
            let current = self.database();
            let database = result.key.table.schema.clone().unwrap_or_else(|| current.clone());
            let types = self.property_types(&result.key.table.name, &database).await?;
            let used = (database != current).then_some(database.as_str());
            Ok(neo4j_edit::statements(edits, rows, result, &types, used))
        })
    }

    /// In one explicit transaction (`/tx`): every statement must count the
    /// one node it names, else it is rolled back; then committed.
    fn apply(&self, statements: Vec<overterm_database::editing::EditStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("saving the edits".into()));
            }
            if self.api() != Api::Transactional {
                return Err(DatabaseError::failed(
                    "Nodes are edited over Neo4j's transactional HTTP API.",
                ));
            }
            if statements.is_empty() {
                return Ok(());
            }
            let mut database = self.database();
            let mut cypher = Vec::new();
            for statement in &statements {
                match cypher::use_database(&statement.sql) {
                    Some((used, rest)) => {
                        database = used;
                        cypher.push(rest);
                    }
                    None => cypher.push(statement.sql.clone()),
                }
            }
            let name = escaped(&database);
            let opened =
                self.transaction(Method::POST, &format!("/db/{name}/tx"), Some(&cypher)).await?;
            let Some(id) = opened.id.clone() else {
                return Err(DatabaseError::failed(opened.error.unwrap_or_else(|| {
                    "Neo4j didn't open a transaction. Nothing was saved.".into()
                })));
            };
            let rollback = || async {
                let _ =
                    self.transaction(Method::DELETE, &format!("/db/{name}/tx/{id}"), None).await;
            };
            if let Some(error) = opened.error {
                rollback().await;
                return Err(DatabaseError::failed(format!("{error} — nothing was saved.")));
            }
            for (index, statement) in statements.iter().enumerate() {
                let changed = opened.counts.get(index).copied().unwrap_or(0);
                if changed != statement.expected_rows as i64 {
                    rollback().await;
                    return Err(DatabaseError::failed(overterm_database::editing::wrong_count(
                        index,
                        u64::try_from(changed).unwrap_or(0),
                        &statement.sql,
                    )));
                }
            }
            let committed = self
                .transaction(Method::POST, &format!("/db/{name}/tx/{id}/commit"), Some(&[]))
                .await?;
            if let Some(error) = committed.error {
                return Err(DatabaseError::failed(format!("{error} — nothing was saved.")));
            }
            Ok(())
        })
    }
}

impl overterm_database::users::UserManagement for Neo4j {
    fn users(&self) -> Answer<'_, Monitored<Vec<overterm_database::users::DatabaseUser>>> {
        use crate::neo4j_users;
        Box::pin(async move {
            let rows = match self.records("SHOW USERS", "system").await {
                Ok(rows) => rows,
                Err(error) => {
                    return Ok(Monitored::Unavailable(neo4j_users::users_unread(
                        &error.to_string(),
                    )));
                }
            };
            let mut listed: Vec<_> = rows.iter().filter_map(neo4j_users::user).collect();
            if self.edition().await.as_deref() == Some("enterprise")
                && let Ok(roles) = self.records("SHOW ROLES YIELD role RETURN role", "system").await
            {
                listed.extend(
                    roles.iter().filter_map(|it| it.get("role")?.as_str()).map(neo4j_users::role),
                );
            }
            Ok(Monitored::Value(listed))
        })
    }

    fn grants<'a>(
        &'a self,
        user: &'a overterm_database::users::DatabaseUser,
    ) -> Answer<'a, Monitored<Vec<overterm_database::users::DatabaseGrant>>> {
        use crate::neo4j_users;
        Box::pin(async move {
            if self.edition().await.as_deref() != Some("enterprise") {
                return Ok(Monitored::gap(neo4j_users::COMMUNITY_GRANTS));
            }
            let statement = format!(
                "SHOW {} {} PRIVILEGES AS COMMANDS",
                if user.is_role { "ROLE" } else { "USER" },
                cypher::name(&user.name)
            );
            match self.records(&statement, "system").await {
                Ok(rows) => {
                    let commands: Vec<String> = rows
                        .iter()
                        .filter_map(|it| it.get("command")?.as_str().map(str::to_owned))
                        .collect();
                    Ok(Monitored::Value(neo4j_users::grants(user, &commands)))
                }
                Err(error) => {
                    let grants = neo4j_users::grants(user, &[]);
                    if grants.is_empty() {
                        return Ok(Monitored::Unavailable(MonitorGap {
                            reason: error.to_string(),
                            fix: Some("GRANT SHOW PRIVILEGE ON DBMS TO <role>".into()),
                        }));
                    }
                    Ok(Monitored::Value(grants))
                }
            }
        })
    }

    /// Each statement (one or several, split as the console splits them) on
    /// `system`, sent once, nothing kept.
    fn run(&self, statements: Vec<overterm_database::users::UserStatement>) -> Answer<'_, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("changing users".into()));
            }
            for statement in &statements {
                let units: Vec<u16> = statement.sql.encode_utf16().collect();
                for range in cypher::statements(&statement.sql) {
                    let part = String::from_utf16_lossy(&units[range]);
                    if let Err(error) = self.records(&part, "system").await {
                        return Err(DatabaseError::failed(statement.scrub(&error.to_string())));
                    }
                }
            }
            Ok(())
        })
    }

    fn statements(
        &self,
    ) -> overterm_database::driver::Told<'_, Box<dyn overterm_database::users::UserStatementMaking>>
    {
        Box::pin(async move {
            let enterprise = self.edition().await.as_deref() == Some("enterprise");
            Box::new(crate::neo4j_users::Neo4jUserStatements { enterprise })
                as Box<dyn overterm_database::users::UserStatementMaking>
        })
    }
}
