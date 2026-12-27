//! Kafka Connect over its REST API (8083), Swift's `KafkaConnectDriver`: its
//! connectors, their status, tasks and errors, their configs (secret-looking
//! values masked as they are read), the plugins installed; created, changed,
//! paused, resumed, restarted and deleted from the console
//! (`overterm_database::console::connect`). An UPDATE's keys are laid over
//! the config read just before it, a REPLACE is the whole of it. A read-only
//! connection refuses every write before it is sent; the tree is `connectors`
//! (a connector's tasks below it) and `plugins`.

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{Connection, Kind};
use overterm_database::console::connect::{self, Command, Connector, Problem};
use overterm_database::driver::{Answer, Driver};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_net::{Method, Net};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::http::{escaped, said, text};
use crate::rest::KafkaRest;

pub struct KafkaConnect {
    rest: KafkaRest,
}

fn problem(problem: Problem) -> DatabaseError {
    DatabaseError::failed(problem.0)
}

fn done(message: String) -> QueryResult {
    QueryResult { affected: Some(1), message: Some(message), ..QueryResult::default() }
}

fn missing(status: u16, connector: &str) -> Result<(), DatabaseError> {
    if status == 404 {
        return Err(DatabaseError::failed(format!("There's no connector {connector}.")));
    }
    Ok(())
}

fn config_strings(data: &[u8]) -> Result<BTreeMap<String, String>, DatabaseError> {
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        return Err(DatabaseError::failed("Kafka Connect's config answered no object."));
    };
    Ok(object.iter().filter_map(|(key, value)| Some((key.clone(), text(Some(value))?))).collect())
}

fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

