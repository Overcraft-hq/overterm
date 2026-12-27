//! MySQL's client/server protocol, as much of it as a console needs: the
//! v10 handshake, TLS by an SSL request, the sign-ins mysql_native_password
//! and caching_sha2_password (fast, then full: the password in clear over
//! TLS, RSA-encrypted on a plain socket), an auth switch, COM_QUERY with its
//! rows in text, OK and ERR, and COM_QUIT. MariaDB speaks the same.

use std::time::Duration;

use overterm_database::connection::SslMode;
use sha1::Sha1;
use sha2::{Digest, Sha256};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use zeroize::Zeroizing;

use crate::{MySqlConfig, rsa};

/// What the server said when it refused.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ServerError {
    pub code: u16,
    pub state: String,
    pub message: String,
}

#[derive(Debug)]
pub enum Failure {
    Server(ServerError),
    /// The connection, in words.
    Io(String),
}

pub(crate) trait Socket: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Socket for T {}

pub mod capability {
    pub const LONG_PASSWORD: u32 = 0x1;
    pub const CONNECT_WITH_DB: u32 = 0x8;
    pub const PROTOCOL_41: u32 = 0x200;
    pub const SSL: u32 = 0x800;
    pub const TRANSACTIONS: u32 = 0x2000;
    pub const SECURE_CONNECTION: u32 = 0x8000;
    pub const MULTI_RESULTS: u32 = 0x2_0000;
    pub const PLUGIN_AUTH: u32 = 0x8_0000;
    pub const PLUGIN_AUTH_LENENC_DATA: u32 = 0x20_0000;
    pub const DEPRECATE_EOF: u32 = 0x100_0000;
}

const IN_TRANSACTION: u16 = 0x0001;
const MORE_RESULTS: u16 = 0x0008;
/// A packet's longest payload: one this long goes on in the next.
const LONGEST: usize = 0xFF_FFFF;
const TIMEOUT: Duration = Duration::from_secs(30);

/// utf8mb4_0900_ai_ci, MySQL 8's own (Swift's MySQLNIO sends it too).
const UTF8MB4_0900: u8 = 255;
/// utf8mb4_general_ci, which MariaDB and MySQL before 8 know.
const UTF8MB4_GENERAL: u8 = 45;

fn io(error: impl std::fmt::Display) -> Failure {
    Failure::Io(error.to_string())
}

fn malformed() -> Failure {
    Failure::Io("The server sent something this client couldn't read.".into())
}

/// Reads a payload's fields in order.
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Reader<'a> {
        Reader { bytes, at: 0 }
    }

    pub fn is_empty(&self) -> bool {
        self.at >= self.bytes.len()
    }

    pub fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let taken = self.bytes.get(self.at..end)?;
        self.at = end;
        Some(taken)
    }

    pub fn rest(&mut self) -> &'a [u8] {
        let rest = self.bytes.get(self.at..).unwrap_or_default();
        self.at = self.bytes.len();
        rest
    }

    pub fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|it| it[0])
    }

    pub fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|it| u16::from_le_bytes([it[0], it[1]]))
    }

    pub fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|it| u32::from_le_bytes([it[0], it[1], it[2], it[3]]))
    }

    /// A length-encoded integer; `None` for NULL (0xFB) or a short read.
    pub fn lenenc(&mut self) -> Option<u64> {
        match self.u8()? {
            small @ 0..=0xFA => Some(u64::from(small)),
            0xFC => self.u16().map(u64::from),
            0xFD => self.take(3).map(|it| u64::from_le_bytes([it[0], it[1], it[2], 0, 0, 0, 0, 0])),
            0xFE => self.take(8).map(|it| u64::from_le_bytes(it.try_into().unwrap_or_default())),
            _ => None,
        }
    }

    /// A length-encoded string; `Some(None)` for NULL.
    pub fn lenenc_bytes(&mut self) -> Option<Option<&'a [u8]>> {
        if self.bytes.get(self.at) == Some(&0xFB) {
            self.at += 1;
            return Some(None);
        }
        let length = usize::try_from(self.lenenc()?).ok()?;
        self.take(length).map(Some)
    }

    /// A NUL-terminated string, or the rest when there is no NUL.
    pub fn nul(&mut self) -> &'a [u8] {
        let rest = self.bytes.get(self.at..).unwrap_or_default();
        match rest.iter().position(|it| *it == 0) {
            Some(end) => {
                self.at += end + 1;
                &rest[..end]
            }
            None => self.rest(),
        }
    }
}

