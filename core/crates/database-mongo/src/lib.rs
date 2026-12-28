//! MongoDB — and Amazon DocumentDB, which speaks its protocol — as a
//! database connection (Swift's `MongoDriver`): OP_MSG on a socket, no
//! client library — a command is a BSON document, its answer one
//! (`overterm_database::bson`). Signed in with SCRAM-SHA-256 or SCRAM-SHA-1,
//! whichever the server says the user has (`overterm_database::mongo`). TLS
//! from the first byte or none, as MongoDB has it, through
//! `overterm-database-tls` — a CA bundle of the connection's own for Verify
//! Full (DocumentDB's). A replica set's hosts, listed or from
//! `mongodb+srv://`'s DNS ([`dns`]), are tried in order and the primary
//! followed; one host, or a tunnel, is spoken to directly.
//!
//! The catalog: databases as schemas, a database's collections as tables,
//! the fields of a sample of each (20 documents) as columns. A console
//! statement is the mongo shell's (`console::mongo`); documents come back a
//! row each, their top-level fields as columns.

pub mod dns;
pub mod edit;
mod manage;
pub mod monitor;
mod page;
pub mod users;
pub mod wire;

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use overterm_database::bson::{Document, Value};
use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::{Kind, SslMode};
use overterm_database::console::mongo::{self as shell, Action, Command, SystemFresh};
use overterm_database::driver::{Answer, Driver};
use overterm_database::mongo::{self, Mechanism, Scram};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database_tls::Trust;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

/// Collections a database reads fields for at most.
pub const SAMPLED_COLLECTIONS: usize = 100;
pub const SAMPLE_SIZE: usize = 20;

/// What a MongoDB connection opens.
#[derive(Clone)]
pub struct MongoConfig {
    /// MongoDB or DocumentDB.
    pub kind: Kind,
    /// One host, `a:27017,b:27017` for a replica set, or the srv name.
    pub host: String,
    pub port: Option<u16>,
    /// `host` is a `mongodb+srv://` name.
    pub srv: bool,
    pub user: String,
    pub password: Option<Zeroizing<String>>,
    /// The console's first `db`; empty, `test`.
    pub database: String,
    /// Empty: admin (or what srv's TXT says).
    pub auth_source: String,
    /// Disable and Prefer are plain; Require encrypts without checking;
    /// Verify Full checks against the system's or `ca_file`.
    pub ssl_mode: SslMode,
    pub ca_file: String,
    /// The name TLS checks when `host` is a tunnel's local end.
    pub server_name: Option<String>,
    pub read_only: bool,
}

impl std::fmt::Debug for MongoConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("MongoConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .field("user", &self.user)
            .finish_non_exhaustive()
    }
}

impl MongoConfig {
    fn product(&self) -> &'static str {
        if self.kind == Kind::Documentdb { "DocumentDB" } else { "MongoDB" }
    }

    fn auth_database(&self) -> &str {
        if self.auth_source.is_empty() { "admin" } else { &self.auth_source }
    }
}

/// An `{ ok: 0 }` answer: its message, code and name — said plainly, and for
/// DocumentDB, that it is DocumentDB refusing what MongoDB would take.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServerError {
    pub code: Option<i64>,
    pub name: Option<String>,
    pub message: String,
}

fn string(value: Option<&Value>) -> Option<&str> {
    match value {
        Some(Value::String(text)) => Some(text),
        _ => None,
    }
}

fn document(value: Option<&Value>) -> Option<&Document> {
    match value {
        Some(Value::Document(document)) => Some(document),
        _ => None,
    }
}

fn array(value: Option<&Value>) -> &[Value] {
    match value {
        Some(Value::Array(items)) => items,
        _ => &[],
    }
}

fn documents_of(value: Option<&Value>) -> Vec<Document> {
    array(value)
        .iter()
        .filter_map(|it| match it {
            Value::Document(document) => Some(document.clone()),
            _ => None,
        })
        .collect()
}

impl ServerError {
    pub fn new(reply: &Document, documentdb: bool) -> ServerError {
        let code = reply.get("code").and_then(Value::int);
        let name = string(reply.get("codeName")).map(str::to_owned);
        let said = string(reply.get("errmsg"));
        let mut message =
            words(said.unwrap_or("The server refused the command."), code, name.as_deref());
        let unsupported = matches!(code, Some(59 | 115 | 303))
            || said.is_some_and(|it| it.to_lowercase().contains("not supported"));
        if documentdb && unsupported {
            message.push_str(" — Amazon DocumentDB doesn't support this, though MongoDB does.");
        }
        ServerError { code, name, message }
    }
}

/// A message with its code's name after it, unless it says it already.
pub fn words(message: &str, _code: Option<i64>, name: Option<&str>) -> String {
    match name {
        Some(name) if !name.is_empty() && !message.contains(name) => format!("{message} ({name})"),
        _ => message.to_string(),
    }
}