impl KafkaConnect {
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        server_name: Option<&str>,
    ) -> Result<KafkaConnect, DatabaseError> {
        Ok(KafkaConnect {
            rest: KafkaRest::new(net, connection, password, server_name, Duration::from_secs(60))?,
        })
    }

    fn config(&self) -> &Connection {
        self.rest.config()
    }

    /// The answer, else what Connect said; a 404 comes back.
    async fn call(
        &self,
        method: Method,
        path: &str,
        query: &[(&str, &str)],
        body: Option<Value>,
    ) -> Result<(Vec<u8>, u16), DatabaseError> {
        let request = self.rest.request(method, path, query, body.as_ref(), "application/json");
        let (data, status) = self.rest.send(request).await?;
        if !(200..300).contains(&status) && status != 404 {
            return Err(DatabaseError::failed(said(&data, status, Kind::KafkaConnect)));
        }
        Ok((data, status))
    }

    async fn get(&self, path: &str) -> Result<(Vec<u8>, u16), DatabaseError> {
        self.call(Method::GET, path, &[], None).await
    }

    fn path(connector: &str) -> String {
        format!("/connectors/{}", escaped(connector))
    }

    /// A connector's config as Connect keeps it — unmasked, for a merge or a
    /// diff inside the driver, never shown.
    async fn current_config(
        &self,
        name: &str,
        verb: &str,
    ) -> Result<BTreeMap<String, String>, DatabaseError> {
        let (data, status) = self.get(&format!("{}/config", Self::path(name))).await?;
        if status == 404 {
            return Err(DatabaseError::failed(format!(
                "There's no connector {name} — {verb} changes one; CREATE or REPLACE makes it."
            )));
        }
        config_strings(&data)
    }

    async fn connectors(&self) -> Result<Vec<Connector>, DatabaseError> {
        let (data, _) =
            self.call(Method::GET, "/connectors", &[("expand", "status")], None).await?;
        connect::connectors(&data).map_err(problem)
    }

    async fn run(&self, command: &Command) -> Result<QueryResult, DatabaseError> {
        Ok(match command {
            Command::Info => connect::info(&self.get("/").await?.0).map_err(problem)?,
            Command::Connectors => {
                let query = [("expand", "status"), ("expand", "info")];
                let (data, _) = self.call(Method::GET, "/connectors", &query, None).await?;
                let all = connect::connectors(&data).map_err(problem)?;
                let mut result = connect::connector_rows(&all);
                let failing = all.iter().filter(|it| it.first_error().is_some()).count();
                let tail = if failing > 0 {
                    format!(", {failing} with a failure — STATUS shows its trace.")
                } else {
                    ".".into()
                };
                result.message = Some(format!("{}{tail}", plural(all.len(), "connector")));
                result
            }
            Command::Status(name) => {
                let (data, status) = self.get(&format!("{}/status", Self::path(name))).await?;
                if status == 404 {
                    // Just made, a connector is listed a moment before its
                    // status is.
                    let (_, exists) = self.get(&Self::path(name)).await?;
                    missing(exists, name)?;
                    return Ok(connect::starting(name));
                }
                connect::status(&data).map_err(problem)?
            }
            Command::Config(name) => {
                let (data, status) = self.get(&format!("{}/config", Self::path(name))).await?;
                missing(status, name)?;
                connect::config(&data).map_err(problem)?
            }
            Command::Plugins => {
                connect::plugins(&self.get("/connector-plugins").await?.0).map_err(problem)?
            }
            Command::Create { name, config } => {
                let body = json!({"name": name, "config": config});
                let (data, status) =
                    self.call(Method::POST, "/connectors", &[], Some(body)).await?;
                if status == 404 {
                    return Err(DatabaseError::failed(said(&data, status, Kind::KafkaConnect)));
                }
                let tasks = serde_json::from_slice::<Value>(&data)
                    .ok()
                    .and_then(|it| it.get("tasks").and_then(Value::as_array).map(Vec::len));
                let so_far = tasks.map(|it| format!(" ({it} tasks so far)")).unwrap_or_default();
                done(format!(
                    "Created connector {name}{so_far} — STATUS {} shows how it starts.",
                    connect::quoted(name)
                ))
            }
            Command::Update { name, set, remove } => {
                let current = self.current_config(name, "UPDATE").await?;
                let config = connect::merged(&current, set, remove);
                let changed = connect::changes(&current, &config, name).rows.len();
                if changed == 0 {
                    return Ok(QueryResult::said(format!(
                        "Nothing changes: {name}'s config already says so — nothing was sent."
                    )));
                }
                let path = format!("{}/config", Self::path(name));
                self.call(Method::PUT, &path, &[], Some(json!(config))).await?;
                done(format!(
                    "Changed {} of {name}'s config, the rest kept; its tasks restart with it.",
                    plural(changed, "key")
                ))
            }
            Command::Replace { name, config } => {
                let path = format!("{}/config", Self::path(name));
                let (_, status) = self.call(Method::PUT, &path, &[], Some(json!(config))).await?;
                done(if status == 201 {
                    format!("There was no {name}: it is created with this config.")
                } else {
                    format!("Replaced {name}'s config; its tasks restart with it.")
                })
            }
            Command::Diff(inner) => match inner.as_ref() {
                Command::Update { name, set, remove } => {
                    let current = self.current_config(name, "UPDATE").await?;
                    connect::changes(&current, &connect::merged(&current, set, remove), name)
                }
                Command::Replace { name, config } => {
                    let (data, status) = self.get(&format!("{}/config", Self::path(name))).await?;
                    let current =
                        if status == 404 { BTreeMap::new() } else { config_strings(&data)? };
                    let mut result = connect::changes(&current, config, name);
                    if status == 404 {
                        result.message = Some(format!(
                            "There's no connector {name}: REPLACE creates it with this config."
                        ));
                    }
                    result
                }
                _ => return Err(DatabaseError::failed("DIFF takes an UPDATE or a REPLACE.")),
            },
            Command::Pause(name) => {
                let (_, status) = self
                    .call(Method::PUT, &format!("{}/pause", Self::path(name)), &[], None)
                    .await?;
                missing(status, name)?;
                done(format!("Pausing {name}: its tasks stop until RESUME."))
            }
            Command::Resume(name) => {
                let (_, status) = self
                    .call(Method::PUT, &format!("{}/resume", Self::path(name)), &[], None)
                    .await?;
                missing(status, name)?;
                done(format!("Resuming {name}."))
            }
            Command::Restart { name, task: Some(task), .. } => {
                let path = format!("{}/tasks/{task}/restart", Self::path(name));
                let (_, status) = self.call(Method::POST, &path, &[], None).await?;
                if status == 404 {
                    return Err(DatabaseError::failed(format!(
                        "{name} has no task {task} — or there's no connector {name}."
                    )));
                }
                done(format!("Restarted task {task} of {name}."))
            }
            Command::Restart { name, task: None, only_failed } => {
                let query = [
                    ("includeTasks", "true"),
                    ("onlyFailed", if *only_failed { "true" } else { "false" }),
                ];
                let path = format!("{}/restart", Self::path(name));
                let (_, status) = self.call(Method::POST, &path, &query, None).await?;
                missing(status, name)?;
                done(if *only_failed {
                    format!("Restarting {name}'s failed parts.")
                } else {
                    format!("Restarting {name} and its tasks.")
                })
            }
            Command::Delete(name) => {
                let (_, status) = self.call(Method::DELETE, &Self::path(name), &[], None).await?;
                missing(status, name)?;
                done(format!("Deleted connector {name}."))
            }
        })
    }

    async fn execute_text(&self, text: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let statement = text.trim();
        if statement.is_empty() {
            return Err(DatabaseError::failed("No statement."));
        }
        let command = connect::parse(statement).map_err(problem)?;
        if self.config().read_only && command.writes() {
            return Err(DatabaseError::ReadOnly(connect::verb(statement)));
        }
        let started = Instant::now();
        let mut result = self.run(&command).await?;
        if result.rows.len() > limit {
            result.rows.truncate(limit);
            result.truncated = true;
        }
        result.duration = started.elapsed();
        Ok(result)
    }
}

