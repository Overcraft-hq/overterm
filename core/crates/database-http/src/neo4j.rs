//! Neo4j over its HTTP transactional API (Swift's `Neo4jDriver`): a statement
//! is a POST to `/db/<database>/tx/commit` with Basic auth, its rows and graph
//! back as JSON (`overterm_database::console::cypher::answer`). Where that API
//! is off, the Query API (`/db/<database>/query/v2`, 5.19 and later, Aura). A
//! read-only connection is Neo4j's own read access mode — and a clause that
//! writes is refused before it is sent. The tree: databases → labels and
//! relationship types (`[:TYPE]`) → their property keys with their types.
//!
//! Not yet here: a `MATCH (n:Label) RETURN n`'s nodes as editable rows
//! (Swift's `Neo4jEdits`), which the table editing will bring.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::Connection;
use overterm_database::console::cypher;
use overterm_database::driver::{Answer, Driver};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_net::{Method, Net, Request};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{Http, Place, escaped};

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
}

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
        let answer = cypher::answer(&data, limit)?;
        if let Some((code, message)) = answer.errors.into_iter().next() {
            return Err(DatabaseError::failed(cypher::explain(&code, &message)));
        }
        let mut result = answer.result;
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
