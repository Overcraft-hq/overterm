//! Redis as a database connection (Swift's `RedisDriver`): RESP over TCP or
//! TLS from the first byte (rediss), no
//! client library — a command is an array of strings, a reply one value
//! (`overterm_database::redis`). The catalog is Redis's own: the databases
//! with keys in them (INFO keyspace) as schemas, a database's keys (SCAN,
//! capped) as its tables, no columns. A console line is a command as
//! redis-cli takes it; `VIEW key` is Overterm's own, a key's value whatever
//! its type.

use std::collections::BTreeSet;
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;
use std::time::{Duration, Instant};

use overterm_database::completion::{CatalogColumn, CatalogTable};
use overterm_database::connection::SslMode;
use overterm_database::driver::{Answer, Driver};
use overterm_database::monitoring::{
    MonitorGap, MonitorPart, Monitored, Monitoring, ServerOverview, Session, SessionStop, SlowQuery,
};
use overterm_database::redis::{self, Value};
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database_tls::Trust;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Handle;
use tokio::sync::Mutex;
use zeroize::Zeroizing;

mod manage;
pub mod monitor;
pub mod users;

pub use manage::acl_list;

/// Keys a database lists in the tree at most: SCAN stops there.
pub const KEY_LIMIT: usize = 1000;

/// What a Redis connection opens.
#[derive(Clone)]
pub struct RedisConfig {
    /// Empty: 127.0.0.1.
    pub host: String,
    pub port: u16,
    /// Empty: the password alone (Redis before 6, or the default user).
    pub user: String,
    pub password: Option<Zeroizing<String>>,
    /// The database it starts on: "3", "db3" or nothing (0).
    pub database: String,
    /// Redis doesn't negotiate TLS: Disable and Prefer are plain, Require
    /// encrypts without checking the certificate, Verify Full checks it
    /// against the system's certificates and the host's name.
    pub ssl_mode: SslMode,
    /// The name Verify Full checks when `host` is a tunnel's local end.
    pub server_name: Option<String>,
    /// The server's page kills no client (the console's own check is the
    /// session's, before a command is sent).
    pub read_only: bool,
}

impl std::fmt::Debug for RedisConfig {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RedisConfig")
            .field("host", &self.host)
            .field("port", &self.port)
            .finish_non_exhaustive()
    }
}

/// The database a connection names: "3", "db3" or nothing (0).
pub fn database(text: &str) -> i64 {
    let lower = text.to_lowercase();
    let digits = lower.strip_prefix("db").unwrap_or(&lower);
    digits.trim_matches(|c| c == ' ' || c == '\t').parse().unwrap_or(0)
}

/// Seconds as a person reads them: 45 s, 12 min, 3 h 20 min, 2 d 4 h.
pub fn duration(seconds: i64) -> String {
    if seconds < 60 {
        return format!("{seconds} s");
    }
    if seconds < 3600 {
        return format!("{} min", seconds / 60);
    }
    if seconds < 86400 {
        let minutes = if seconds % 3600 >= 60 {
            format!(" {} min", seconds % 3600 / 60)
        } else {
            String::new()
        };
        return format!("{} h{minutes}", seconds / 3600);
    }
    let hours = if seconds % 86400 >= 3600 {
        format!(" {} h", seconds % 86400 / 3600)
    } else {
        String::new()
    };
    format!("{} d{hours}", seconds / 86400)
}

/// A TTL's reply as words.
pub fn ttl_text(value: &Value) -> String {
    match value {
        Value::Integer(seconds) if *seconds < 0 => "no expiry".into(),
        Value::Integer(seconds) => format!("expires in {}", duration(*seconds)),
        _ => String::new(),
    }
}

/// The command that reads a key of this type; `None` for one Overterm doesn't read.
pub fn read_command(kind: &str, key: &str, limit: usize) -> Option<Vec<String>> {
    let last = limit.saturating_sub(1).to_string();
    let words: Vec<&str> = match kind {
        "string" => vec!["GET", key],
        "hash" => vec!["HGETALL", key],
        "list" => vec!["LRANGE", key, "0", &last],
        "set" => {
            return Some(
                ["SSCAN", key, "0", "COUNT"]
                    .iter()
                    .map(|it| it.to_string())
                    .chain([limit.to_string()])
                    .collect(),
            );
        }
        "zset" => vec!["ZRANGE", key, "0", &last, "WITHSCORES"],
        "stream" => {
            return Some(
                ["XRANGE", key, "-", "+", "COUNT"]
                    .iter()
                    .map(|it| it.to_string())
                    .chain([limit.to_string()])
                    .collect(),
            );
        }
        "ReJSON-RL" => vec!["JSON.GET", key],
        _ => return None,
    };
    Some(words.into_iter().map(String::from).collect())
}