pub fn put_lenenc(out: &mut Vec<u8>, value: u64) {
    match value {
        0..=0xFA => out.push(value as u8),
        0xFB..=0xFFFF => {
            out.push(0xFC);
            out.extend_from_slice(&(value as u16).to_le_bytes());
        }
        0x1_0000..=0xFF_FFFF => {
            out.push(0xFD);
            out.extend_from_slice(&(value as u32).to_le_bytes()[..3]);
        }
        _ => {
            out.push(0xFE);
            out.extend_from_slice(&value.to_le_bytes());
        }
    }
}

/// One payload, joined from as many packets as it took; `sequence` becomes
/// the next one's.
pub async fn read_packet<S: AsyncRead + Unpin + ?Sized>(
    socket: &mut S,
    sequence: &mut u8,
) -> std::io::Result<Vec<u8>> {
    let mut payload = Vec::new();
    loop {
        let mut header = [0u8; 4];
        socket.read_exact(&mut header).await?;
        let length =
            usize::from(header[0]) | usize::from(header[1]) << 8 | usize::from(header[2]) << 16;
        *sequence = header[3].wrapping_add(1);
        let start = payload.len();
        payload.resize(start + length, 0);
        socket.read_exact(&mut payload[start..]).await?;
        if length < LONGEST {
            return Ok(payload);
        }
    }
}

/// `payload` as packets — one more, empty, when it fills the last exactly.
pub async fn write_packet<S: AsyncWrite + Unpin + ?Sized>(
    socket: &mut S,
    sequence: &mut u8,
    payload: &[u8],
) -> std::io::Result<()> {
    let mut out = Zeroizing::new(Vec::with_capacity(payload.len() + 4));
    let mut rest = payload;
    loop {
        let length = rest.len().min(LONGEST);
        out.extend_from_slice(&(length as u32).to_le_bytes()[..3]);
        out.push(*sequence);
        *sequence = sequence.wrapping_add(1);
        out.extend_from_slice(&rest[..length]);
        rest = &rest[length..];
        if length < LONGEST {
            break;
        }
    }
    socket.write_all(&out).await?;
    socket.flush().await
}

/// An ERR packet (0xFF first).
pub fn server_error(payload: &[u8]) -> ServerError {
    let mut reader = Reader::new(payload);
    let _ = reader.u8();
    let code = reader.u16().unwrap_or_default();
    let mut state = String::new();
    if reader.bytes.get(reader.at) == Some(&b'#') {
        let _ = reader.u8();
        state = String::from_utf8_lossy(reader.take(5).unwrap_or_default()).into_owned();
    }
    let message = String::from_utf8_lossy(reader.rest()).into_owned();
    ServerError { code, state, message }
}

/// What the server's greeting says.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Handshake {
    pub version: String,
    pub thread: u32,
    pub capabilities: u32,
    /// The auth plugin data: 20 bytes from a server of this century.
    pub seed: Vec<u8>,
    pub plugin: String,
}

impl Handshake {
    pub fn is_mariadb(&self) -> bool {
        self.version.contains("MariaDB")
    }
}