#[derive(Debug)]
enum Failure {
    Server(ServerError),
    Said(String),
}

impl From<Failure> for DatabaseError {
    fn from(failure: Failure) -> DatabaseError {
        match failure {
            Failure::Server(error) => DatabaseError::failed(error.message),
            Failure::Said(words) => DatabaseError::failed(words),
        }
    }
}

trait Socket: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Socket for T {}

/// One socket to one server.
struct Connection {
    socket: Box<dyn Socket>,
    buffer: Vec<u8>,
    next: i32,
    address: String,
    product: &'static str,
    documentdb: bool,
    /// Not the primary: reads ask for any member, writes are the server's to refuse.
    on_secondary: bool,
    broken: bool,
}

impl Connection {
    /// One command on a database, its answer — or the server's error.
    async fn send(
        &mut self,
        mut body: Document,
        database: &str,
        timeout: Option<Duration>,
    ) -> Result<Document, Failure> {
        body.set("$db", Some(Value::String(database.to_string())));
        let first = body.fields.first().map(|it| it.0.clone()).unwrap_or_default();
        if self.on_secondary
            && shell::READ_COMMANDS.contains(&first.as_str())
            && body.get("$readPreference").is_none()
        {
            let mode =
                Document::new(vec![("mode".into(), Value::String("primaryPreferred".into()))]);
            body.set("$readPreference", Some(Value::Document(mode)));
        }
        let id = self.next;
        self.next = if self.next == i32::MAX { 1 } else { self.next + 1 };
        let exchange = self.exchange(wire::message(&body, id), id);
        let reply = match timeout {
            Some(limit) => tokio::time::timeout(limit, exchange).await.unwrap_or_else(|_| {
                Err(Failure::Said(format!("{} didn't answer in time.", self.address)))
            }),
            None => exchange.await,
        };
        let reply = reply.inspect_err(|_| self.broken = true)?;
        if reply.get("ok").and_then(Value::bool) != Some(true) {
            return Err(Failure::Server(ServerError::new(&reply, self.documentdb)));
        }
        Ok(reply)
    }

    async fn exchange(&mut self, message: Vec<u8>, id: i32) -> Result<Document, Failure> {
        let closed = |product: &str| Failure::Said(format!("{product} closed the connection."));
        self.socket.write_all(&message).await.map_err(|_| closed(self.product))?;
        self.socket.flush().await.map_err(|_| closed(self.product))?;
        loop {
            match wire::reply(&self.buffer) {
                Ok(Some(reply)) => {
                    self.buffer.drain(..reply.length);
                    if reply.response_to == id {
                        return Ok(reply.body);
                    }
                    continue;
                }
                Ok(None) => {}
                Err(error) => {
                    return Err(Failure::Said(format!(
                        "{} answered something that isn't its protocol: {error}",
                        self.product
                    )));
                }
            }
            // Read into the heap: a buffer on the stack would sit in every
            // future that awaits this one.
            self.buffer.reserve(16 * 1024);
            match self.socket.read_buf(&mut self.buffer).await {
                Ok(0) | Err(_) => return Err(closed(self.product)),
                Ok(_) => {}
            }
        }
    }

    async fn close(&mut self) {
        let _ = self.socket.shutdown().await;
        self.broken = true;
    }
}

/// What the driver keeps between calls.
struct State {
    connection: Option<Connection>,
    /// The database `db` is in the console (its `use`).
    current: String,
    /// What the server it is connected to said of itself.
    hello: Option<Document>,
}

pub struct MongoDriver {
    config: MongoConfig,
    runtime: Handle,
    resolver: Arc<dyn dns::Resolver>,
    state: Arc<Mutex<State>>,
}

fn writable(hello: &Document) -> bool {
    hello.get("isWritablePrimary").and_then(Value::bool) == Some(true)
        || hello.get("ismaster").and_then(Value::bool) == Some(true)
        || string(hello.get("msg")) == Some("isdbgrid")
}

fn doc(fields: Vec<(&str, Value)>) -> Document {
    Document::new(fields.into_iter().map(|(key, value)| (key.to_string(), value)).collect())
}

fn os_type() -> &'static str {
    match std::env::consts::OS {
        "macos" => "Darwin",
        "linux" => "Linux",
        "windows" => "Windows",
        other => other,
    }
}

/// What a TLS failure means for a person (Swift's `tlsWords`).
pub fn tls_words(said: &str) -> String {
    let lower = said.to_lowercase();
    if lower.contains("certificate") || lower.contains("unknownissuer") {
        return format!(
            "its certificate isn't trusted here. Choose its CA bundle (DocumentDB's global-bundle.pem), or don't check the certificate. ({said})"
        );
    }
    if lower.contains("corrupt message") || lower.contains("content type") {
        return format!("it doesn't speak TLS on this port: turn TLS off. ({said})");
    }
    said.to_string()
}

