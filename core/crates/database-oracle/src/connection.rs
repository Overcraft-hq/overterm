//! One signed-in session on a socket: the connect, the sign-in, then calls
//! — each a request and the response read to its end, the server's break
//! answered with a reset.

use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context as TaskContext, Poll};
use std::time::Duration;

use overterm_database_tls::{ClientConfig, TlsStream};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt, ReadBuf};
use tokio::net::TcpStream;
use zeroize::Zeroizing;

use crate::auth::{self, Challenge};
use crate::packet::{self, Packet};
use crate::request::{Caps, Execute, Kind, Requests, SignIn, Target};
use crate::response::{self, Column, Context, Message, Reading, ServerError, Value};
use crate::types;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(15);
/// ORA-01403, a query's end.
pub const NO_DATA_FOUND: u32 = 1403;
/// A CLOB's start, in characters, as Swift reads it.
const LOB_START: u64 = 200;
/// How many CLOBs a result reads the start of (Swift's 50).
const LOBS_READ: usize = 50;

/// Why a call failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// An ORA- error.
    Server(ServerError),
    /// The listener refused: its `(ERR=…)` number, and its text.
    Refused(Option<u32>, String),
    /// The host's name can't be looked up.
    NoHost,
    /// The socket, TLS, or bytes that weren't Oracle's.
    Io(String),
}

impl Failure {
    fn io(error: std::io::Error) -> Failure {
        if error.kind() == std::io::ErrorKind::UnexpectedEof {
            Failure::Io("The server closed the connection.".into())
        } else {
            Failure::Io(error.to_string())
        }
    }
}

/// The socket: plain TCP, or TLS over it (TCPS from the first byte; the
/// listener may ask for the handshake again).
enum Stream {
    Plain(TcpStream),
    Tls(Box<TlsStream<TcpStream>>),
}

impl AsyncRead for Stream {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(it) => Pin::new(it).poll_read(cx, buf),
            Stream::Tls(it) => Pin::new(it.as_mut()).poll_read(cx, buf),
        }
    }
}

impl AsyncWrite for Stream {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        match self.get_mut() {
            Stream::Plain(it) => Pin::new(it).poll_write(cx, buf),
            Stream::Tls(it) => Pin::new(it.as_mut()).poll_write(cx, buf),
        }
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(it) => Pin::new(it).poll_flush(cx),
            Stream::Tls(it) => Pin::new(it.as_mut()).poll_flush(cx),
        }
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        match self.get_mut() {
            Stream::Plain(it) => Pin::new(it).poll_shutdown(cx),
            Stream::Tls(it) => Pin::new(it.as_mut()).poll_shutdown(cx),
        }
    }
}

/// What a session opens with.
pub struct Settings {
    pub target: Target,
    pub user: String,
    pub password: Zeroizing<String>,
    /// TLS's config and the name it checks, for TCPS.
    pub tls: Option<(Arc<ClientConfig>, String)>,
    pub time_zone: String,
}

/// A statement's rows and what the server said of it.
#[derive(Debug, Default, Clone)]
pub struct Outcome {
    pub columns: Vec<Column>,
    /// Each cell as text; `None` is NULL.
    pub rows: Vec<Vec<Option<String>>>,
    pub truncated: bool,
    /// The rows a write changed.
    pub row_count: u64,
}

pub struct Connection {
    stream: Stream,
    requests: Requests,
    reading: Reading,
    broken: bool,
    /// AUTH_SESSION_ID: this session's SID.
    pub session_id: Option<String>,
    /// AUTH_VERSION_NO, as the server said it.
    pub server_version: Option<String>,
    /// The session's time zone, minutes east of UTC, as sign-in set it:
    /// what TIMESTAMP WITH LOCAL TIME ZONE is shown in.
    zone_minutes: i64,
}

impl Connection {
    pub async fn open(settings: &Settings) -> Result<Connection, Failure> {
        let place = format!("{}:{}", settings.target.host, settings.target.port);
        tokio::time::timeout(CONNECT_TIMEOUT, Self::opening(settings))
            .await
            .map_err(|_| Failure::Io(format!("Oracle at {place} didn't answer in time.")))?
    }

