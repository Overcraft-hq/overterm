//! DynamoDB over its JSON API (Swift's `DynamoDBDriver`): PartiQL through
//! `ExecuteStatement`, every request signed with SigV4 — an access key and
//! its secret (the user and the password), an AWS profile's keys, or for
//! DynamoDB Local a placeholder it accepts. A read's items come back as rows,
//! the table's keys first; a read-only connection refuses anything but a
//! SELECT before sending. The tree is the region → its tables → their keys
//! and indexes.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{Connection, Kind};
use overterm_database::console::dynamo;
use overterm_database::driver::{Answer, Driver};
use overterm_database::monitoring::{
    MonitorPart, Monitored, Monitoring, ServerOverview, Session, SessionStop, Sizes,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::sql;
use overterm_net::{Method, Net, Request};
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::dynamo_monitor;
use crate::http::{AwsCredentials, Http, Place, said};

pub struct DynamoDb {
    config: Connection,
    password: Zeroizing<String>,
    aws: Option<AwsCredentials>,
    /// The endpoint's own name, where `host` is a tunnel's local end.
    aws_host: String,
    http: Http,
    keys: Mutex<BTreeMap<String, Vec<String>>>,
    table_names: Mutex<Option<Vec<String>>>,
}

fn object(value: Value) -> Map<String, Value> {
    match value {
        Value::Object(map) => map,
        _ => Map::new(),
    }
}

impl DynamoDb {
    /// `aws`: a profile's keys, when the connection names one.
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        aws: Option<AwsCredentials>,
        server_name: Option<&str>,
    ) -> Result<DynamoDb, DatabaseError> {
        // AWS's endpoints answer on 443: the kind's port only without TLS.
        let tls = Place::of(&connection).tls;
        let port = if tls { 443 } else { connection.kind.default_port().unwrap_or(8000) };
        let place = Place::with(&connection, tls, port);
        let http = Http::new(net, &connection, place, server_name, Duration::from_secs(120))?;
        Ok(DynamoDb {
            aws_host: server_name.unwrap_or(&connection.host).to_owned(),
            config: connection,
            password: password.unwrap_or_default(),
            aws,
            http,
            keys: Mutex::new(BTreeMap::new()),
            table_names: Mutex::new(None),
        })
    }

    pub(crate) fn config(&self) -> &Connection {
        &self.config
    }

    /// The connection's region, else its profile's, else us-east-1.
    pub fn region(&self) -> String {
        let region = self.config.location.trim();
        if !region.is_empty() {
            return region.to_owned();
        }
        if !self.config.aws_profile.is_empty()
            && let Some(own) = self.aws.as_ref().and_then(|it| it.region.clone())
        {
            return own;
        }
        "us-east-1".into()
    }

    /// The keys a request is signed with.
    fn credentials(&self) -> Result<AwsCredentials, DatabaseError> {
        if !self.config.aws_profile.is_empty() {
            return self.aws.clone().ok_or_else(|| {
                DatabaseError::failed(format!(
                    "No profile “{}” in ~/.aws/credentials.",
                    self.config.aws_profile
                ))
            });
        }
        let keys = |access: &str, secret: &str| AwsCredentials {
            access_key: access.to_owned(),
            secret_key: Zeroizing::new(secret.to_owned()),
            session_token: None,
            region: None,
        };
        if !self.config.user.is_empty() && !self.password.is_empty() {
            return Ok(keys(&self.config.user, &self.password));
        }
        if dynamo::is_aws(&self.aws_host) {
            return Err(DatabaseError::failed(if self.config.user.is_empty() {
                "No credentials — an access key and its secret, or an AWS profile."
            } else {
                "No secret key — Edit Connection to add it."
            }));
        }
        // DynamoDB Local checks that a request is signed, not by whom.
        let user = if self.config.user.is_empty() { "overterm" } else { &self.config.user };
        Ok(keys(user, "overterm"))
    }

    /// One operation, its answer's object.
    pub async fn call(
        &self,
        operation: &str,
        body: Value,
    ) -> Result<Map<String, Value>, DatabaseError> {
        let request = Request::new(Method::POST, self.http.path("/", &[]))
            .header("Content-Type", "application/x-amz-json-1.0")
            .header("X-Amz-Target", format!("DynamoDB_20120810.{operation}"))
            .body(body.to_string().into_bytes());
        let signed = self.credentials()?.signed(
            request,
            self.http.host_header(),
            self.http.tls(),
            &self.region(),
            "dynamodb",
        );
        let response = self.http.send(signed).await?;
        if response.status != 200 {
            if let Some((kind, message)) = dynamo::error_type(&response.body) {
                return Err(DatabaseError::failed(dynamo::explain(&kind, &message)));
            }
            return Err(DatabaseError::failed(said(
                &response.body,
                response.status,
                Kind::Dynamodb,
            )));
        }
        Ok(object(serde_json::from_slice(&response.body).unwrap_or_default()))
    }

    pub(crate) async fn describe(&self, table: &str) -> Result<Map<String, Value>, DatabaseError> {
        let answer = self.call("DescribeTable", json!({"TableName": table})).await?;
        Ok(object(answer.get("Table").cloned().unwrap_or_default()))
    }

    async fn key_names(&self, table: &str) -> Result<Vec<String>, DatabaseError> {
        if let Some(known) = self.keys.lock().unwrap_or_else(PoisonError::into_inner).get(table) {
            return Ok(known.clone());
        }
        let names = dynamo::key_names(&self.describe(table).await?);
        self.keys
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(table.to_owned(), names.clone());
        Ok(names)
    }

    async fn names(&self) -> Result<Vec<String>, DatabaseError> {
        let mut names = Vec::new();
        let mut after: Option<String> = None;
        loop {
            let mut body = json!({"Limit": 100});
            if let Some(after) = &after {
                body["ExclusiveStartTableName"] = json!(after);
            }
            let answer = self.call("ListTables", body).await?;
            names.extend(
                answer
                    .get("TableNames")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|it| it.as_str().map(str::to_owned)),
            );
            after = answer.get("LastEvaluatedTableName").and_then(Value::as_str).map(str::to_owned);
            if after.is_none() || names.len() >= 10_000 {
                break;
            }
        }
        *self.table_names.lock().unwrap_or_else(PoisonError::into_inner) = Some(names.clone());
        Ok(names)
    }

    async fn run(&self, text: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let mut statement = text.trim().to_owned();
        while statement.ends_with(';') {
            statement.pop();
            statement = statement.trim().to_owned();
        }
        if statement.is_empty() {
            return Err(DatabaseError::failed("No statement."));
        }
        let reads = dynamo::only_reads(&statement);
        if self.config.read_only && !reads {
            return Err(DatabaseError::ReadOnly(sql::verb(&statement)));
        }
        let started = Instant::now();
        let mut items: Vec<Map<String, Value>> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({"Statement": statement});
            if let Some(token) = &token {
                body["NextToken"] = json!(token);
            }
            // Items looked at a page: no more than the rows still wanted
            // need, nor so few that a filter makes a crawl of it.
            if reads {
                body["Limit"] = json!((limit + 1).saturating_sub(items.len()).clamp(100, 1000));
            }
            let answer = self.call("ExecuteStatement", body).await?;
            items.extend(
                answer
                    .get("Items")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .filter_map(|it| it.as_object().cloned()),
            );
            token = answer.get("NextToken").and_then(Value::as_str).map(str::to_owned);
            pages += 1;
            if token.is_none() || items.len() > limit || pages >= 100 {
                break;
            }
        }
        let mut result = QueryResult::default();
        if reads {
            let order = match dynamo::subject(&statement) {
                Some(table) => self.key_names(&table).await.ok(),
                None => None,
            };
            let order = order.unwrap_or_default();
            let shown: Vec<Map<String, Value>> = items.iter().take(limit).cloned().collect();
            let (columns, types, rows) = dynamo::rows(&shown, &order);
            result.columns = if !columns.is_empty() {
                columns
            } else if !order.is_empty() {
                order
            } else {
                vec!["item".into()]
            };
            result.types =
                if types.is_empty() { vec![String::new(); result.columns.len()] } else { types };
            result.rows = rows;
            result.truncated = items.len() > limit || token.is_some();
            if token.is_some() && items.len() <= limit {
                result.message = Some(format!(
                    "Stopped after {pages} pages — a WHERE on the partition key reads less."
                ));
            }
        } else {
            result.message = Some("Done".into());
        }
        result.duration = started.elapsed();
        Ok(result)
    }
}