/// `show dbs`'s size: a file's, as Swift's `FilePreview.size` says it
/// (`ByteCountFormatter`, English): 512 bytes, 1.5 MB, 3.21 GB, Zero KB.
pub fn size(bytes: i64) -> String {
    overterm_database::byte_count::file(bytes)
}

/// The top-level fields of some documents, in the order met, `_id` first,
/// each with the type it first has that isn't null.
pub fn fields(documents: &[Document]) -> Vec<(String, String)> {
    let mut order: Vec<String> = Vec::new();
    let mut types: std::collections::HashMap<String, String> = Default::default();
    for document in documents {
        for (key, value) in &document.fields {
            match types.get(key).map(String::as_str) {
                None => {
                    if key == "_id" {
                        order.insert(0, key.clone());
                    } else {
                        order.push(key.clone());
                    }
                    types.insert(key.clone(), value.type_name().into());
                }
                Some("null") => {
                    types.insert(key.clone(), value.type_name().into());
                }
                _ => {}
            }
        }
    }
    order
        .into_iter()
        .map(|name| {
            let kind = types.get(&name).cloned().unwrap_or_default();
            (name, kind)
        })
        .collect()
}

impl MongoDriver {
    /// A driver whose I/O runs on `runtime`; `resolver` answers
    /// `mongodb+srv://`'s DNS.
    pub fn new(config: MongoConfig, runtime: Handle, resolver: Arc<dyn dns::Resolver>) -> Self {
        let current = if config.database.is_empty() { "test" } else { &config.database };
        let state = State { connection: None, current: current.to_string(), hello: None };
        MongoDriver { config, runtime, resolver, state: Arc::new(Mutex::new(state)) }
    }

    /// What the server said of itself at connect: its replica set, mongos,
    /// this connection's id.
    pub fn hello(&self) -> Option<Document> {
        self.state.try_lock().ok().and_then(|it| it.hello.clone())
    }

    fn spawn<T: Send + 'static>(
        &self,
        work: impl Future<Output = Result<T, DatabaseError>> + Send + 'static,
    ) -> Answer<'static, T> {
        let running = self.runtime.spawn(work);
        Box::pin(async move {
            running.await.unwrap_or_else(|_| {
                Err(DatabaseError::failed("The connection's task ended before it answered."))
            })
        })
    }

    /// Work on the open connection, connecting first when it isn't; a
    /// connection that broke is let go.
    fn with<T: Send + 'static>(
        &self,
        work: impl for<'s> FnOnce(
            &'s mut State,
        )
            -> Pin<Box<dyn Future<Output = Result<T, DatabaseError>> + Send + 's>>
        + Send
        + 'static,
    ) -> Answer<'static, T> {
        let (config, resolver, state) =
            (self.config.clone(), self.resolver.clone(), self.state.clone());
        self.spawn(async move {
            let mut state = state.lock().await;
            if state.connection.is_none() {
                connect(&config, resolver.as_ref(), &mut state).await?;
            }
            let answer = work(&mut state).await;
            if state.connection.as_ref().is_some_and(|it| it.broken) {
                state.connection = None;
            }
            answer
        })
    }
}