    async fn opening(settings: &Settings) -> Result<Connection, Failure> {
        let target = &settings.target;
        // By the step that failed: the system's words are in the person's language.
        let found = tokio::net::lookup_host((target.host.as_str(), target.port)).await;
        let addresses: Vec<_> = found.map_err(|_| Failure::NoHost)?.collect();
        let tcp = TcpStream::connect(&*addresses).await.map_err(|error| match error.kind() {
            std::io::ErrorKind::ConnectionRefused => Failure::Io(format!(
                "Nothing answers at {}:{} — is Oracle's listener running, and on that port?",
                target.host, target.port
            )),
            _ => Failure::Io(format!(
                "Couldn't reach Oracle at {}:{}: {error}",
                target.host, target.port
            )),
        })?;
        let _ = tcp.set_nodelay(true);
        let mut stream = match &settings.tls {
            Some((config, name)) => Stream::Tls(Box::new(
                overterm_database_tls::connect(tcp, config.clone(), name)
                    .await
                    .map_err(Failure::Io)?,
            )),
            None => Stream::Plain(tcp),
        };
        let connect = request_connect(target);
        let accept = loop {
            packet::write_all(&mut stream, &connect).await.map_err(Failure::io)?;
            let answer = packet::read(&mut stream, false).await.map_err(Failure::io)?;
            match answer.kind {
                packet::ACCEPT => break answer,
                packet::RESEND => {
                    if answer.flags & packet::FLAG_TLS_RENEG != 0
                        && let Some((config, name)) = &settings.tls
                    {
                        stream = match stream {
                            Stream::Tls(tls) => {
                                let (tcp, _) = tls.into_inner();
                                Stream::Tls(Box::new(
                                    overterm_database_tls::connect(tcp, config.clone(), name)
                                        .await
                                        .map_err(Failure::Io)?,
                                ))
                            }
                            plain => plain,
                        };
                    }
                }
                packet::REFUSE => {
                    let text = response::listener_text(&answer.payload, true);
                    return Err(Failure::Refused(response::listener_error(&text), text));
                }
                packet::REDIRECT => {
                    let text = response::listener_text(&answer.payload, false);
                    return Err(Failure::Io(format!(
                        "Oracle's listener redirects elsewhere, which this client doesn't follow yet: {}",
                        text.trim_end_matches('\0')
                    )));
                }
                _ => {
                    return Err(Failure::Io(
                        "The listener answered with something that isn't Oracle's.".into(),
                    ));
                }
            }
        };
        let accepted = response::accept(&accept.payload)
            .map_err(|_| Failure::Io("The listener's ACCEPT was cut short.".into()))?;
        if accepted.version < crate::request::VERSION_MIN_ACCEPTED {
            return Err(Failure::Io(
                "This Oracle is older than this client speaks (12.1 and later).".into(),
            ));
        }
        let mut caps = Caps::default();
        caps.adjust_for_protocol(accepted.version, accepted.options, accepted.flags);
        if accepted.sdu >= 512 {
            caps.sdu = accepted.sdu;
        }
        let mut connection = Connection {
            stream,
            requests: Requests::new(caps.clone()),
            reading: Reading::new(Context { caps, ..Context::default() }),
            broken: false,
            session_id: None,
            server_version: None,
            zone_minutes: types::zone_minutes(&settings.time_zone),
        };
        connection.sign_in(settings).await?;
        Ok(connection)
    }

