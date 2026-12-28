//! RabbitMQ over its management HTTP API (the management plugin, 15672; 15671
//! with TLS), Swift's `RabbitMQDriver`: Basic auth, TLS as the other HTTP
//! kinds. The console is `overterm_database::console::rabbit`'s language; the
//! tree is vhosts → queues (ready, unacked, consumers) and `exchange:`s, their
//! bindings below them. A read-only connection refuses PUBLISH, PURGE and any
//! method but GET before sending. AMQP itself is never spoken: PEEK and
//! PUBLISH are the API's own.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::Connection;
use overterm_database::console::rabbit::{self, Command};
use overterm_database::driver::{Answer, Driver};
use overterm_database::monitoring::{
    MonitorPart, Monitored, Monitoring, ServerOverview, Session, SessionStop, Sizes,
};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_net::{Method, Net, Request};
use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use crate::http::{Http, Place};
use crate::rabbit_monitor;

/// How many messages a PEEK reads unless told.
pub const DEFAULT_PEEK: usize = 10;
/// A payload longer than this is cut by the server.
pub const PAYLOAD_CUT: usize = 50_000;

pub struct RabbitMq {
    config: Connection,
    password: Zeroizing<String>,
    http: Http,
    /// Where queue and exchange names are looked up: the connection's vhost
    /// (else `/`), until a `USE`.
    vhost: Mutex<String>,
}

/// Why a request failed.
enum Failure {
    /// A 404, said by whoever knows what was looked for.
    NotFound(String),
    Said(DatabaseError),
}

impl From<DatabaseError> for Failure {
    fn from(error: DatabaseError) -> Failure {
        Failure::Said(error)
    }
}

impl Failure {
    fn said(self) -> DatabaseError {
        match self {
            Failure::NotFound(said) => DatabaseError::failed(said),
            Failure::Said(error) => error,
        }
    }
}

fn objects(value: &Value) -> Vec<Map<String, Value>> {
    value.as_array().into_iter().flatten().filter_map(|it| it.as_object().cloned()).collect()
}

impl RabbitMq {
    pub fn new(
        net: &Net,
        connection: Connection,
        password: Option<Zeroizing<String>>,
        server_name: Option<&str>,
    ) -> Result<RabbitMq, DatabaseError> {
        let place = Place::of(&connection);
        let http = Http::new(net, &connection, place, server_name, Duration::from_secs(60))?;
        let vhost =
            if connection.database.is_empty() { "/".into() } else { connection.database.clone() };
        Ok(RabbitMq {
            config: connection,
            password: password.unwrap_or_default(),
            http,
            vhost: Mutex::new(vhost),
        })
    }