pub fn handshake(payload: &[u8]) -> Result<Handshake, Failure> {
    if payload.first() == Some(&0xFF) {
        return Err(Failure::Server(server_error(payload)));
    }
    let mut reader = Reader::new(payload);
    if reader.u8() != Some(10) {
        return Err(Failure::Io(
            "The server speaks a MySQL protocol older than 4.1, which this client doesn't.".into(),
        ));
    }
    let version = String::from_utf8_lossy(reader.nul()).into_owned();
    let thread = reader.u32().ok_or_else(malformed)?;
    let mut seed = reader.take(8).ok_or_else(malformed)?.to_vec();
    let _filler = reader.u8();
    let mut capabilities = u32::from(reader.u16().ok_or_else(malformed)?);
    let mut plugin = String::new();
    if !reader.is_empty() {
        let _charset = reader.u8();
        let _status = reader.u16();
        capabilities |= u32::from(reader.u16().unwrap_or_default()) << 16;
        let data_length = usize::from(reader.u8().unwrap_or_default());
        let _reserved = reader.take(10);
        if capabilities & capability::SECURE_CONNECTION != 0 {
            let second = data_length.saturating_sub(8).max(13);
            let more = reader.take(second).unwrap_or_else(|| reader.rest());
            seed.extend_from_slice(more);
            if seed.last() == Some(&0) {
                seed.pop();
            }
        }
        if capabilities & capability::PLUGIN_AUTH != 0 {
            plugin = String::from_utf8_lossy(reader.nul()).into_owned();
        }
    }
    if capabilities & capability::PROTOCOL_41 == 0 {
        return Err(Failure::Io(
            "The server speaks a MySQL protocol older than 4.1, which this client doesn't.".into(),
        ));
    }
    Ok(Handshake { version, thread, capabilities, seed, plugin })
}

/// What a plugin's first answer is for `password` and the server's `seed`.
pub fn scramble(plugin: &str, password: &[u8], seed: &[u8]) -> Result<Vec<u8>, Failure> {
    if password.is_empty() {
        return Ok(Vec::new());
    }
    let xor = |left: &[u8], right: &[u8]| -> Vec<u8> {
        left.iter().zip(right).map(|(a, b)| a ^ b).collect()
    };
    match plugin {
        // SHA1(password) XOR SHA1(seed + SHA1(SHA1(password))).
        "mysql_native_password" | "" => {
            let seed = &seed[..seed.len().min(20)];
            let once = Sha1::digest(password);
            let twice = Sha1::digest(once);
            let mut salted = Sha1::new();
            salted.update(seed);
            salted.update(twice);
            Ok(xor(&once, &salted.finalize()))
        }
        // SHA256(password) XOR SHA256(SHA256(SHA256(password)) + seed).
        "caching_sha2_password" => {
            let once = Sha256::digest(password);
            let twice = Sha256::digest(once);
            let mut salted = Sha256::new();
            salted.update(twice);
            salted.update(seed);
            Ok(xor(&once, &salted.finalize()))
        }
        other => Err(Failure::Io(unsupported(other))),
    }
}

/// A plugin this client doesn't speak, said with what to do (Swift's words).
pub fn unsupported(name: &str) -> String {
    let plugin = name.strip_prefix("client_").unwrap_or(name);
    format!(
        "The server signs this user in with {plugin}, which Overterm can't — it speaks mysql_native_password and caching_sha2_password. On MariaDB: ALTER USER … IDENTIFIED VIA mysql_native_password USING PASSWORD('…')."
    )
}

/// A column as the result set describes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub kind: u8,
    pub flags: u16,
}

pub fn column(payload: &[u8]) -> Option<Column> {
    let mut reader = Reader::new(payload);
    for _ in 0..4 {
        reader.lenenc_bytes()?; // catalog, schema, table, org_table
    }
    let name = String::from_utf8_lossy(reader.lenenc_bytes()?.unwrap_or_default()).into_owned();
    reader.lenenc_bytes()?; // org_name
    reader.lenenc()?; // the fixed fields' length, 0x0c
    let _charset = reader.u16()?;
    let _length = reader.u32()?;
    let kind = reader.u8()?;
    let flags = reader.u16()?;
    Some(Column { name, kind, flags })
}