impl Driver for KafkaConnect {
    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move {
            let (data, status) = self.get("/").await?;
            let config = self.config();
            let place = format!("{}:{}", config.host, config.port.unwrap_or(8083));
            let info = serde_json::from_slice::<Value>(&data)
                .ok()
                .filter(|it| it.get("version").is_some());
            let Some(info) = info.filter(|_| status == 200) else {
                return Err(DatabaseError::failed(format!(
                    "No Kafka Connect at {place} — its REST API answers GET / with its version."
                )));
            };
            // ksqlDB answers / too — with a redirect to its own pages, not this.
            if info.get("kafka_cluster_id").is_none() && info.get("commit").is_none() {
                return Err(DatabaseError::failed(format!(
                    "{place} answers, but not as Kafka Connect does."
                )));
            }
            Ok(())
        })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move { self.rest.close() })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(self.execute_text(sql, limit))
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            Ok(vec![connect::CONNECTORS_SCHEMA.to_owned(), connect::PLUGINS_SCHEMA.to_owned()])
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            Ok(match schema {
                connect::CONNECTORS_SCHEMA => self
                    .connectors()
                    .await?
                    .iter()
                    .map(|it| CatalogTable {
                        schema: schema.to_owned(),
                        name: it.name.clone(),
                        is_view: false,
                        detail: Some(it.detail()),
                    })
                    .collect(),
                connect::PLUGINS_SCHEMA => {
                    connect::plugin_tables(&self.get("/connector-plugins").await?.0)
                        .map_err(problem)?
                }
                _ => Vec::new(),
            })
        })
    }

    /// A connector's tasks, each with its state.
    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            if schema != connect::CONNECTORS_SCHEMA {
                return Ok(Vec::new());
            }
            Ok(self
                .connectors()
                .await?
                .iter()
                .flat_map(|connector| {
                    connector.tasks.iter().map(|task| CatalogColumn {
                        table: connector.name.clone(),
                        name: format!("task {}", task.id),
                        kind: match &task.worker {
                            Some(worker) => format!("{} · {worker}", task.state),
                            None => task.state.clone(),
                        },
                        nullable: true,
                    })
                })
                .collect())
        })
    }
}