/// A socket to one server, and its hello.
async fn open(
    config: &MongoConfig,
    host: &str,
    port: u16,
) -> Result<(Connection, Document), Failure> {
    let product = config.product();
    let address = format!("{host}:{port}");
    let tcp = tokio::time::timeout(Duration::from_secs(8), TcpStream::connect((host, port)))
        .await
        .map_err(|_| {
            Failure::Said(format!("Couldn't reach {product} at {address} — no answer in 8 s"))
        })?
        .map_err(|error| {
            Failure::Said(format!("Couldn't reach {product} at {address} — {error}"))
        })?;
    let _ = tcp.set_nodelay(true);
    let trust = match config.ssl_mode {
        SslMode::Disable | SslMode::Prefer => None,
        SslMode::Require => Some(Trust::Any { sni: false }),
        SslMode::VerifyFull if config.ca_file.trim().is_empty() => Some(Trust::System),
        SslMode::VerifyFull => Some(Trust::Bundle(config.ca_file.trim().to_string())),
    };
    let socket: Box<dyn Socket> = match trust {
        None => Box::new(tcp),
        Some(trust) => {
            let tls = overterm_database_tls::client(&trust)
                .map_err(|error| Failure::Said(format!("TLS couldn't be set up: {error}")))?;
            let name = config.server_name.clone().unwrap_or_else(|| host.to_string());
            match overterm_database_tls::connect(tcp, tls, &name).await {
                Ok(secured) => Box::new(secured),
                Err(error) => {
                    let said = error.strip_prefix("TLS failed: ").unwrap_or(&error);
                    return Err(Failure::Said(format!(
                        "TLS with {address} failed — {}",
                        tls_words(said)
                    )));
                }
            }
        }
    };
    let mut connection = Connection {
        socket,
        buffer: Vec::new(),
        next: 1,
        address: address.clone(),
        product,
        documentdb: config.kind == Kind::Documentdb,
        on_secondary: false,
        broken: false,
    };
    let client = doc(vec![
        ("application", Value::Document(doc(vec![("name", Value::String("Overterm".into()))]))),
        (
            "driver",
            Value::Document(doc(vec![
                ("name", Value::String("overterm".into())),
                ("version", Value::String(env!("CARGO_PKG_VERSION").into())),
            ])),
        ),
        ("os", Value::Document(doc(vec![("type", Value::String(os_type().into()))]))),
    ]);
    let mechanisms = (!config.user.is_empty())
        .then(|| Value::String(format!("{}.{}", config.auth_database(), config.user)));
    let mut hello = doc(vec![
        ("hello", Value::Int32(1)),
        ("helloOk", Value::Bool(true)),
        ("client", Value::Document(client)),
    ]);
    hello.set("saslSupportedMechs", mechanisms.clone());
    let timeout = Some(Duration::from_secs(10));
    let answered = match connection.send(hello, "admin", timeout).await {
        // Before hello (MongoDB 4.4, DocumentDB's older engines): isMaster.
        Err(Failure::Server(error)) if error.code == Some(59) => {
            let mut legacy =
                doc(vec![("isMaster", Value::Int32(1)), ("helloOk", Value::Bool(true))]);
            legacy.set("saslSupportedMechs", mechanisms);
            connection.send(legacy, "admin", timeout).await
        }
        other => other,
    };
    match answered {
        Ok(hello) => Ok((connection, hello)),
        Err(Failure::Server(error)) => Err(Failure::Said(error.message)),
        Err(Failure::Said(said)) if said.contains("closed the connection") => Err(Failure::Said(
            if config.ssl_mode == SslMode::Disable || config.ssl_mode == SslMode::Prefer {
                format!(
                    "{address} closed the connection before answering — if it wants TLS (DocumentDB's does), turn TLS on."
                )
            } else {
                format!(
                    "{address} closed the connection during TLS — it may not speak TLS: try with TLS off."
                )
            },
        )),
        Err(Failure::Said(said)) => {
            Err(Failure::Said(format!("{address} didn't answer as {product} — {said}")))
        }
    }
}

async fn connect(
    config: &MongoConfig,
    resolver: &dyn dns::Resolver,
    state: &mut State,
) -> Result<(), DatabaseError> {
    let mut auth_source = config.auth_source.clone();
    let seeds: Vec<(String, u16)> = if config.srv {
        let found = dns::resolve(resolver, &config.host).await.map_err(DatabaseError::failed)?;
        if auth_source.is_empty()
            && let Some(source) = found.options.get("authsource")
        {
            auth_source = source.clone();
        }
        found.hosts
    } else {
        let fallback = config.port.or(config.kind.default_port()).unwrap_or(27017);
        let mut seeds: Vec<(String, u16)> = config
            .host
            .split(',')
            .map(str::trim)
            .filter(|it| !it.is_empty())
            .map(|item| {
                let (host, port) = mongo::split(item);
                let host = if host.is_empty() { "127.0.0.1".to_string() } else { host };
                (host, port.and_then(|it| u16::try_from(it).ok()).unwrap_or(fallback))
            })
            .collect();
        if seeds.is_empty() {
            seeds.push(("127.0.0.1".into(), fallback));
        }
        seeds
    };
    let source = if auth_source.is_empty() { "admin".to_string() } else { auth_source };
    // Several seeds (or srv's): a replica set, whose primary is found. One,
    // or a tunnel's local end: that server and no other.
    let discover = seeds.len() > 1 || config.srv;
    let mut failures = Vec::new();
    for (host, port) in seeds {
        let attempt = async {
            let (mut connection, mut hello) = open(config, &host, port).await?;
            if discover
                && !writable(&hello)
                && let Some(primary) = string(hello.get("primary"))
            {
                let (to, at) = mongo::split(primary);
                let at = at.and_then(|it| u16::try_from(it).ok()).unwrap_or(27017);
                // The primary can't be reached from here: the member that
                // answered reads.
                if let Ok(found) = open(config, &to, at).await {
                    connection.close().await;
                    (connection, hello) = found;
                }
            }
            connection.on_secondary = !writable(&hello);
            authenticate(config, &mut connection, &hello, &source).await?;
            Ok::<_, Failure>((connection, hello))
        };
        match attempt.await {
            Ok((connection, hello)) => {
                state.connection = Some(connection);
                state.hello = Some(hello);
                return Ok(());
            }
            Err(failure) => {
                let words = match failure {
                    Failure::Server(error) => error.message,
                    Failure::Said(words) => words,
                };
                // A password refused is refused by every member: said at once.
                if words.starts_with("Authentication failed") {
                    return Err(DatabaseError::failed(words));
                }
                failures.push(words);
            }
        }
    }
    Err(DatabaseError::failed(failures.join("\n")))
}