/// A column type's name as Swift's MySQLNIO says it.
pub fn type_name(kind: u8) -> String {
    let name = match kind {
        0x00 => "MYSQL_TYPE_DECIMAL",
        0x01 => "MYSQL_TYPE_TINY",
        0x02 => "MYSQL_TYPE_SHORT",
        0x03 => "MYSQL_TYPE_LONG",
        0x04 => "MYSQL_TYPE_FLOAT",
        0x05 => "MYSQL_TYPE_DOUBLE",
        0x06 => "MYSQL_TYPE_NULL",
        0x07 => "MYSQL_TYPE_TIMESTAMP",
        0x08 => "MYSQL_TYPE_LONGLONG",
        0x09 => "MYSQL_TYPE_INT24",
        0x0a => "MYSQL_TYPE_DATE",
        0x0b => "MYSQL_TYPE_TIME",
        0x0c => "MYSQL_TYPE_DATETIME",
        0x0d => "MYSQL_TYPE_YEAR",
        0x0e => "MYSQL_TYPE_NEWDATE",
        0x0f => "MYSQL_TYPE_VARCHAR",
        0x10 => "MYSQL_TYPE_BIT",
        0x11 => "MYSQL_TYPE_TIMESTAMP2",
        0x12 => "MYSQL_TYPE_DATETIME2",
        0x13 => "MYSQL_TYPE_TIME2",
        0xf5 => "MYSQL_TYPE_JSON",
        0xf6 => "MYSQL_TYPE_NEWDECIMAL",
        0xf7 => "MYSQL_TYPE_ENUM",
        0xf8 => "MYSQL_TYPE_SET",
        0xf9 => "MYSQL_TYPE_TINY_BLOB",
        0xfa => "MYSQL_TYPE_MEDIUM_BLOB",
        0xfb => "MYSQL_TYPE_LONG_BLOB",
        0xfc => "MYSQL_TYPE_BLOB",
        0xfd => "MYSQL_TYPE_VAR_STRING",
        0xfe => "MYSQL_TYPE_STRING",
        0xff => "MYSQL_TYPE_GEOMETRY",
        other => return format!("MYSQL_TYPE_UNKNOWN ({other})"),
    };
    name.to_string()
}

/// What a statement answered.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub columns: Vec<Column>,
    pub rows: Vec<Vec<Option<String>>>,
    pub truncated: bool,
    /// An OK's affected rows, when it answered with no rows.
    pub affected: Option<u64>,
}

/// An OK packet's (or a deprecated EOF's) affected rows and status.
fn ok(payload: &[u8]) -> (u64, u16) {
    let mut reader = Reader::new(payload);
    let _ = reader.u8();
    let affected = reader.lenenc().unwrap_or_default();
    let _insert_id = reader.lenenc();
    (affected, reader.u16().unwrap_or_default())
}

/// An end of rows: an EOF, or with DEPRECATE_EOF an OK whose header is 0xFE.
fn is_end(payload: &[u8]) -> bool {
    payload.first() == Some(&0xFE) && payload.len() < LONGEST
}

/// One open, signed-in connection.
pub struct Connection {
    socket: BufReader<Box<dyn Socket>>,
    sequence: u8,
    capabilities: u32,
    pub handshake: Handshake,
    status: u16,
    broken: bool,
}

impl Connection {
    pub async fn open(config: &MySqlConfig) -> Result<Connection, Failure> {
        tokio::time::timeout(TIMEOUT, Self::opening(config)).await.map_err(|_| {
            Failure::Io(format!("{}:{} didn't answer in time.", config.host.trim(), config.port))
        })?
    }