trait Socket: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Socket for T {}

/// The socket and what is read of it.
struct Connection {
    socket: Box<dyn Socket>,
    buffer: Vec<u8>,
}

impl Connection {
    /// Commands written together, their replies in order: a page of keys'
    /// types costs one round trip, not a thousand.
    async fn send_all(&mut self, commands: &[Vec<String>]) -> Result<Vec<Value>, DatabaseError> {
        let mut bytes = Vec::new();
        for command in commands {
            bytes.extend(redis::encode(command));
        }
        self.socket.write_all(&bytes).await.map_err(lost)?;
        let mut values = Vec::with_capacity(commands.len());
        while values.len() < commands.len() {
            values.push(self.next_value().await?);
        }
        Ok(values)
    }

    /// The next value the server sends: a reply, or what a channel heard.
    async fn next_value(&mut self) -> Result<Value, DatabaseError> {
        loop {
            match redis::decode(&self.buffer) {
                Ok(Some((value, used))) => {
                    self.buffer.drain(..used);
                    return Ok(value);
                }
                Ok(None) => {
                    let mut chunk = [0u8; 16 * 1024];
                    let read = self.socket.read(&mut chunk).await.map_err(lost)?;
                    if read == 0 {
                        return Err(DatabaseError::failed("Redis closed the connection."));
                    }
                    self.buffer.extend_from_slice(&chunk[..read]);
                }
                Err(error) => {
                    return Err(DatabaseError::failed(format!(
                        "Redis answered what isn't RESP: {error}"
                    )));
                }
            }
        }
    }
}

/// A message heard on a channel listened to; the pattern it matched, for
/// a pattern's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heard {
    pub channel: String,
    pub pattern: Option<String>,
    pub message: String,
}

/// Whether a channel's name is a pattern — PSUBSCRIBE's, not SUBSCRIBE's.
pub fn is_pattern(name: &str) -> bool {
    name.contains(['*', '?', '['])
}

/// What a listening connection sent, when it is a message.
fn heard(value: &Value) -> Option<Heard> {
    let Value::Array(Some(items)) = value else { return None };
    let texts: Vec<String> = items.iter().filter_map(Value::text).collect();
    match texts.as_slice() {
        [kind, channel, message] if kind == "message" => {
            Some(Heard { channel: channel.clone(), pattern: None, message: message.clone() })
        }
        [kind, pattern, channel, message] if kind == "pmessage" => Some(Heard {
            channel: channel.clone(),
            pattern: Some(pattern.clone()),
            message: message.clone(),
        }),
        _ => None,
    }
}