async fn authenticate(
    config: &MongoConfig,
    connection: &mut Connection,
    hello: &Document,
    source: &str,
) -> Result<(), Failure> {
    if config.user.is_empty() {
        return Ok(());
    }
    let password = config.password.as_ref().map(|it| it.as_str()).unwrap_or_default();
    if password.is_empty() {
        return Err(Failure::Said(format!(
            "{} signs {} in with a password, and none was given (authMechanismRequiresPassword).",
            config.product(),
            config.user
        )));
    }
    let offered: Vec<&str> = array(hello.get("saslSupportedMechs"))
        .iter()
        .filter_map(|it| match it {
            Value::String(name) => Some(name.as_str()),
            _ => None,
        })
        .collect();
    // SHA-256 when the user has it; SHA-1 for older users and DocumentDB.
    let mechanism = if offered.contains(&"SCRAM-SHA-256")
        || (offered.is_empty() && config.kind == Kind::Mongodb)
    {
        Mechanism::Sha256
    } else {
        Mechanism::Sha1
    };
    match scram(config, connection, mechanism, password, source).await {
        // A server that didn't say: SHA-1 is everyone's.
        Err(Failure::Server(error))
            if offered.is_empty() && mechanism == Mechanism::Sha256 && error.code == Some(18) =>
        {
            scram(config, connection, Mechanism::Sha1, password, source).await
        }
        other => other,
    }
    .map_err(|failure| match failure {
        Failure::Server(error) if error.code == Some(18) => Failure::Said(format!(
            "Authentication failed: {} refused {} in the auth database {source} ({}) — the user, the password or the auth database is wrong.",
            config.product(),
            config.user,
            mechanism.name()
        )),
        Failure::Server(error) => Failure::Said(error.message),
        said => said,
    })
}

async fn scram(
    config: &MongoConfig,
    connection: &mut Connection,
    mechanism: Mechanism,
    password: &str,
    source: &str,
) -> Result<(), Failure> {
    let product = config.product();
    let exchange = Scram::new(mechanism, &config.user, password, None)
        .map_err(|_| Failure::Said("Authentication failed: no random bytes for a nonce.".into()))?;
    let timeout = Some(Duration::from_secs(15));
    let start = connection
        .send(
            doc(vec![
                ("saslStart", Value::Int32(1)),
                ("mechanism", Value::String(mechanism.name().into())),
                ("payload", Value::Binary(0, exchange.client_first().into_bytes())),
                ("autoAuthorize", Value::Int32(1)),
                ("options", Value::Document(doc(vec![("skipEmptyExchange", Value::Bool(true))]))),
            ]),
            source,
            timeout,
        )
        .await?;
    let (Some(Value::Binary(_, first)), Some(conversation)) =
        (start.get("payload"), start.get("conversationId"))
    else {
        return Err(Failure::Said(format!("{product} answered saslStart without a challenge.")));
    };
    let (message, signature) = exchange
        .client_final(&String::from_utf8_lossy(first))
        .map_err(|it| Failure::Said(format!("Authentication failed: {it}")))?;
    let mut reply = connection
        .send(
            doc(vec![
                ("saslContinue", Value::Int32(1)),
                ("conversationId", conversation.clone()),
                ("payload", Value::Binary(0, message.into_bytes())),
            ]),
            source,
            timeout,
        )
        .await?;
    let Some(Value::Binary(_, last)) = reply.get("payload") else {
        return Err(Failure::Said(format!("{product} ended SCRAM without its signature.")));
    };
    mongo::verify(&String::from_utf8_lossy(last), &signature)
        .map_err(|it| Failure::Said(format!("Authentication failed: {it}")))?;
    // A server that ignores skipEmptyExchange wants one more, empty.
    let mut rounds = 0;
    while reply.get("done").and_then(Value::bool) != Some(true) && rounds < 2 {
        reply = connection
            .send(
                doc(vec![
                    ("saslContinue", Value::Int32(1)),
                    ("conversationId", conversation.clone()),
                    ("payload", Value::Binary(0, Vec::new())),
                ]),
                source,
                timeout,
            )
            .await?;
        rounds += 1;
    }
    Ok(())
}

fn open_connection(state: &mut State) -> Result<&mut Connection, DatabaseError> {
    state.connection.as_mut().ok_or(DatabaseError::NotConnected)
}