    async fn opening(config: &MySqlConfig) -> Result<Connection, Failure> {
        let host = if config.host.trim().is_empty() { "127.0.0.1" } else { config.host.trim() };
        let place = format!("{host}:{}", config.port);
        let mut tcp = TcpStream::connect((host, config.port))
            .await
            .map_err(|error| Failure::Io(format!("Couldn't reach MySQL at {place}: {error}")))?;
        let _ = tcp.set_nodelay(true);
        let mut sequence = 0u8;
        let greeting = read_packet(&mut tcp, &mut sequence).await.map_err(io)?;
        let handshake = handshake(&greeting)?;
        let mut capabilities = capability::LONG_PASSWORD
            | capability::PROTOCOL_41
            | capability::SECURE_CONNECTION
            | capability::TRANSACTIONS
            | capability::MULTI_RESULTS
            | capability::PLUGIN_AUTH
            | capability::PLUGIN_AUTH_LENENC_DATA
            | capability::DEPRECATE_EOF;
        if !config.database.is_empty() {
            capabilities |= capability::CONNECT_WITH_DB;
        }
        capabilities &= handshake.capabilities;
        let charset = if handshake.is_mariadb()
            || handshake.version.split('.').next().and_then(|it| it.parse::<u32>().ok()) < Some(8)
        {
            UTF8MB4_GENERAL
        } else {
            UTF8MB4_0900
        };
        let tls = crate::tls(config.ssl_mode, &config.ca_file).map_err(Failure::Io)?;
        let socket: Box<dyn Socket> = match tls {
            Some(tls) if handshake.capabilities & capability::SSL != 0 => {
                capabilities |= capability::SSL;
                let mut request = Vec::with_capacity(32);
                request.extend_from_slice(&capabilities.to_le_bytes());
                request.extend_from_slice(&0u32.to_le_bytes());
                request.push(charset);
                request.extend_from_slice(&[0; 23]);
                write_packet(&mut tcp, &mut sequence, &request).await.map_err(io)?;
                let name = config.server_name.clone().unwrap_or_else(|| host.to_string());
                Box::new(
                    overterm_database_tls::connect(tcp, tls, &name).await.map_err(Failure::Io)?,
                )
            }
            Some(_) if config.ssl_mode != SslMode::Prefer => {
                return Err(Failure::Io(
                    "The server doesn't speak TLS: turn TLS off for it, or set it to Prefer."
                        .into(),
                ));
            }
            _ => Box::new(tcp),
        };
        let mut connection = Connection {
            socket: BufReader::new(socket),
            sequence,
            capabilities,
            handshake,
            status: 0,
            broken: false,
        };
        connection.sign_in(config, charset).await?;
        Ok(connection)
    }

    fn is_tls(&self) -> bool {
        self.capabilities & capability::SSL != 0
    }

    async fn send(&mut self, payload: &[u8]) -> Result<(), Failure> {
        let sent = write_packet(&mut self.socket, &mut self.sequence, payload).await;
        sent.map_err(|error| {
            self.broken = true;
            io(error)
        })
    }

    async fn next(&mut self) -> Result<Vec<u8>, Failure> {
        read_packet(&mut self.socket, &mut self.sequence).await.map_err(|error| {
            self.broken = true;
            if error.kind() == std::io::ErrorKind::UnexpectedEof {
                Failure::Io("The server closed the connection.".into())
            } else {
                io(error)
            }
        })
    }

    async fn sign_in(&mut self, config: &MySqlConfig, charset: u8) -> Result<(), Failure> {
        let password = Zeroizing::new(
            config.password.as_ref().map(|it| it.as_bytes().to_vec()).unwrap_or_default(),
        );
        let mut plugin = self.handshake.plugin.clone();
        let mut seed = self.handshake.seed.clone();
        let first = Zeroizing::new(scramble(&plugin, &password, &seed)?);
        let mut response = Zeroizing::new(Vec::with_capacity(128));
        response.extend_from_slice(&self.capabilities.to_le_bytes());
        response.extend_from_slice(&0u32.to_le_bytes());
        response.push(charset);
        response.extend_from_slice(&[0; 23]);
        response.extend_from_slice(config.user.as_bytes());
        response.push(0);
        if self.capabilities & capability::PLUGIN_AUTH_LENENC_DATA != 0 {
            put_lenenc(&mut response, first.len() as u64);
        } else {
            response.push(first.len() as u8);
        }
        response.extend_from_slice(&first);
        if self.capabilities & capability::CONNECT_WITH_DB != 0 {
            response.extend_from_slice(config.database.as_bytes());
            response.push(0);
        }
        if self.capabilities & capability::PLUGIN_AUTH != 0 {
            response.extend_from_slice(plugin.as_bytes());
            response.push(0);
        }
        self.send(&response).await?;
        let mut awaiting_key = false;
        loop {
            let packet = self.next().await?;
            match packet.first() {
                Some(0x00) => return Ok(()),
                Some(0xFF) => return Err(Failure::Server(server_error(&packet))),
                Some(0xFE) => {
                    // An auth switch: another plugin, another seed.
                    let mut reader = Reader::new(&packet[1..]);
                    plugin = String::from_utf8_lossy(reader.nul()).into_owned();
                    seed = reader.rest().to_vec();
                    if seed.last() == Some(&0) {
                        seed.pop();
                    }
                    awaiting_key = false;
                    let answer = Zeroizing::new(scramble(&plugin, &password, &seed)?);
                    self.send(&answer).await?;
                }
                Some(0x01) if plugin == "caching_sha2_password" => {
                    if awaiting_key {
                        let encrypted = rsa::scrambled_password(&packet[1..], &password, &seed)
                            .map_err(Failure::Io)?;
                        awaiting_key = false;
                        self.send(&encrypted).await?;
                        continue;
                    }
                    match packet.get(1) {
                        // fast_auth_success: an OK follows.
                        Some(0x03) => {}
                        // perform_full_authentication.
                        Some(0x04) if self.is_tls() => {
                            let mut clear = Zeroizing::new(password.to_vec());
                            clear.push(0);
                            self.send(&clear).await?;
                        }
                        Some(0x04) => {
                            awaiting_key = true;
                            self.send(&[0x02]).await?;
                        }
                        _ => return Err(malformed()),
                    }
                }
                _ => return Err(malformed()),
            }
        }
    }