    async fn sign_in(&mut self, settings: &Settings) -> Result<(), Failure> {
        let who = SignIn {
            user: &settings.user,
            program: &settings.target.program,
            machine: &settings.target.machine,
            os_user: &settings.target.os_user,
            pid: std::process::id(),
            time_zone: settings.time_zone.clone(),
        };
        let first = if self.requests.caps.fast_auth {
            let message = self.requests.fast_auth(&who);
            self.call(&message).await?
        } else {
            let message = self.requests.protocol();
            self.call(&message).await?;
            let message = self.requests.data_types();
            self.call(&message).await?;
            let message = self.requests.auth_phase_one(&who);
            self.call(&message).await?
        };
        let parameters = parameters_of(first)?;
        let challenge = challenge(&parameters);
        let answer = auth::answer(settings.password.as_bytes(), &challenge).map_err(|refused| {
            Failure::Io(match refused {
                auth::Refused::Verifier(kind) => format!(
                    "This account's password verifier (0x{kind:x}) is older than 11g: Oracle sends no 11g or 12c verifier for it."
                ),
                auth::Refused::Missing(what) => format!("The server's sign-in answer had no {what}."),
            })
        })?;
        let message = Zeroizing::new(self.requests.auth_phase_two(&who, &answer));
        let second = parameters_of(self.call(&message).await?)?;
        let proved = second
            .iter()
            .find(|(key, _)| key == "AUTH_SVR_RESPONSE")
            .is_some_and(|(_, value)| auth::server_proved(&answer.combo_key, value));
        if !proved {
            self.broken = true;
            return Err(Failure::Io(
                "The server's answer didn't prove it knows the password: not signed in.".into(),
            ));
        }
        for (key, value) in second {
            match key.as_str() {
                "AUTH_SESSION_ID" => self.session_id = Some(value),
                "AUTH_VERSION_NO" => self.server_version = Some(value),
                _ => {}
            }
        }
        Ok(())
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// One request, and its response's messages.
    async fn call(&mut self, messages: &[u8]) -> Result<Vec<Message>, Failure> {
        let large = self.requests.caps.large_sdu();
        let packets = packet::data_packets(0, messages, self.requests.caps.sdu as usize, large);
        if let Err(error) = packet::write_all(&mut self.stream, &packets).await {
            self.broken = true;
            return Err(Failure::io(error));
        }
        let answer = self.response().await;
        if matches!(answer, Err(Failure::Io(_))) {
            self.broken = true;
        }
        answer
    }

    async fn next_packet(&mut self) -> Result<Packet, Failure> {
        let large = self.requests.caps.large_sdu();
        packet::read(&mut self.stream, large).await.map_err(Failure::io)
    }

    /// The server's break: a reset sent, then everything up to the server's
    /// reset let go, and the markers after it. `reset_seen`: the marker that
    /// started it was the server's reset already — its break came out of
    /// band (TCP urgent data), as a real 23ai sends it when another session
    /// cancels this one while it is idle — so nothing is let go but markers.
    async fn reset(&mut self, reset_seen: bool) -> Result<Packet, Failure> {
        let large = self.requests.caps.large_sdu();
        let marker = packet::frame(packet::MARKER, 0, &crate::request::reset_marker(), large);
        packet::write_all(&mut self.stream, &[marker]).await.map_err(Failure::io)?;
        if !reset_seen {
            while !is_reset(&self.next_packet().await?) {}
        }
        loop {
            let packet = self.next_packet().await?;
            if packet.kind != packet::MARKER {
                return Ok(packet);
            }
        }
    }

    /// A response read to its end: its messages, each row made whole.
    async fn response(&mut self) -> Result<Vec<Message>, Failure> {
        self.reading.context.caps = self.requests.caps.clone();
        self.reading.start();
        let mut pending: Option<Packet> = None;
        loop {
            let packet = match pending.take() {
                Some(packet) => packet,
                None => self.next_packet().await?,
            };
            match packet.kind {
                packet::DATA => {}
                packet::MARKER => {
                    pending = Some(self.reset(is_reset(&packet)).await?);
                    self.reading.start();
                    continue;
                }
                packet::CONTROL => continue,
                _ => return Err(Failure::Io("The server sent a packet out of turn.".into())),
            }
            if packet.data_flags() & packet::DATA_EOF != 0 && packet.payload.len() <= 2 {
                return Err(Failure::Io("The server closed the session.".into()));
            }
            let ended =
                self.reading.feed(packet.payload.get(2..).unwrap_or_default()).map_err(|what| {
                    Failure::Io(format!("The server's answer couldn't be read: {what}."))
                })?;
            if ended {
                self.requests.caps = self.reading.context.caps.clone();
                return Ok(self.reading.take());
            }
        }
    }
}

/// A marker packet saying reset.
fn is_reset(packet: &Packet) -> bool {
    packet.kind == packet::MARKER && packet.payload.get(2) == Some(&packet::MARKER_RESET)
}

impl Connection {
    /// One statement: parsed and run, its rows fetched up to `limit` (one
    /// more says it was cut), a CLOB's start read after. `inline_lobs`
    /// defines LOBs as LONG, their whole value in the row (for what the
    /// driver asks for itself, never a person's query).
    pub async fn query(
        &mut self,
        sql: &str,
        kind: Kind,
        limit: usize,
        auto_commit: bool,
        inline_lobs: bool,
    ) -> Result<Outcome, Failure> {
        let wanted = limit.saturating_add(1);
        let prefetch = wanted.clamp(1, 1000) as u32;
        self.reading.context.in_statement = true;
        self.reading.context.columns.clear();
        self.reading.context.bit_vector = None;
        let answer = self.querying(sql, kind, wanted, prefetch, auto_commit, inline_lobs).await;
        self.reading.context.in_statement = false;
        let (columns, rows, last) = answer?;
        let mut outcome = Outcome {
            truncated: rows.len() > limit,
            row_count: last.row_count,
            ..Outcome::default()
        };
        let mut rows = rows;
        rows.truncate(limit);
        // A CLOB's start, read after the rows: the first 50.
        let mut read = 0;
        let mut texts: Vec<Vec<Option<String>>> = Vec::with_capacity(rows.len());
        for row in &rows {
            let mut cells = Vec::with_capacity(row.len());
            for (column, value) in columns.iter().zip(row) {
                let mut text = types::text_in_zone(column, value, self.zone_minutes);
                if let Value::Lob { size, locator } = value
                    && column.ora_type == types::CLOB
                    && read < LOBS_READ
                {
                    read += 1;
                    if let Ok(Some(bytes)) = self.lob_start(locator).await {
                        text = Some(types::lob_start(column, &bytes, *size));
                    }
                }
                cells.push(text);
            }
            texts.push(cells);
        }
        outcome.columns = columns;
        outcome.rows = texts;
        Ok(outcome)
    }