/// A command as the console's, its errors in words.
async fn command(
    state: &mut State,
    body: Document,
    database: &str,
) -> Result<Document, DatabaseError> {
    Ok(open_connection(state)?.send(body, database, None).await?)
}

/// A cursor's documents, up to one past `limit` (so "there are more" is
/// known), the rest of the cursor closed.
async fn documents(
    state: &mut State,
    command: &Command,
    database: &str,
    limit: usize,
) -> Result<Vec<Document>, DatabaseError> {
    let mut body = command.body.clone();
    let own = command.limit.and_then(|it| usize::try_from(it).ok());
    let wanted = own.unwrap_or(usize::MAX).min(limit.saturating_add(1));
    let name = command.name().to_string();
    if name == "find" {
        if let Some(own) = command.limit {
            body.set("limit", Some(Value::Int64(own)));
        }
        body.set("batchSize", Some(Value::Int64(wanted as i64)));
    } else if body.get("cursor").is_some() || name == "aggregate" || name.starts_with("list") {
        let mut cursor = document(body.get("cursor")).cloned().unwrap_or_default();
        cursor.set("batchSize", Some(Value::Int64(wanted.min(100_000) as i64)));
        body.set("cursor", Some(Value::Document(cursor)));
    }
    let reply = self::command(state, body, database).await?;
    let Some(cursor) = document(reply.get("cursor")) else { return Ok(Vec::new()) };
    let mut found = documents_of(cursor.get("firstBatch"));
    let mut id = cursor.get("id").and_then(Value::int).unwrap_or(0);
    let namespace = string(cursor.get("ns")).unwrap_or_default().to_string();
    let (in_database, collection) = match namespace.split_once('.') {
        Some((database, collection)) => (database.to_string(), collection.to_string()),
        None => {
            let database = if namespace.is_empty() { database } else { &namespace };
            (database.to_string(), command.collection.clone().unwrap_or_default())
        }
    };
    while id != 0 && found.len() < wanted {
        let more = self::command(
            state,
            doc(vec![
                ("getMore", Value::Int64(id)),
                ("collection", Value::String(collection.clone())),
                ("batchSize", Value::Int64((wanted - found.len()) as i64)),
            ]),
            &in_database,
        )
        .await?;
        let next = document(more.get("cursor"));
        found.extend(documents_of(next.and_then(|it| it.get("nextBatch"))));
        id = next.and_then(|it| it.get("id")).and_then(Value::int).unwrap_or(0);
    }
    if id != 0 {
        let kill = doc(vec![
            ("killCursors", Value::String(collection)),
            ("cursors", Value::Array(vec![Value::Int64(id)])),
        ]);
        let _ = self::command(state, kill, &in_database).await;
    }
    Ok(found)
}

async fn run(
    state: &mut State,
    command: Command,
    limit: usize,
) -> Result<QueryResult, DatabaseError> {
    let database = command.database.clone().unwrap_or_else(|| state.current.clone());
    Ok(match &command.action {
        Action::Use(name) => {
            state.current = name.clone();
            QueryResult::said(format!("Now on {name}"))
        }
        Action::Cursor => shell::rows(&documents(state, &command, &database, limit).await?, limit),
        Action::FindOne => {
            let found = documents(state, &command, &database, 1).await?;
            if found.is_empty() {
                return Ok(QueryResult::said("No document matched."));
            }
            shell::rows(&found, 1)
        }
        Action::Count => {
            let found = documents(state, &command, &database, 1).await?;
            let n = found.first().and_then(|it| it.get("n")).and_then(Value::int).unwrap_or(0);
            counted(n)
        }
        Action::Distinct => {
            let reply = self::command(state, command.body.clone(), &database).await?;
            shell::values(array(reply.get("values")), limit)
        }
        Action::Write => {
            let reply = self::command(state, command.body.clone(), &database).await?;
            let errors = array(reply.get("writeErrors"));
            if let Some(first) = errors.first()
                && reply.get("n").and_then(Value::int).unwrap_or(0) == 0
            {
                let error = document(Some(first));
                let get = |key| error.and_then(|it| it.get(key));
                return Err(DatabaseError::failed(words(
                    string(get("errmsg")).unwrap_or("The write failed."),
                    get("code").and_then(Value::int),
                    string(get("codeName")),
                )));
            }
            shell::write(&reply, &command)
        }
        Action::FindAndModify => {
            let reply = self::command(state, command.body.clone(), &database).await?;
            match document(reply.get("value")) {
                Some(found) => shell::rows(std::slice::from_ref(found), 1),
                None => QueryResult::said("No document matched."),
            }
        }
        Action::ShowDatabases => {
            let reply = self::command(state, command.body.clone(), "admin").await?;
            let mut result = QueryResult {
                columns: vec!["name".into(), "size".into(), "empty".into()],
                types: vec!["string".into(), "long".into(), "bool".into()],
                ..QueryResult::default()
            };
            for entry in documents_of(reply.get("databases")) {
                let bytes = entry.get("sizeOnDisk").and_then(Value::int);
                result.rows.push(vec![
                    string(entry.get("name")).map(str::to_owned),
                    bytes.map(size),
                    entry.get("empty").and_then(Value::cell),
                ]);
            }
            result
        }
        Action::ShowCollections | Action::CollectionNames => {
            let mut found = documents(state, &command, &database, 100_000).await?;
            let name = |it: &Document| string(it.get("name")).map(str::to_owned);
            found.sort_by_key(|it| name(it).unwrap_or_default());
            if command.action == Action::CollectionNames {
                QueryResult {
                    columns: vec!["name".into()],
                    types: vec!["string".into()],
                    rows: found.iter().map(|it| vec![name(it)]).collect(),
                    ..QueryResult::default()
                }
            } else {
                QueryResult {
                    columns: vec!["name".into(), "type".into()],
                    types: vec!["string".into(), "string".into()],
                    rows: found
                        .iter()
                        .map(|it| vec![name(it), string(it.get("type")).map(str::to_owned)])
                        .collect(),
                    ..QueryResult::default()
                }
            }
        }
        Action::Command => {
            let reply = self::command(state, command.body.clone(), &database).await?;
            if command.name() == "count" {
                return Ok(counted(reply.get("n").and_then(Value::int).unwrap_or(0)));
            }
            if let Some(cursor) = document(reply.get("cursor"))
                && let Some(Value::Array(_)) = cursor.get("firstBatch")
            {
                return Ok(shell::rows(&documents_of(cursor.get("firstBatch")), limit));
            }
            let mut shown = reply;
            for noise in ["ok", "$clusterTime", "operationTime", "$db"] {
                shown.set(noise, None);
            }
            if shown.is_empty() {
                return Ok(QueryResult::said("Done"));
            }
            shell::fields(&shown)
        }
    })
}