    pub fn vhost(&self) -> String {
        self.vhost.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// `path` is already percent-encoded (the vhost `/` is `%2F`).
    async fn request(
        &self,
        method: Method,
        path: &str,
        body: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, Failure> {
        // No Accept: RabbitMQ answers JSON anyway, and refuses a purge asked
        // to (406 — its answer has no body).
        let basic = Http::basic_always(&self.config.user, &self.password);
        let mut request =
            Request::new(method, self.http.path(path, &[])).header("Authorization", basic);
        if let Some(body) = body {
            request = request.header("Content-Type", "application/json").body(body);
        }
        let port = self.http.port();
        let response = match self.http.send(request).await {
            Ok(response) => response,
            // An HTTP request to the AMQP port is answered with AMQP's header, then closed.
            Err(_) if [5672, 5671].contains(&port) => {
                return Err(DatabaseError::failed(format!(
                    "{port} is AMQP's port — the panel speaks the management API, on 15672 (15671 with TLS)."
                ))
                .into());
            }
            Err(error) => return Err(error.into()),
        };
        let user = &self.config.user;
        match response.status {
            200..300 => Ok(response.body),
            401 => Err(DatabaseError::failed(format!(
                "RabbitMQ refused {} — check the user and the password.",
                if user.is_empty() { "the user" } else { user }
            ))
            .into()),
            403 if path == "/api/overview" || path.starts_with("/api/vhosts") => Err(DatabaseError::failed(format!(
                "{user} may not use the management API: RabbitMQ lets in only users tagged management, monitoring or administrator."
            ))
            .into()),
            404 if path == "/api/overview" => Err(DatabaseError::failed(format!(
                "No management API at {}:{port} — is the management plugin on (the -management image, or rabbitmq-plugins enable rabbitmq_management), and is that its port?",
                self.http.host()
            ))
            .into()),
            404 => Err(Failure::NotFound(rabbit::said(&response.body, 404))),
            status => Err(DatabaseError::failed(rabbit::said(&response.body, status)).into()),
        }
    }

    async fn json(
        &self,
        method: Method,
        path: &str,
        body: Option<Value>,
    ) -> Result<Value, Failure> {
        let data = self.request(method, path, body.map(|it| it.to_string().into_bytes())).await?;
        if data.is_empty() {
            return Ok(Value::Object(Map::new()));
        }
        serde_json::from_slice(&data).map_err(|_| {
            let head = String::from_utf8_lossy(&data[..data.len().min(200)]).into_owned();
            DatabaseError::failed(format!("RabbitMQ's answer wasn't JSON: {head}")).into()
        })
    }

    async fn get(&self, path: &str) -> Result<Value, DatabaseError> {
        self.json(Method::GET, path, None).await.map_err(Failure::said)
    }

    fn queue_path(queue: &str, vhost: &str) -> String {
        format!("/api/queues/{}/{}", rabbit::segment(vhost), rabbit::segment(queue))
    }

    async fn run(&self, command: &Command, limit: usize) -> Result<QueryResult, Failure> {
        let vhost = self.vhost();
        Ok(match command {
            Command::Use(name) => {
                self.json(Method::GET, &format!("/api/vhosts/{}", rabbit::segment(name)), None)
                    .await?;
                *self.vhost.lock().unwrap_or_else(PoisonError::into_inner) = name.clone();
                QueryResult::said(format!("Using vhost {name}."))
            }
            Command::Peek { queue, count } => {
                let wanted = count.and_then(|it| usize::try_from(it).ok()).unwrap_or(DEFAULT_PEEK);
                self.peek(queue, &vhost, wanted.min(limit.max(1))).await?
            }
            Command::Publish { exchange, routing_key, payload } => {
                self.publish(payload, exchange, routing_key, &vhost).await?
            }
            Command::Purge(queue) => {
                // The API doesn't say how many went, and its counts are
                // sampled: none said.
                let path = format!("{}/contents", Self::queue_path(queue, &vhost));
                self.request(Method::DELETE, &path, None).await?;
                QueryResult::said(format!("Purged {queue}: its ready messages are deleted."))
            }
            Command::Api { method, path, body } => {
                let data = match body {
                    Some(body) => {
                        if serde_json::from_str::<Value>(body).is_err() {
                            return Err(DatabaseError::failed("The body isn't JSON.").into());
                        }
                        Some(body.clone().into_bytes())
                    }
                    None => None,
                };
                let method = Method::from_bytes(method.as_bytes())
                    .map_err(|_| DatabaseError::failed(format!("{method} isn't a method.")))?;
                let answer = self.request(method, path, data).await?;
                rabbit::rows(&answer, limit).unwrap_or_else(|_| {
                    let text =
                        String::from_utf8_lossy(&answer[..answer.len().min(100_000)]).into_owned();
                    QueryResult::table(&["answer"], vec![vec![Some(text)]], usize::MAX)
                })
            }
        })
    }

    /// `n` messages read and put back (`reject_requeue_true`), said so — with
    /// the queue's count, and what a quorum queue counts.
    async fn peek(&self, queue: &str, vhost: &str, count: usize) -> Result<QueryResult, Failure> {
        let path = Self::queue_path(queue, vhost);
        let info = self.json(Method::GET, &format!("{path}?columns=type"), None).await?;
        let kind = info.get("type").and_then(Value::as_str).unwrap_or("classic").to_owned();
        if kind == "stream" {
            return Err(DatabaseError::failed(format!(
                "{queue} is a stream: the management API can't read one — a stream client (offsets) can."
            ))
            .into());
        }
        let body = json!({"count": count, "ackmode": "reject_requeue_true", "encoding": "auto", "truncate": PAYLOAD_CUT});
        let data = self
            .request(Method::POST, &format!("{path}/get"), Some(body.to_string().into_bytes()))
            .await?;
        let mut result =
            rabbit::messages(&data, count).map_err(|problem| DatabaseError::failed(problem.0))?;
        // The last message's count is what was left behind it — live, where
        // the queue's own count is sampled every few seconds.
        let read = result.rows.len();
        let ready = rabbit::ready_count(&data).map(|it| it + i64::try_from(read).unwrap_or(0));
        let mut said = if read == 0 {
            format!("{queue} has no ready messages.")
        } else {
            let of = ready.map(|it| format!(" of {it}")).unwrap_or_default();
            format!("Read {read}{of} ready messages — put back, marked redelivered.")
        };
        if kind == "quorum" && read > 0 {
            said.push_str(" On a quorum queue each peek counts as a delivery: a delivery limit dead-letters or drops a message peeked that often.");
        }
        let cut = result.rows.iter().any(|row| {
            row.get(7).cloned().flatten().and_then(|it| it.parse::<usize>().ok()).unwrap_or(0)
                > PAYLOAD_CUT
        });
        if cut {
            said.push_str(&format!(" Payloads over {PAYLOAD_CUT} bytes are cut."));
        }
        result.message = Some(said);
        Ok(result)
    }

    async fn publish(
        &self,
        payload: &str,
        exchange: &str,
        key: &str,
        vhost: &str,
    ) -> Result<QueryResult, Failure> {
        let name = rabbit::exchange_name(exchange);
        let body = json!({"properties": {}, "routing_key": key, "payload": payload, "payload_encoding": "string"});
        let path =
            format!("/api/exchanges/{}/{}/publish", rabbit::segment(vhost), rabbit::segment(&name));
        let answer = self.json(Method::POST, &path, Some(body)).await?;
        let routed = answer.get("routed").and_then(Value::as_bool).unwrap_or(false);
        let key = if key.is_empty() { "\"\"" } else { key };
        Ok(QueryResult {
            affected: Some(u64::from(routed)),
            message: Some(if routed {
                format!("Published to {name} with key {key}.")
            } else {
                format!(
                    "Published to {name}, but no queue is bound for key {key}: RabbitMQ dropped it."
                )
            }),
            ..QueryResult::default()
        })
    }

    async fn execute_text(&self, text: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
        let statement = text.trim();
        if statement.is_empty() {
            return Err(DatabaseError::failed("No statement."));
        }
        let command =
            rabbit::parse(statement).map_err(|problem| DatabaseError::failed(problem.0))?;
        if self.config.read_only && !rabbit::only_reads(statement) {
            return Err(DatabaseError::ReadOnly(rabbit::verb(statement)));
        }
        let started = Instant::now();
        let vhost = self.vhost();
        let mut result = match self.run(&command, limit).await {
            Ok(result) => result,
            Err(Failure::Said(error)) => return Err(error),
            Err(Failure::NotFound(said)) => {
                return Err(DatabaseError::failed(match &command {
                    Command::Use(name) => format!("There's no vhost {name}."),
                    Command::Peek { queue, .. } | Command::Purge(queue) => {
                        format!("There's no queue {queue} in vhost {vhost}.")
                    }
                    Command::Publish { exchange, .. } => format!(
                        "There's no exchange {} in vhost {vhost}.",
                        rabbit::exchange_name(exchange)
                    ),
                    Command::Api { path, .. } => format!("Nothing at {path} ({said})."),
                }));
            }
        };
        result.duration = started.elapsed();
        Ok(result)
    }
}

impl Driver for RabbitMq {
    fn user_management(&self) -> Option<&dyn overterm_database::users::UserManagement> {
        Some(self)
    }

    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn connect(&self) -> Answer<'_, ()> {
        Box::pin(async move { self.get("/api/overview").await.map(|_| ()) })
    }

    fn close(&self) -> std::pin::Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(async move { self.http.close() })
    }