    async fn querying(
        &mut self,
        sql: &str,
        kind: Kind,
        wanted: usize,
        prefetch: u32,
        auto_commit: bool,
        inline_lobs: bool,
    ) -> Result<(Vec<Column>, Vec<Vec<Value>>, ServerError), Failure> {
        let call = Execute { cursor: 0, sql, kind, prefetch, auto_commit, define: None };
        let message = self.requests.execute(&call);
        let mut rows = Vec::new();
        let mut last = self.statement_step(&message, kind == Kind::Query, &mut rows).await?;
        // What describes columns is a query, whatever its first word (a
        // parenthesised SELECT has none).
        let query = kind == Kind::Query || !self.reading.context.columns.is_empty();
        let cursor = last.cursor;
        let needs_define = self.reading.context.columns.iter().any(|it| {
            matches!(it.ora_type, types::CLOB | types::BLOB | types::JSON | types::VECTOR)
        });
        if needs_define && rows.is_empty() && last.number == 0 && cursor != 0 {
            let mut columns = self.reading.context.columns.clone();
            if inline_lobs {
                for column in &mut columns {
                    match column.ora_type {
                        types::CLOB => column.ora_type = types::LONG,
                        types::BLOB => column.ora_type = types::LONG_RAW,
                        _ => continue,
                    }
                    column.buffer_size = 0x7fff_ffff;
                }
            }
            let kind = if query { Kind::Query } else { kind };
            let define =
                Execute { cursor, sql, kind, prefetch, auto_commit: false, define: Some(&columns) };
            let message = self.requests.execute(&define);
            self.reading.context.columns = columns.clone();
            last = self.statement_step(&message, query, &mut rows).await?;
        }
        let columns = self.reading.context.columns.clone();
        while query && !columns.is_empty() && last.number == 0 && rows.len() < wanted && cursor != 0
        {
            let message = self.requests.fetch(cursor, prefetch);
            last = self.statement_step(&message, query, &mut rows).await?;
        }
        if cursor != 0 {
            self.requests.cursors_to_close.push(cursor);
        }
        Ok((columns, rows, last))
    }