/// Channels listened to on a connection of their own (Pub/Sub). Dropped,
/// it stops and its connection closes.
pub struct Listening {
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Listening {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn lost(error: std::io::Error) -> DatabaseError {
    DatabaseError::failed(format!("The connection to Redis was lost: {error}"))
}

struct State {
    connection: Option<Connection>,
    /// The database the console is on (its SELECTs).
    current: i64,
    /// The database the connection is on now: the browser moves it, and the
    /// console's next command moves it back.
    selected: i64,
}

pub struct RedisDriver {
    config: RedisConfig,
    runtime: Handle,
    /// One operation at a time: a SELECT and the command after it must not
    /// have another's in between.
    state: Arc<Mutex<State>>,
}

fn words(arguments: &[&str]) -> Vec<String> {
    arguments.iter().map(|it| it.to_string()).collect()
}

async fn open(config: &RedisConfig, state: &mut State) -> Result<(), DatabaseError> {
    if state.connection.is_some() {
        return Ok(());
    }
    let host = if config.host.is_empty() { "127.0.0.1" } else { config.host.as_str() };
    let port = config.port;
    let trust = match config.ssl_mode {
        SslMode::Disable | SslMode::Prefer => None,
        SslMode::Require => Some(Trust::Any { sni: false }),
        SslMode::VerifyFull => Some(Trust::System),
    };
    let tls = trust
        .map(|it| overterm_database_tls::client(&it))
        .transpose()
        .map_err(DatabaseError::failed)?;
    let socket = tokio::time::timeout(Duration::from_secs(5), TcpStream::connect((host, port)))
        .await
        .map_err(|_| {
            DatabaseError::failed(format!(
                "Couldn't reach Redis at {host}:{port} — it didn't answer in time."
            ))
        })?
        .map_err(|error| {
            DatabaseError::failed(format!("Couldn't reach Redis at {host}:{port} — {error}"))
        })?;
    let _ = socket.set_nodelay(true);
    let socket: Box<dyn Socket> = match tls {
        None => Box::new(socket),
        Some(tls) => {
            let name = config.server_name.clone().unwrap_or_else(|| host.to_string());
            let secured = tokio::time::timeout(
                Duration::from_secs(5),
                overterm_database_tls::connect(socket, tls, &name),
            )
            .await
            .map_err(|_| {
                DatabaseError::failed(format!(
                    "TLS failed: {host}:{port} didn't finish the handshake in time."
                ))
            })?
            .map_err(DatabaseError::failed)?;
            Box::new(secured)
        }
    };
    let mut connection = Connection { socket, buffer: Vec::new() };
    if let Some(password) = config.password.as_ref().filter(|it| !it.is_empty()) {
        let auth = if config.user.is_empty() {
            vec!["AUTH".to_string(), password.to_string()]
        } else {
            vec!["AUTH".to_string(), config.user.clone(), password.to_string()]
        };
        let auth = Zeroizing::new(auth);
        if let Value::Error(message) =
            connection.send_all(std::slice::from_ref(&auth)).await?.remove(0)
        {
            return Err(DatabaseError::failed(message));
        }
    }
    // A server that wants a password and got none says so here, not later;
    // a TLS port spoken to in plain text closes here.
    if let Value::Error(message) = connection.send_all(&[words(&["PING"])]).await?.remove(0) {
        return Err(DatabaseError::failed(message));
    }
    state.current = database(&config.database);
    state.selected = 0;
    state.connection = Some(connection);
    if let Err(error) = select(state, state.current).await {
        state.connection = None;
        return Err(error);
    }
    Ok(())
}

async fn select(state: &mut State, db: i64) -> Result<(), DatabaseError> {
    if db == state.selected {
        return Ok(());
    }
    let connection = state.connection.as_mut().ok_or(DatabaseError::NotConnected)?;
    if let Value::Error(message) =
        connection.send_all(&[words(&["SELECT", &db.to_string()])]).await?.remove(0)
    {
        return Err(DatabaseError::failed(message));
    }
    state.selected = db;
    Ok(())
}

/// A key's value, read as its type asks — and what it is, said.
async fn view(state: &mut State, key: &str, limit: usize) -> Result<QueryResult, DatabaseError> {
    let current = state.current;
    let connection = state.connection.as_mut().ok_or(DatabaseError::NotConnected)?;
    let head = connection.send_all(&[words(&["TYPE", key]), words(&["TTL", key])]).await?;
    let Value::Simple(kind) = &head[0] else {
        return Err(DatabaseError::failed(
            head[0].text().unwrap_or_else(|| "Couldn't read the key's type.".into()),
        ));
    };
    let ttl = ttl_text(&head[1]);
    let Some(command) = read_command(kind, key, limit) else {
        if kind == "none" {
            return Ok(QueryResult::said(format!("No key {key} in db{current}.")));
        }
        return Ok(QueryResult::said(format!(
            "{key} is a {kind}, which Overterm doesn't read — try its own commands."
        )));
    };
    let reply = connection.send_all(std::slice::from_ref(&command)).await?.remove(0);
    let mut result = redis::result(&command, &reply, limit)?;
    result.message = Some(format!("{kind} · {ttl}"));
    Ok(result)
}

impl RedisDriver {
    /// A driver whose I/O runs on `runtime`; its futures may be awaited anywhere.
    pub fn new(config: RedisConfig, runtime: Handle) -> RedisDriver {
        RedisDriver {
            config,
            runtime,
            state: Arc::new(Mutex::new(State { connection: None, current: 0, selected: 0 })),
        }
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

    /// Commands on a database (`None`: the console's), for the key browser and
    /// the server's page; the replies in order.
    pub fn pipeline(
        &self,
        commands: Vec<Vec<String>>,
        db: Option<i64>,
    ) -> Answer<'static, Vec<Value>> {
        let config = self.config.clone();
        let state = self.state.clone();
        self.spawn(async move {
            let mut state = state.lock().await;
            open(&config, &mut state).await?;
            let db = db.unwrap_or(state.current);
            select(&mut state, db).await?;
            let connection = state.connection.as_mut().ok_or(DatabaseError::NotConnected)?;
            let replies = connection.send_all(&commands).await;
            if replies.is_err() {
                state.connection = None;
            }
            replies
        })
    }

    /// `channels` listened to on a connection of its own — a name with `*`,
    /// `?` or `[` as a pattern —, each message told to `told` as it comes;
    /// a failure told once, and it stops. The console's connection is left
    /// free: a listening connection takes no other command.
    pub fn listen(
        &self,
        channels: &[String],
        told: impl Fn(Result<Heard, DatabaseError>) + Send + Sync + 'static,
    ) -> Listening {
        let config = self.config.clone();
        let commands: Vec<Vec<String>> = channels
            .iter()
            .map(|it| {
                let verb = if is_pattern(it) { "PSUBSCRIBE" } else { "SUBSCRIBE" };
                vec![verb.to_owned(), it.clone()]
            })
            .collect();
        let task = self.runtime.spawn(async move {
            let mut state = State { connection: None, current: 0, selected: 0 };
            let listened = async {
                open(&config, &mut state).await?;
                let connection = state.connection.as_mut().ok_or(DatabaseError::NotConnected)?;
                for reply in connection.send_all(&commands).await? {
                    if let Value::Error(message) = reply {
                        return Err(DatabaseError::failed(message));
                    }
                }
                loop {
                    let value = connection.next_value().await?;
                    if let Some(message) = heard(&value) {
                        told(Ok(message));
                    }
                }
            };
            let ended: Result<(), DatabaseError> = listened.await;
            if let Err(error) = ended {
                told(Err(error));
            }
        });
        Listening { task }
    }

    /// One command on a database.
    pub fn command(&self, arguments: Vec<String>, db: Option<i64>) -> Answer<'static, Value> {
        let replies = self.pipeline(vec![arguments], db);
        Box::pin(async move { Ok(replies.await?.remove(0)) })
    }

    /// One SCAN step: the keys it found and where the next starts ("0": done).
    pub fn scan(
        &self,
        db: i64,
        cursor: &str,
        pattern: &str,
        count: usize,
        kind: Option<&str>,
    ) -> Answer<'static, (Vec<String>, String)> {
        let mut command = words(&[
            "SCAN",
            cursor,
            "MATCH",
            if pattern.is_empty() { "*" } else { pattern },
            "COUNT",
            &count.to_string(),
        ]);
        if let Some(kind) = kind {
            command.extend(words(&["TYPE", kind]));
        }
        let reply = self.command(command, Some(db));
        Box::pin(async move {
            match reply.await? {
                Value::Error(message) => Err(DatabaseError::failed(message)),
                Value::Array(Some(parts)) if parts.len() == 2 => match &parts[1] {
                    Value::Array(Some(found)) => Ok((
                        found.iter().filter_map(Value::text).collect(),
                        parts[0].text().unwrap_or_else(|| "0".into()),
                    )),
                    _ => Ok((Vec::new(), "0".into())),
                },
                _ => Ok((Vec::new(), "0".into())),
            }
        })
    }