    fn execute<'a>(&'a self, sql: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        Box::pin(self.execute_text(sql, limit))
    }

    /// The vhosts this user may see, the current one first.
    fn schemas(&self) -> Answer<'_, Vec<String>> {
        Box::pin(async move {
            let vhost = self.vhost();
            let list = self.get("/api/vhosts?columns=name").await?;
            let mut names: Vec<String> = objects(&list)
                .iter()
                .filter_map(|it| it.get("name")?.as_str().map(str::to_owned))
                .collect();
            if !names.contains(&vhost) {
                names.push(vhost.clone());
            }
            names.sort_by(|a, b| ((*a != vhost), a).cmp(&((*b != vhost), b)));
            Ok(names)
        })
    }

    /// Queues, then exchanges as `exchange:<name>` (the default one as
    /// `amq.default`).
    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            let v = rabbit::segment(schema);
            let queues = self
                .get(&format!("/api/queues/{v}?columns=name,type,messages_ready,messages_unacknowledged,consumers,state"))
                .await?;
            let exchanges =
                self.get(&format!("/api/exchanges/{v}?columns=name,type,internal")).await?;
            let mut queue_rows: Vec<CatalogTable> = objects(&queues)
                .iter()
                .filter_map(|queue| {
                    Some(CatalogTable {
                        schema: schema.to_owned(),
                        name: queue.get("name")?.as_str()?.to_owned(),
                        is_view: false,
                        detail: Some(rabbit::queue_detail(queue)),
                    })
                })
                .collect();
            let mut exchange_rows: Vec<CatalogTable> = objects(&exchanges)
                .iter()
                .filter_map(|exchange| {
                    let name = exchange.get("name")?.as_str()?;
                    let kind = exchange.get("type").and_then(Value::as_str).unwrap_or_default();
                    let internal = exchange.get("internal").and_then(Value::as_bool) == Some(true);
                    Some(CatalogTable {
                        schema: schema.to_owned(),
                        name: format!("{}{}", rabbit::EXCHANGE_PREFIX, rabbit::exchange_name(name)),
                        is_view: false,
                        detail: Some(if internal {
                            format!("{kind} · internal")
                        } else {
                            kind.to_owned()
                        }),
                    })
                })
                .collect();
            queue_rows.sort_by(|a, b| a.name.cmp(&b.name));
            exchange_rows.sort_by(|a, b| a.name.cmp(&b.name));
            queue_rows.extend(exchange_rows);
            Ok(queue_rows)
        })
    }

    /// Bindings: a queue's sources, an exchange's destinations, each with its key.
    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async move {
            let bindings = self.get(&format!("/api/bindings/{}", rabbit::segment(schema))).await?;
            Ok(rabbit::binding_columns(&objects(&bindings)))
        })
    }
}