fn counted(n: i64) -> QueryResult {
    QueryResult {
        columns: vec!["count".into()],
        types: vec!["long".into()],
        rows: vec![vec![Some(n.to_string())]],
        ..QueryResult::default()
    }
}

/// The databases — the console's first; admin, config and local only when
/// it is one of them.
pub fn schema_names(mut names: Vec<String>, current: &str) -> Vec<String> {
    names.retain(|it| !["admin", "config", "local"].contains(&it.as_str()) || it == current);
    if !names.iter().any(|it| it == current) {
        names.push(current.to_string());
    }
    names.sort_by(|a, b| (a != current, a).cmp(&(b != current, b)));
    names
}

async fn collections(state: &mut State, schema: &str) -> Result<Vec<CatalogTable>, DatabaseError> {
    let listing = |authorized: bool| {
        let mut body =
            doc(vec![("listCollections", Value::Int32(1)), ("nameOnly", Value::Bool(true))]);
        if authorized {
            body.set("authorizedCollections", Some(Value::Bool(true)));
        }
        Command {
            database: None,
            collection: None,
            method: "listCollections".into(),
            body,
            action: Action::Cursor,
            limit: None,
        }
    };
    let found = match documents(state, &listing(true), schema, 100_000).await {
        Ok(found) => found,
        // DocumentDB's older engines don't know authorizedCollections.
        Err(_) => documents(state, &listing(false), schema, 100_000).await?,
    };
    let mut tables: Vec<CatalogTable> = found
        .iter()
        .filter_map(|entry| {
            let name = string(entry.get("name"))?;
            (!name.starts_with("system.")).then(|| CatalogTable {
                schema: schema.to_string(),
                name: name.to_string(),
                is_view: string(entry.get("type")) == Some("view"),
                detail: None,
            })
        })
        .collect();
    tables.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(tables)
}

impl Driver for MongoDriver {
    fn monitoring(&self) -> Option<&dyn overterm_database::monitoring::Monitoring> {
        Some(self)
    }

    fn editing(&self) -> Option<&dyn overterm_database::editing::TableEditing> {
        Some(self)
    }

    fn user_management(&self) -> Option<&dyn overterm_database::users::UserManagement> {
        Some(self)
    }