impl Driver for DynamoDb {
    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn editing(&self) -> Option<&dyn overterm_database::editing::TableEditing> {
        Some(self)
    }

    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move { self.call("ListTables", json!({"Limit": 1})).await.map(|_| ()) })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move { self.http.close() })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(self.run(sql, limit))
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move { Ok(vec![self.region()]) })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            Ok(self
                .names()
                .await?
                .into_iter()
                .map(|name| CatalogTable {
                    schema: schema.to_owned(),
                    name,
                    is_view: false,
                    detail: None,
                })
                .collect())
        })
    }

    fn columns<'a>(&'a self, _schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            let known = self.table_names.lock().unwrap_or_else(PoisonError::into_inner).clone();
            let tables = match known {
                Some(tables) => tables,
                None => self.names().await?,
            };
            let mut columns = Vec::new();
            // One table this key may not describe leaves the others; none
            // read is a failure.
            let mut refused = None;
            for table in tables.iter().take(200) {
                match self.describe(table).await {
                    Ok(description) => {
                        self.keys
                            .lock()
                            .unwrap_or_else(PoisonError::into_inner)
                            .insert(table.clone(), dynamo::key_names(&description));
                        columns.extend(dynamo::columns(table, &description));
                    }
                    Err(error) => refused = Some(error),
                }
            }
            match refused {
                Some(error) if columns.is_empty() => Err(error),
                _ => Ok(columns),
            }
        })
    }
}