    /// The database the console is on.
    pub fn current(&self) -> Answer<'static, i64> {
        let state = self.state.clone();
        self.spawn(async move { Ok(state.lock().await.current) })
    }
}

impl Driver for RedisDriver {
    fn monitoring(&self) -> Option<&dyn Monitoring> {
        Some(self)
    }

    fn as_any(&self) -> Option<&dyn std::any::Any> {
        Some(self)
    }

    fn user_management(&self) -> Option<&dyn overterm_database::users::UserManagement> {
        Some(self)
    }

    fn connect(&self) -> Answer<'_, ()> {
        let config = self.config.clone();
        let state = self.state.clone();
        self.spawn(async move { open(&config, &mut *state.lock().await).await })
    }

    fn close(&self) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        let state = self.state.clone();
        let running = self.runtime.spawn(async move {
            if let Some(mut connection) = state.lock().await.connection.take() {
                let _ = connection.socket.shutdown().await;
            }
        });
        Box::pin(async move {
            let _ = running.await;
        })
    }

    fn execute<'a>(&'a self, command: &'a str, limit: usize) -> Answer<'a, QueryResult> {
        let config = self.config.clone();
        let state = self.state.clone();
        let line = command.to_string();
        self.spawn(async move {
            let started = Instant::now();
            let mut state = state.lock().await;
            open(&config, &mut state).await?;
            let words = redis::words(&line).map_err(|error| {
                DatabaseError::failed(format!("Couldn't read the command: {error}"))
            })?;
            let first = words
                .first()
                .map(|it| it.to_uppercase())
                .ok_or_else(|| DatabaseError::failed("No command."))?;
            if ["SUBSCRIBE", "PSUBSCRIBE", "SSUBSCRIBE", "MONITOR"].contains(&first.as_str()) {
                let instead = if first == "MONITOR" {
                    ""
                } else {
                    " Pub/Sub, beside Keys, listens on channels."
                };
                return Err(DatabaseError::failed(format!(
                    "{first} doesn't return — it listens.{instead}"
                )));
            }
            let current = state.current;
            select(&mut state, current).await?;
            let mut result = if first == "VIEW" {
                if words.len() != 2 {
                    return Err(DatabaseError::failed("VIEW takes one key: VIEW user:1"));
                }
                view(&mut state, &words[1], limit).await?
            } else {
                let connection = state.connection.as_mut().ok_or(DatabaseError::NotConnected)?;
                let reply = match connection.send_all(std::slice::from_ref(&words)).await {
                    Ok(mut replies) => replies.remove(0),
                    Err(error) => {
                        state.connection = None;
                        return Err(error);
                    }
                };
                if first == "SELECT" && matches!(reply, Value::Simple(_)) {
                    state.current = database(words.get(1).map_or("0", String::as_str));
                    state.selected = state.current;
                }
                redis::result(&words, &reply, limit)?
            };
            result.duration = started.elapsed();
            Ok(result)
        })
    }

    /// The databases that have keys — and the one connected to, keys or not.
    fn schemas(&self) -> Answer<'_, Vec<String>> {
        let current = self.current();
        let info = self.command(words(&["INFO", "keyspace"]), None);
        Box::pin(async move {
            let mut databases = BTreeSet::from([current.await?]);
            if let Value::Bulk(Some(data)) = info.await? {
                for (db, keys) in redis::keyspace(&redis::bytes_text(&data)) {
                    if keys > 0 {
                        databases.insert(db);
                    }
                }
            }
            Ok(databases.into_iter().map(|it| format!("db{it}")).collect())
        })
    }

    /// A database's keys, by SCAN — at most `KEY_LIMIT`, sorted.
    fn tables<'a>(&'a self, schema: &'a str) -> Answer<'a, Vec<CatalogTable>> {
        Box::pin(async move {
            let db = database(schema);
            let mut keys = Vec::new();
            let mut cursor = "0".to_string();
            loop {
                let (found, next) = self.scan(db, &cursor, "*", 500, None).await?;
                keys.extend(found);
                cursor = next;
                if cursor == "0" || keys.len() >= KEY_LIMIT {
                    break;
                }
            }
            keys.truncate(KEY_LIMIT);
            keys.sort();
            Ok(keys
                .into_iter()
                .map(|name| CatalogTable {
                    schema: schema.to_string(),
                    name,
                    is_view: false,
                    detail: None,
                })
                .collect())
        })
    }

    fn columns<'a>(&'a self, _schema: &'a str) -> Answer<'a, Vec<CatalogColumn>> {
        Box::pin(async { Ok(Vec::new()) })
    }
}