/// The Server page from the management API (Swift's `RabbitMQDriver`
/// monitoring): the overview and nodes, connections as sessions, queues by
/// size. One closed is a DELETE, refused on a read-only connection.
impl Monitoring for RabbitMq {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![MonitorPart::Overview, MonitorPart::Activity, MonitorPart::Sizes]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            let overview = self.get("/api/overview").await?;
            let empty = Map::new();
            // Only a user tagged monitoring or administrator reads the nodes.
            let nodes =
                self.get("/api/nodes").await.ok().filter(Value::is_array).map(|it| objects(&it));
            Ok(rabbit_monitor::overview(overview.as_object().unwrap_or(&empty), nodes.as_deref()))
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async move {
            let connections = self
                .get("/api/connections?columns=name,user,vhost,peer_host,peer_port,client_properties,state,channels,connected_at,protocol,recv_oct_details,send_oct_details")
                .await?;
            let channels = self
                .get("/api/channels?columns=connection_details,consumer_count,messages_unacknowledged")
                .await
                .map(|it| objects(&it))
                .unwrap_or_default();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0.0, |it| it.as_secs_f64());
            Ok(Monitored::Value(rabbit_monitor::activity(&objects(&connections), &channels, now)))
        })
    }

    fn sizes(&self) -> Answer<'_, Monitored<Sizes>> {
        Box::pin(async move {
            let queues = self
                .get("/api/queues?columns=name,vhost,type,state,messages,messages_ready,messages_unacknowledged,message_bytes,consumers,message_stats")
                .await?;
            Ok(Monitored::Value(rabbit_monitor::sizes(&objects(&queues))))
        })
    }

    fn stop_session<'a>(&'a self, session: &'a str, _terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("closing a connection".into()));
            }
            let path = format!("/api/connections/{}", rabbit::segment(session));
            self.request(Method::DELETE, &path, None).await.map_err(Failure::said)?;
            Ok(())
        })
    }

    fn session_stops(&self, session: &Session) -> Option<Vec<SessionStop>> {
        Some(rabbit_monitor::session_stops(session))
    }
}