    /// One call of a statement: its rows added, its end said.
    async fn statement_step(
        &mut self,
        message: &[u8],
        query: bool,
        rows: &mut Vec<Vec<Value>>,
    ) -> Result<ServerError, Failure> {
        let mut last = ServerError::default();
        for message in self.call(message).await? {
            match message {
                Message::Row(cells) => rows.push(cells.into_iter().flatten().collect()),
                Message::Error(error) => last = error,
                _ => {}
            }
        }
        let ended = last.number == 0 || (query && last.number == NO_DATA_FOUND);
        if !ended {
            if last.cursor != 0 {
                self.requests.cursors_to_close.push(last.cursor);
            }
            return Err(Failure::Server(last));
        }
        Ok(last)
    }

    /// A LOB's first characters (bytes for a BLOB).
    async fn lob_start(&mut self, locator: &[u8]) -> Result<Option<Vec<u8>>, Failure> {
        let message = self.requests.lob_read(locator, 1, LOB_START);
        self.reading.context.lob_locator = Some(locator.len());
        let answer = self.call(&message).await;
        self.reading.context.lob_locator = None;
        let mut data = None;
        for message in answer? {
            match message {
                Message::LobData(bytes) => data = Some(bytes),
                Message::Error(error) if error.number != 0 => return Err(Failure::Server(error)),
                _ => {}
            }
        }
        Ok(data)
    }

    pub async fn commit(&mut self) -> Result<(), Failure> {
        let message = self.requests.commit();
        self.simple(&message).await
    }

    pub async fn rollback(&mut self) -> Result<(), Failure> {
        let message = self.requests.rollback();
        self.simple(&message).await
    }

    async fn simple(&mut self, message: &[u8]) -> Result<(), Failure> {
        for message in self.call(message).await? {
            if let Message::Error(error) = message
                && error.number != 0
            {
                return Err(Failure::Server(error));
            }
        }
        Ok(())
    }

    /// Logoff, then the close packet; the socket shut.
    pub async fn close(&mut self) {
        if !self.broken {
            let message = self.requests.logoff();
            let _ = tokio::time::timeout(Duration::from_secs(5), self.call(&message)).await;
            let large = self.requests.caps.large_sdu();
            let close = packet::data_packets(packet::DATA_EOF, &[], 64, large);
            let _ = packet::write_all(&mut self.stream, &close).await;
        }
        let _ = self.stream.shutdown().await;
        self.broken = true;
    }
}

fn request_connect(target: &Target) -> Vec<Vec<u8>> {
    crate::request::connect_packets(&crate::request::connect_data(target))
}

/// A sign-in answer's pairs, or its ORA- error.
fn parameters_of(messages: Vec<Message>) -> Result<Vec<(String, String)>, Failure> {
    let mut found = None;
    for message in messages {
        match message {
            Message::Error(error) if error.number != 0 => return Err(Failure::Server(error)),
            Message::Parameters(pairs) => found = Some(pairs),
            _ => {}
        }
    }
    let pairs = found
        .ok_or_else(|| Failure::Io("The server's sign-in answer had no parameters.".into()))?;
    let mut out: Vec<(String, String)> = Vec::with_capacity(pairs.len());
    let mut flags = std::collections::HashMap::new();
    for (key, (value, flag)) in pairs {
        flags.insert(key.clone(), flag);
        out.push((key, value));
    }
    // The verifier's type rides in AUTH_VFR_DATA's flags.
    if let Some(flag) = flags.get("AUTH_VFR_DATA") {
        out.push(("AUTH_VFR_TYPE".into(), flag.to_string()));
    }
    Ok(out)
}

fn challenge(pairs: &[(String, String)]) -> Challenge {
    let get = |key: &str| pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
    Challenge {
        verifier_type: get("AUTH_VFR_TYPE").and_then(|it| it.parse().ok()).unwrap_or(0),
        verifier_data: get("AUTH_VFR_DATA").unwrap_or_default(),
        session_key: get("AUTH_SESSKEY").unwrap_or_default(),
        csk_salt: get("AUTH_PBKDF2_CSK_SALT"),
        vgen_count: get("AUTH_PBKDF2_VGEN_COUNT").and_then(|it| it.parse().ok()),
        sder_count: get("AUTH_PBKDF2_SDER_COUNT").and_then(|it| it.parse().ok()),
    }
}