/// DynamoDB's Server page (Swift's `DynamoDBDriver` monitoring): its tables
/// as DescribeTable says them. No sessions, so nothing to stop.
impl Monitoring for DynamoDb {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![MonitorPart::Overview, MonitorPart::Sizes]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            let tables = self.names().await?;
            let limits = self.call("DescribeLimits", json!({})).await.ok();
            Ok(dynamo_monitor::overview(
                &self.region(),
                &self.aws_host,
                dynamo::is_aws(&self.aws_host),
                tables.len(),
                limits.as_ref(),
            ))
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            let tables = self.names().await?;
            let mut sizes = Sizes::default();
            for table in tables.iter().take(dynamo_monitor::DESCRIBED_TABLES) {
                let Ok(description) = self.describe(table).await else { continue };
                let ttl = self.call("DescribeTimeToLive", json!({"TableName": table})).await.ok();
                let backups =
                    self.call("DescribeContinuousBackups", json!({"TableName": table})).await.ok();
                let (entry, indexes) =
                    dynamo_monitor::table(&description, ttl.as_ref(), backups.as_ref());
                sizes.tables.push(entry);
                sizes.indexes.extend(indexes);
            }
            sizes.tables.sort_by_key(|it| std::cmp::Reverse(it.bytes));
            sizes.indexes.sort_by_key(|it| std::cmp::Reverse(it.bytes));
            if tables.len() > dynamo_monitor::DESCRIBED_TABLES {
                sizes.notes.push(format!(
                    "The first {} of {} tables.",
                    dynamo_monitor::DESCRIBED_TABLES,
                    tables.len()
                ));
            }
            sizes.notes.push(dynamo_monitor::SIZES_NOTE.into());
            Ok(Monitored::Value(sizes))
        })
    }

    fn session_stops(&self, _session: &Session) -> Option<Vec<SessionStop>> {
        Some(Vec::new())
    }
}