    fn connect(&self) -> Answer<'_, ()> {
        self.with(|_| Box::pin(async { Ok(()) }))
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        let state = self.state.clone();
        let running = self.runtime.spawn(async move {
            if let Some(mut connection) = state.lock().await.connection.take() {
                connection.close().await;
            }
        });
        Box::pin(async move {
            let _ = running.await;
        })
    }

    fn execute<'a>(&'a self, statement: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        let command = match shell::read(statement, &mut SystemFresh) {
            Ok(command) => command,
            Err(error) => return Box::pin(async move { Err(DatabaseError::failed(error.0)) }),
        };
        // Refused before it is sent, whoever asks.
        if self.config.read_only && !command.only_reads() {
            let verb = command.method.clone();
            return Box::pin(async move { Err(DatabaseError::ReadOnly(verb)) });
        }
        self.with(move |state| {
            Box::pin(async move {
                let started = Instant::now();
                let mut result = run(state, command, limit.max(1)).await?;
                result.duration = started.elapsed();
                Ok(result)
            })
        })
    }

    fn schemas(&self) -> Answer<'_, Vec<String>> {
        self.with(|state| {
            Box::pin(async move {
                let body =
                    doc(vec![("listDatabases", Value::Int32(1)), ("nameOnly", Value::Bool(true))]);
                // A user who may not list databases still has its own.
                let names = match command(state, body, "admin").await {
                    Ok(reply) => documents_of(reply.get("databases"))
                        .iter()
                        .filter_map(|it| string(it.get("name")).map(str::to_owned))
                        .collect(),
                    Err(_) => Vec::new(),
                };
                Ok(schema_names(names, &state.current))
            })
        })
    }

    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        let schema = schema.to_string();
        self.with(move |state| Box::pin(async move { collections(state, &schema).await }))
    }

    /// Each collection's fields, from its first documents: a collection has
    /// no schema of its own to read.
    fn columns<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        let schema = schema.to_string();
        self.with(move |state| {
            Box::pin(async move {
                let tables = collections(state, &schema).await?;
                let mut columns = Vec::new();
                // One collection this user may not read leaves the others;
                // none read is a failure.
                let mut refused = None;
                for table in tables.iter().take(SAMPLED_COLLECTIONS) {
                    let sample = Command {
                        database: None,
                        collection: Some(table.name.clone()),
                        method: "find".into(),
                        body: doc(vec![("find", Value::String(table.name.clone()))]),
                        action: Action::Cursor,
                        limit: Some(SAMPLE_SIZE as i64),
                    };
                    match documents(state, &sample, &schema, SAMPLE_SIZE).await {
                        Ok(found) => {
                            columns.extend(fields(&found).into_iter().map(|(name, kind)| {
                                CatalogColumn {
                                    table: table.name.clone(),
                                    name,
                                    kind,
                                    nullable: true,
                                }
                            }))
                        }
                        Err(error) => refused = Some(error),
                    }
                }
                match refused {
                    Some(error) if columns.is_empty() => Err(error),
                    _ => Ok(columns),
                }
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_read_as_finder_counts() {
        // Swift's answers (`overterm_database::byte_count` has the whole table).
        assert_eq!(size(0), "Zero KB");
        assert_eq!(size(1), "1 byte");
        assert_eq!(size(999), "999 bytes");
        assert_eq!(size(8192), "8 KB");
        assert_eq!(size(1_500_000), "1.5 MB");
        assert_eq!(size(250_000_000), "250 MB");
        assert_eq!(size(3_210_000_000), "3.21 GB");
    }

    #[test]
    fn the_consoles_database_comes_first() {
        let names = ["shop", "admin", "config", "local", "a"].map(String::from).to_vec();
        assert_eq!(schema_names(names.clone(), "shop"), ["shop", "a"]);
        assert_eq!(schema_names(names, "admin"), ["admin", "a", "shop"]);
        assert_eq!(schema_names(vec![], "test"), ["test"]);
    }

    #[test]
    fn fields_are_met_in_order_with_id_first() {
        let one =
            Document::new(vec![("name".into(), Value::Null), ("_id".into(), Value::Int32(1))]);
        let two = Document::new(vec![
            ("name".into(), Value::String("a".into())),
            ("age".into(), Value::Int64(3)),
        ]);
        assert_eq!(
            fields(&[one, two]),
            [
                ("_id".to_string(), "int".to_string()),
                ("name".into(), "string".into()),
                ("age".into(), "long".into())
            ]
        );
    }

    #[test]
    fn a_refusal_names_its_code_and_documentdb_says_its_own() {
        let reply = Document::new(vec![
            ("ok".into(), Value::Double(0.0)),
            ("errmsg".into(), Value::String("no such command: 'x'".into())),
            ("code".into(), Value::Int32(59)),
            ("codeName".into(), Value::String("CommandNotFound".into())),
        ]);
        assert_eq!(
            ServerError::new(&reply, false).message,
            "no such command: 'x' (CommandNotFound)"
        );
        assert_eq!(
            ServerError::new(&reply, true).message,
            "no such command: 'x' (CommandNotFound) — Amazon DocumentDB doesn't support this, though MongoDB does."
        );
        assert!(
            tls_words("invalid peer certificate: UnknownIssuer")
                .starts_with("its certificate isn't trusted here")
        );
    }
}