// MARK: Users

impl overterm_database::users::UserManagement for RabbitMq {
    fn users(&self) -> Answer<'_, Monitored<Vec<overterm_database::users::DatabaseUser>>> {
        use crate::rabbit_users;
        Box::pin(async move {
            // Never `password_hash`: only the columns asked for come back.
            match self.get("/api/users?columns=name,tags").await {
                Ok(list) => Ok(Monitored::Value(
                    objects(&list).iter().filter_map(rabbit_users::user).collect(),
                )),
                Err(error) => {
                    let message = error.to_string();
                    // A user who isn't an administrator is answered 401 (or
                    // 403), its credentials good — `connect` has checked them.
                    if message.contains("403")
                        || message.contains("refused")
                        || message.to_lowercase().contains("not_authorised")
                    {
                        return Ok(Monitored::Unavailable(rabbit_users::users_unread(
                            &self.config.user,
                        )));
                    }
                    Err(error)
                }
            }
        })
    }

    fn grants<'a>(
        &'a self,
        user: &'a overterm_database::users::DatabaseUser,
    ) -> Answer<'a, Monitored<Vec<overterm_database::users::DatabaseGrant>>> {
        use crate::rabbit_users;
        Box::pin(async move {
            let name = rabbit::segment(&user.name);
            let permissions = self.get(&format!("/api/users/{name}/permissions")).await?;
            let topics =
                self.get(&format!("/api/users/{name}/topic-permissions")).await.unwrap_or_default();
            Ok(Monitored::Value(rabbit_users::grants(&objects(&permissions), &objects(&topics))))
        })
    }

    /// Each statement a request — `METHOD /path {json}` — sent once. `NEW`
    /// before it: only where nothing is there yet (a new user never replaces
    /// one).
    fn run(&self, statements: Vec<overterm_database::users::UserStatement>) -> Answer<'_, ()> {
        use overterm_database::users::UserRequest;
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("changing users".into()));
            }
            for statement in &statements {
                let unread =
                    || DatabaseError::failed(format!("Couldn't read {}.", statement.shown));
                let request = UserRequest::parse(&statement.sql).ok_or_else(unread)?;
                let method = Method::from_bytes(request.method.as_bytes()).map_err(|_| unread())?;
                if request.only_new {
                    match self.request(Method::GET, &request.path, None).await {
                        Ok(_) => {
                            return Err(DatabaseError::failed(format!(
                                "There is already one at {} — nothing was changed.",
                                request.path
                            )));
                        }
                        Err(Failure::NotFound(_)) => {}
                        Err(Failure::Said(error)) => return Err(error),
                    }
                }
                let body = request.body.map(String::into_bytes);
                if let Err(failure) = self.request(method, &request.path, body).await {
                    let said = failure.said().to_string();
                    return Err(DatabaseError::failed(statement.scrub(&said)));
                }
            }
            Ok(())
        })
    }

    fn statements(
        &self,
    ) -> overterm_database::driver::Told<'_, Box<dyn overterm_database::users::UserStatementMaking>>
    {
        Box::pin(async {
            Box::new(crate::rabbit_users::RabbitUserStatements)
                as Box<dyn overterm_database::users::UserStatementMaking>
        })
    }
}