    pub fn in_transaction(&self) -> bool {
        self.status & IN_TRANSACTION != 0
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// One statement as COM_QUERY; at most `limit` rows kept. Results after
    /// the first (a procedure's) are read and let go.
    pub async fn query(&mut self, sql: &str, limit: usize) -> Result<Outcome, Failure> {
        self.sequence = 0;
        let mut command = Vec::with_capacity(sql.len() + 1);
        command.push(0x03);
        command.extend_from_slice(sql.as_bytes());
        self.send(&command).await?;
        let mut first: Option<Outcome> = None;
        loop {
            let (outcome, more) = self.result(limit).await?;
            if first.is_none() {
                first = Some(outcome);
            } else if let Some(kept) = first.as_mut()
                && kept.columns.is_empty()
                && !outcome.columns.is_empty()
            {
                *kept = outcome;
            }
            if !more {
                return Ok(first.unwrap_or_default());
            }
        }
    }

    /// One result: an OK, an ERR, or a result set; and whether another follows.
    async fn result(&mut self, limit: usize) -> Result<(Outcome, bool), Failure> {
        let head = self.next().await?;
        match head.first() {
            Some(0x00) => {
                let (affected, status) = ok(&head);
                self.status = status;
                let outcome = Outcome { affected: Some(affected), ..Outcome::default() };
                return Ok((outcome, status & MORE_RESULTS != 0));
            }
            Some(0xFF) => return Err(Failure::Server(server_error(&head))),
            Some(0xFB) => {
                // LOAD DATA LOCAL: no file is sent — an empty packet ends it.
                self.send(&[]).await?;
                let answer = self.next().await?;
                if answer.first() == Some(&0xFF) {
                    return Err(Failure::Server(server_error(&answer)));
                }
                return Err(Failure::Io(
                    "LOAD DATA LOCAL isn't sent from here: this client reads no file for the server."
                        .into(),
                ));
            }
            _ => {}
        }
        let count = Reader::new(&head).lenenc().ok_or_else(malformed)?;
        let mut outcome = Outcome::default();
        for _ in 0..count {
            let packet = self.next().await?;
            outcome.columns.push(column(&packet).ok_or_else(malformed)?);
        }
        if self.capabilities & capability::DEPRECATE_EOF == 0 {
            let eof = self.next().await?;
            if !is_end(&eof) {
                self.broken = true;
                return Err(malformed());
            }
        }
        loop {
            let packet = self.next().await?;
            if packet.first() == Some(&0xFF) {
                return Err(Failure::Server(server_error(&packet)));
            }
            if is_end(&packet) {
                let status = if self.capabilities & capability::DEPRECATE_EOF != 0 {
                    ok(&packet).1
                } else {
                    let mut reader = Reader::new(&packet[1..]);
                    let _warnings = reader.u16();
                    reader.u16().unwrap_or_default()
                };
                self.status = status;
                return Ok((outcome, status & MORE_RESULTS != 0));
            }
            if outcome.rows.len() >= limit {
                outcome.truncated = true;
                continue;
            }
            let mut reader = Reader::new(&packet);
            let mut row = Vec::with_capacity(outcome.columns.len());
            for _ in 0..outcome.columns.len() {
                let value = reader.lenenc_bytes().ok_or_else(|| {
                    self.broken = true;
                    malformed()
                })?;
                row.push(value.map(|it| String::from_utf8_lossy(it).into_owned()));
            }
            outcome.rows.push(row);
        }
    }

    /// COM_QUIT, and the socket's end.
    pub async fn close(&mut self) {
        self.sequence = 0;
        let _ = write_packet(&mut self.socket, &mut self.sequence, &[0x01]).await;
        let _ = self.socket.get_mut().shutdown().await;
        self.broken = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_go_and_come_back() {
        for value in [0u64, 250, 251, 0xFFFF, 0x1_0000, 0xFF_FFFF, 0x100_0000, u64::MAX] {
            let mut out = Vec::new();
            put_lenenc(&mut out, value);
            assert_eq!(Reader::new(&out).lenenc(), Some(value), "{value}");
        }
        assert_eq!(Reader::new(&[0xFB]).lenenc_bytes(), Some(None));
        assert_eq!(Reader::new(&[0x02, b'h', b'i']).lenenc_bytes(), Some(Some(&b"hi"[..])));
        assert_eq!(Reader::new(&[0x05, b'h']).lenenc_bytes(), None);
    }

    #[test]
    fn native_password_is_the_documented_scramble() {
        // An empty password answers nothing.
        assert!(
            scramble("mysql_native_password", b"", b"12345678901234567890").unwrap().is_empty()
        );
        let seed = b"abcdefghijklmnopqrst";
        let made = scramble("mysql_native_password", b"secret", seed).unwrap();
        // Undoing it with SHA1(SHA1(password)) gives back SHA1(password).
        let once = Sha1::digest(b"secret");
        let mut salted = Sha1::new();
        salted.update(seed);
        salted.update(Sha1::digest(once));
        let undone: Vec<u8> = made.iter().zip(salted.finalize()).map(|(a, b)| a ^ b).collect();
        assert_eq!(undone, once.to_vec());
        assert_eq!(scramble("caching_sha2_password", b"secret", seed).unwrap().len(), 32);
    }

    #[test]
    fn another_plugin_is_said_with_what_to_do() {
        let Err(Failure::Io(said)) = scramble("client_ed25519", b"x", b"") else {
            panic!("refused")
        };
        assert!(
            said.starts_with("The server signs this user in with ed25519, which Overterm can't")
        );
    }

    #[test]
    fn a_greeting_is_read() {
        let mut greeting = vec![10];
        greeting.extend_from_slice(b"8.4.3\0");
        greeting.extend_from_slice(&7u32.to_le_bytes());
        greeting.extend_from_slice(b"abcdefgh\0");
        let capabilities: u32 = capability::PROTOCOL_41
            | capability::SECURE_CONNECTION
            | capability::PLUGIN_AUTH
            | capability::SSL;
        greeting.extend_from_slice(&(capabilities as u16).to_le_bytes());
        greeting.push(255);
        greeting.extend_from_slice(&2u16.to_le_bytes());
        greeting.extend_from_slice(&((capabilities >> 16) as u16).to_le_bytes());
        greeting.push(21);
        greeting.extend_from_slice(&[0; 10]);
        greeting.extend_from_slice(b"ijklmnopqrst\0");
        greeting.extend_from_slice(b"caching_sha2_password\0");
        let read = handshake(&greeting).unwrap();
        assert_eq!(read.version, "8.4.3");
        assert_eq!(read.thread, 7);
        assert_eq!(read.seed, b"abcdefghijklmnopqrst");
        assert_eq!(read.plugin, "caching_sha2_password");
        assert_eq!(read.capabilities, capabilities);
        assert!(!read.is_mariadb());
    }

    #[test]
    fn an_error_packet_is_read() {
        let mut packet = vec![0xFF];
        packet.extend_from_slice(&1045u16.to_le_bytes());
        packet.extend_from_slice(b"#28000Access denied");
        let error = server_error(&packet);
        assert_eq!(
            error,
            ServerError { code: 1045, state: "28000".into(), message: "Access denied".into() }
        );
        assert_eq!(type_name(3), "MYSQL_TYPE_LONG");
        assert_eq!(type_name(0x42), "MYSQL_TYPE_UNKNOWN (66)");
    }
}