impl RedisDriver {
    fn user(&self) -> &str {
        if self.config.user.is_empty() { "default" } else { &self.config.user }
    }
}

/// A reply refused for want of a permission (ACL) or a command (an old server).
fn refused(reply: &Value, what: &str, fix: String) -> Option<MonitorGap> {
    let Value::Error(message) = reply else { return None };
    if message.starts_with("NOPERM") {
        return Some(MonitorGap {
            reason: format!("This user may not run {what}: {message}"),
            fix: Some(fix),
        });
    }
    Some(MonitorGap { reason: format!("Redis refused {what}: {message}"), fix: None })
}

/// Redis's Server page (Swift's `RedisDriver` monitoring): INFO, CLIENT
/// LIST, SLOWLOG GET. A client is killed by its id, never this connection's
/// own, never on a read-only connection.
impl Monitoring for RedisDriver {
    fn parts(&self) -> Vec<MonitorPart> {
        vec![MonitorPart::Overview, MonitorPart::Activity, MonitorPart::SlowQueries]
    }

    fn overview(&self) -> Answer<'_, ServerOverview> {
        Box::pin(async move {
            let replies = self
                .pipeline(vec![words(&["INFO"]), words(&["CONFIG", "GET", "maxclients"])], None)
                .await?;
            let Value::Bulk(Some(data)) = &replies[0] else {
                return Err(DatabaseError::failed(
                    replies[0].text().unwrap_or_else(|| "Redis didn't answer INFO.".into()),
                ));
            };
            let max_clients = match &replies[1] {
                Value::Array(Some(pair)) if pair.len() == 2 => {
                    pair[1].text().and_then(|it| it.parse::<i64>().ok())
                }
                _ => None,
            };
            let info = monitor::Info::parse(&String::from_utf8_lossy(data));
            Ok(monitor::overview(&info, max_clients))
        })
    }

    fn activity(&self) -> Answer<'_, Monitored<Vec<Session>>> {
        Box::pin(async move {
            let replies = self
                .pipeline(vec![words(&["CLIENT", "ID"]), words(&["CLIENT", "LIST"])], None)
                .await?;
            let fix = format!("ACL SETUSER {} +client|list", self.user());
            if let Some(gap) = refused(&replies[1], "CLIENT LIST", fix) {
                return Ok(Monitored::Unavailable(gap));
            }
            let Value::Bulk(Some(data)) = &replies[1] else {
                return Ok(Monitored::Value(Vec::new()));
            };
            let own = match &replies[0] {
                Value::Integer(id) => Some(id.to_string()),
                _ => None,
            };
            let clients = monitor::clients(&String::from_utf8_lossy(data));
            Ok(Monitored::Value(monitor::activity(&clients, own.as_deref())))
        })
    }

    fn slow_queries(&self) -> Answer<'_, Monitored<Vec<SlowQuery>>> {
        Box::pin(async move {
            let reply = self.command(words(&["SLOWLOG", "GET", "128"]), None).await?;
            let fix = format!("ACL SETUSER {} +slowlog", self.user());
            if let Some(gap) = refused(&reply, "SLOWLOG GET", fix) {
                return Ok(Monitored::Unavailable(gap));
            }
            Ok(Monitored::Value(monitor::slow_queries(&monitor::slow_entries(&reply))))
        })
    }

    fn stop_session<'a>(&'a self, session: &'a str, _terminate: bool) -> Answer<'a, ()> {
        Box::pin(async move {
            if self.config.read_only {
                return Err(DatabaseError::ReadOnly("CLIENT KILL".into()));
            }
            if session.parse::<i64>().is_err() {
                return Err(DatabaseError::failed(format!("{session} isn't a client's id.")));
            }
            if let Value::Integer(own) = self.command(words(&["CLIENT", "ID"]), None).await?
                && own.to_string() == session
            {
                return Err(DatabaseError::failed("That is this connection's own client."));
            }
            match self.command(words(&["CLIENT", "KILL", "ID", session]), None).await? {
                Value::Error(message) => Err(DatabaseError::failed(message)),
                Value::Integer(0) => Err(DatabaseError::failed(format!(
                    "No client {session} — it has gone already."
                ))),
                _ => Ok(()),
            }
        })
    }

    fn session_stops(&self, session: &Session) -> Option<Vec<SessionStop>> {
        Some(monitor::session_stops(session))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_database_by_its_name() {
        assert_eq!(database("3"), 3);
        assert_eq!(database("db3"), 3);
        assert_eq!(database("DB12"), 12);
        assert_eq!(database(""), 0);
        assert_eq!(database(" 4 "), 4);
        assert_eq!(database("x"), 0);
    }

    #[test]
    fn seconds_as_a_person_reads_them() {
        assert_eq!(duration(45), "45 s");
        assert_eq!(duration(720), "12 min");
        assert_eq!(duration(3 * 3600 + 20 * 60), "3 h 20 min");
        assert_eq!(duration(3 * 3600 + 30), "3 h");
        assert_eq!(duration(2 * 86400 + 4 * 3600), "2 d 4 h");
        assert_eq!(ttl_text(&Value::Integer(-1)), "no expiry");
        assert_eq!(ttl_text(&Value::Integer(90)), "expires in 1 min");
        assert_eq!(ttl_text(&Value::Simple("x".into())), "");
    }

    #[test]
    fn each_types_read() {
        assert_eq!(read_command("list", "k", 100), Some(words(&["LRANGE", "k", "0", "99"])));
        assert_eq!(read_command("list", "k", 0), Some(words(&["LRANGE", "k", "0", "0"])));
        assert_eq!(read_command("set", "k", 10), Some(words(&["SSCAN", "k", "0", "COUNT", "10"])));
        assert_eq!(
            read_command("stream", "k", 5),
            Some(words(&["XRANGE", "k", "-", "+", "COUNT", "5"]))
        );
        assert_eq!(read_command("vectorset", "k", 5), None);
    }
}
