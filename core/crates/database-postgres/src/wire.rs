//! PostgreSQL's protocol, as much of it as a console needs: the start, the
//! password exchanges (cleartext, MD5, SCRAM-SHA-256), simple queries with
//! their rows in text, errors with their fields, and the end.

use std::time::Duration;

use bytes::BytesMut;
use fallible_iterator::FallibleIterator;
use overterm_database::connection::SslMode;
use overterm_database::result::QueryResult;
use postgres_protocol::authentication::md5_hash;
use postgres_protocol::authentication::sasl::{ChannelBinding, SCRAM_SHA_256, ScramSha256};
use postgres_protocol::message::backend::Message;
use postgres_protocol::message::frontend;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::net::TcpStream;

use crate::{PostgresConfig, tls};

/// What the server said when it refused, by its fields.
#[derive(Clone, Debug, Default)]
pub struct ServerError {
    pub message: String,
    pub detail: Option<String>,
    pub hint: Option<String>,
    /// Characters from 1 into the statement.
    pub position: Option<String>,
}

#[derive(Debug)]
pub enum Failure {
    Server(ServerError),
    /// The connection, in words.
    Io(String),
}

trait Socket: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Socket for T {}

pub struct Connection {
    socket: Box<dyn Socket>,
    buffer: BytesMut,
    /// The last ready-for-query's: `I` idle, `T` in a transaction, `E` in a failed one.
    status: u8,
    broken: bool,
}

const TIMEOUT: Duration = Duration::from_secs(30);

fn io(error: impl std::fmt::Display) -> Failure {
    Failure::Io(error.to_string())
}

fn server_error(fields: &mut postgres_protocol::message::backend::ErrorFields<'_>) -> ServerError {
    let mut error = ServerError::default();
    while let Ok(Some(field)) = fields.next() {
        let value = String::from_utf8_lossy(field.value_bytes()).into_owned();
        match field.type_() {
            b'M' => error.message = value,
            b'D' => error.detail = Some(value),
            b'H' => error.hint = Some(value),
            b'P' => error.position = Some(value),
            _ => {}
        }
    }
    error
}

impl Connection {
    pub async fn open(config: &PostgresConfig) -> Result<Connection, Failure> {
        let place = format!("{}:{}", config.host.trim(), config.port);
        let tcp =
            tokio::time::timeout(TIMEOUT, TcpStream::connect((config.host.trim(), config.port)))
                .await
                .map_err(|_| Failure::Io(format!("{place} didn't answer in time.")))?
                .map_err(|error| {
                    Failure::Io(format!("Couldn't reach PostgreSQL at {place}: {error}"))
                })?;
        let _ = tcp.set_nodelay(true);
        let socket = Self::secured(tcp, config).await?;
        let mut connection = Connection {
            socket,
            buffer: BytesMut::with_capacity(8192),
            status: b'I',
            broken: false,
        };
        connection.start(config).await?;
        Ok(connection)
    }

    /// The socket, TLS as the mode says.
    async fn secured(
        mut tcp: TcpStream,
        config: &PostgresConfig,
    ) -> Result<Box<dyn Socket>, Failure> {
        let Some(tls) = tls::config(config.ssl_mode, &config.ca_file).map_err(Failure::Io)? else {
            return Ok(Box::new(tcp));
        };
        let mut request = BytesMut::new();
        frontend::ssl_request(&mut request);
        tcp.write_all(&request).await.map_err(io)?;
        let mut answer = [0u8; 1];
        tcp.read_exact(&mut answer).await.map_err(io)?;
        if answer[0] != b'S' {
            if config.ssl_mode == SslMode::Prefer {
                return Ok(Box::new(tcp));
            }
            return Err(Failure::Io(
                "The server doesn't speak TLS: turn TLS off for it, or set it to Prefer.".into(),
            ));
        }
        let name = config.server_name.clone().unwrap_or_else(|| config.host.trim().to_string());
        let secured = overterm_database_tls::connect(tcp, tls, &name).await.map_err(Failure::Io)?;
        Ok(Box::new(secured))
    }

    async fn send(&mut self, message: &BytesMut) -> Result<(), Failure> {
        let sent = self.socket.write_all(message).await.map_err(io);
        let sent = match sent {
            Ok(()) => self.socket.flush().await.map_err(io),
            failed => failed,
        };
        if sent.is_err() {
            self.broken = true;
        }
        sent
    }

    async fn next(&mut self) -> Result<Message, Failure> {
        loop {
            match Message::parse(&mut self.buffer) {
                Ok(Some(message)) => return Ok(message),
                Ok(None) => {}
                Err(error) => {
                    self.broken = true;
                    return Err(io(error));
                }
            }
            let read = self.socket.read_buf(&mut self.buffer).await;
            match read {
                Ok(0) => {
                    self.broken = true;
                    return Err(Failure::Io("The server closed the connection.".into()));
                }
                Ok(_) => {}
                Err(error) => {
                    self.broken = true;
                    return Err(io(error));
                }
            }
        }
    }

    async fn start(&mut self, config: &PostgresConfig) -> Result<(), Failure> {
        let mut parameters = vec![("user", config.user.as_str()), ("client_encoding", "UTF8")];
        if !config.database.is_empty() {
            parameters.push(("database", config.database.as_str()));
        }
        let mut message = BytesMut::new();
        frontend::startup_message(parameters, &mut message).map_err(io)?;
        self.send(&message).await?;
        let password =
            config.password.as_ref().map(|it| it.as_bytes().to_vec()).unwrap_or_default();
        let password = zeroize::Zeroizing::new(password);
        let mut scram: Option<ScramSha256> = None;
        loop {
            let mut reply = BytesMut::new();
            match self.next().await? {
                Message::AuthenticationOk => {}
                Message::AuthenticationCleartextPassword => {
                    frontend::password_message(&password, &mut reply).map_err(io)?;
                    self.send(&reply).await?;
                }
                Message::AuthenticationMd5Password(body) => {
                    let hashed = md5_hash(config.user.as_bytes(), &password, body.salt());
                    frontend::password_message(hashed.as_bytes(), &mut reply).map_err(io)?;
                    self.send(&reply).await?;
                }
                Message::AuthenticationSasl(body) => {
                    let mut mechanisms = body.mechanisms();
                    let mut offered = false;
                    while let Ok(Some(mechanism)) = mechanisms.next() {
                        offered |= mechanism == SCRAM_SHA_256;
                    }
                    if !offered {
                        return Err(Failure::Io(
                            "The server asks for a way of signing in this client doesn't speak."
                                .into(),
                        ));
                    }
                    let exchange = ScramSha256::new(&password, ChannelBinding::unsupported());
                    frontend::sasl_initial_response(SCRAM_SHA_256, exchange.message(), &mut reply)
                        .map_err(io)?;
                    self.send(&reply).await?;
                    scram = Some(exchange);
                }
                Message::AuthenticationSaslContinue(body) => {
                    let exchange = scram.as_mut().ok_or_else(|| {
                        Failure::Io("The server's sign-in went out of order.".into())
                    })?;
                    exchange.update(body.data()).map_err(io)?;
                    frontend::sasl_response(exchange.message(), &mut reply).map_err(io)?;
                    self.send(&reply).await?;
                }
                Message::AuthenticationSaslFinal(body) => {
                    let exchange = scram.as_mut().ok_or_else(|| {
                        Failure::Io("The server's sign-in went out of order.".into())
                    })?;
                    exchange.finish(body.data()).map_err(io)?;
                }
                Message::AuthenticationKerberosV5
                | Message::AuthenticationScmCredential
                | Message::AuthenticationGss
                | Message::AuthenticationSspi
                | Message::AuthenticationGssContinue(_) => {
                    return Err(Failure::Io(
                        "The server asks for Kerberos or GSS, which this client doesn't speak."
                            .into(),
                    ));
                }
                Message::ErrorResponse(body) => {
                    return Err(Failure::Server(server_error(&mut body.fields())));
                }
                Message::ReadyForQuery(body) => {
                    self.status = body.status();
                    return Ok(());
                }
                _ => {}
            }
        }
    }

    /// One simple query: every statement in it run, the first rows' columns
    /// with their types, at most `limit` rows kept.
    pub async fn simple_query(&mut self, sql: &str, limit: usize) -> Result<QueryResult, Failure> {
        self.counted_query(sql, limit).await.map(|it| it.0)
    }

    /// One simple query, and the rows its last statement changed, as its
    /// command tag says (`UPDATE 1`, `INSERT 0 1`); 0 for a tag with no count.
    pub async fn command(&mut self, sql: &str) -> Result<u64, Failure> {
        self.counted_query(sql, 0).await.map(|it| it.1)
    }

    async fn counted_query(
        &mut self,
        sql: &str,
        limit: usize,
    ) -> Result<(QueryResult, u64), Failure> {
        let mut changed = 0;
        let mut message = BytesMut::new();
        frontend::query(sql, &mut message).map_err(io)?;
        self.send(&message).await?;
        let mut result = QueryResult::default();
        let mut described: Vec<(String, u32)> = Vec::new();
        let mut refused: Option<ServerError> = None;
        loop {
            match self.next().await? {
                Message::RowDescription(body) => {
                    described.clear();
                    let mut fields = body.fields();
                    while let Ok(Some(field)) = fields.next() {
                        described.push((field.name().to_string(), field.type_oid()));
                    }
                }
                Message::DataRow(body) => {
                    if result.columns.is_empty() {
                        result.columns = described.iter().map(|it| it.0.clone()).collect();
                        result.types = described.iter().map(|it| type_name(it.1)).collect();
                    }
                    if result.rows.len() >= limit {
                        result.truncated = true;
                        continue;
                    }
                    let buffer = body.buffer();
                    let mut ranges = body.ranges();
                    let mut row = Vec::with_capacity(described.len());
                    while let Ok(Some(range)) = ranges.next() {
                        row.push(range.map(|it| String::from_utf8_lossy(&buffer[it]).into_owned()));
                    }
                    result.rows.push(row);
                }
                Message::CommandComplete(body) => {
                    changed = body
                        .tag()
                        .ok()
                        .and_then(|tag| tag.rsplit(' ').next()?.parse().ok())
                        .unwrap_or(0);
                }
                Message::ErrorResponse(body) => {
                    if refused.is_none() {
                        refused = Some(server_error(&mut body.fields()));
                    }
                }
                Message::CopyInResponse(_) => {
                    let mut fail = BytesMut::new();
                    frontend::copy_fail("COPY FROM STDIN can't be fed from a console.", &mut fail)
                        .map_err(io)?;
                    self.send(&fail).await?;
                }
                Message::ReadyForQuery(body) => {
                    self.status = body.status();
                    break;
                }
                _ => {}
            }
        }
        match refused {
            Some(error) => Err(Failure::Server(error)),
            None => Ok((result, changed)),
        }
    }

    pub fn in_transaction(&self) -> bool {
        self.status != b'I'
    }

    pub fn is_broken(&self) -> bool {
        self.broken
    }

    /// Says goodbye, and closes.
    pub async fn close(&mut self) {
        let mut message = BytesMut::new();
        frontend::terminate(&mut message);
        let _ = self.send(&message).await;
        let _ = self.socket.shutdown().await;
    }
}

/// A type as the Swift app names it: PostgresNIO's `knownSQLName`, else its oid.
pub fn type_name(oid: u32) -> String {
    let known = match oid {
        0 => "NULL",
        16 => "BOOLEAN",
        17 => "BYTEA",
        18 => "CHAR",
        19 => "NAME",
        20 => "BIGINT",
        21 => "SMALLINT",
        22 => "INT2VECTOR",
        23 => "INTEGER",
        24 => "REGPROC",
        25 => "TEXT",
        26 => "OID",
        27 => "TID",
        28 => "XID",
        29 => "CID",
        30 => "OIDVECTOR",
        32 => "PG_DDL_COMMAND",
        114 => "JSON",
        142 => "XML",
        143 => "XML[]",
        199 => "JSON[]",
        269 => "TABLE_AM_HANDLER",
        271 => "XID8[]",
        325 => "INDEX_AM_HANDLER",
        600 => "POINT",
        601 => "LSEG",
        602 => "PATH",
        603 => "BOX",
        604 => "POLYGON",
        628 => "LINE",
        629 => "LINE[]",
        650 => "CIDR",
        651 => "CIDR[]",
        700 => "REAL",
        701 => "DOUBLE PRECISION",
        718 => "CIRCLE",
        719 => "CIRCLE[]",
        774 => "MACADDR8",
        775 => "MACADDR8[]",
        790 => "MONEY",
        791 => "MONEY[]",
        829 => "MACADDR",
        869 => "INET",
        1000 => "BOOLEAN[]",
        1001 => "BYTEA[]",
        1002 => "CHAR[]",
        1003 => "NAME[]",
        1005 => "SMALLINT[]",
        1006 => "INT2VECTOR[]",
        1007 => "INTEGER[]",
        1008 => "REGPROC[]",
        1009 => "TEXT[]",
        1010 => "TID[]",
        1011 => "XID[]",
        1012 => "CID[]",
        1013 => "OIDVECTOR[]",
        1014 => "CHARACTER[]",
        1015 => "VARCHAR[]",
        1016 => "BIGINT[]",
        1017 => "POINT[]",
        1018 => "LSEG[]",
        1019 => "PATH[]",
        1020 => "BOX[]",
        1021 => "REAL[]",
        1022 => "DOUBLE PRECISION[]",
        1027 => "POLYGON[]",
        1033 => "ACLITEM",
        1034 => "ACLITEM[]",
        1040 => "MACADDR[]",
        1041 => "INET[]",
        1042 => "CHARACTER",
        1043 => "VARCHAR",
        1082 => "DATE",
        1083 => "TIME",
        1114 => "TIMESTAMP",
        1115 => "TIMESTAMP[]",
        1182 => "DATE[]",
        1183 => "TIME[]",
        1184 => "TIMESTAMPTZ",
        1185 => "TIMESTAMPTZ[]",
        1186 => "INTERVAL",
        1187 => "INTERVAL[]",
        1231 => "NUMERIC[]",
        1263 => "CSTRING[]",
        1266 => "TIMETZ",
        1270 => "TIMETZ[]",
        1560 => "BIT",
        1561 => "BIT[]",
        1562 => "VARBIT",
        1563 => "VARBIT[]",
        1700 => "NUMERIC",
        1790 => "REFCURSOR",
        2201 => "REFCURSOR[]",
        2202 => "REGPROCEDURE",
        2203 => "REGOPER",
        2204 => "REGOPERATOR",
        2205 => "REGCLASS",
        2206 => "REGTYPE",
        2207 => "REGPROCEDURE[]",
        2208 => "REGOPER[]",
        2209 => "REGOPERATOR[]",
        2210 => "REGCLASS[]",
        2211 => "REGTYPE[]",
        2249 => "RECORD",
        2275 => "CSTRING",
        2276 => "ANY",
        2277 => "ANYARRAY",
        2278 => "VOID",
        2279 => "TRIGGER",
        2280 => "LANGUAGE_HANDLER",
        2281 => "INTERNAL",
        2283 => "ANYELEMENT",
        2287 => "RECORD[]",
        2776 => "ANYNONARRAY",
        2950 => "UUID",
        2951 => "UUID[]",
        3115 => "FDW_HANDLER",
        3220 => "PG_LSN",
        3221 => "PG_LSN[]",
        3310 => "TSM_HANDLER",
        3500 => "ANYENUM",
        3614 => "TSVECTOR",
        3615 => "TSQUERY",
        3642 => "GTSVECTOR",
        3643 => "TSVECTOR[]",
        3644 => "GTSVECTOR[]",
        3645 => "TSQUERY[]",
        3734 => "REGCONFIG",
        3735 => "REGCONFIG[]",
        3769 => "REGDICTIONARY",
        3770 => "REGDICTIONARY[]",
        3802 => "JSONB",
        3807 => "JSONB[]",
        3831 => "ANYRANGE",
        3838 => "EVENT_TRIGGER",
        3904 => "INT4RANGE",
        3905 => "INT4RANGE[]",
        3906 => "NUMRANGE",
        3907 => "NUMRANGE[]",
        3908 => "TSRANGE",
        3909 => "TSRANGE[]",
        3910 => "TSTZRANGE",
        3911 => "TSTZRANGE[]",
        3912 => "DATERANGE",
        3913 => "DATERANGE[]",
        3926 => "INT8RANGE",
        3927 => "INT8RANGE[]",
        4072 => "JSONPATH",
        4073 => "JSONPATH[]",
        4089 => "REGNAMESPACE",
        4090 => "REGNAMESPACE[]",
        4096 => "REGROLE",
        4097 => "REGROLE[]",
        4191 => "REGCOLLATION",
        4192 => "REGCOLLATION[]",
        4451 => "INT4MULTIRANGE",
        4532 => "NUMMULTIRANGE",
        4533 => "TSMULTIRANGE",
        4534 => "TSTZMULTIRANGE",
        4535 => "DATEMULTIRANGE",
        4536 => "INT8MULTIRANGE",
        4537 => "ANYMULTIRANGE",
        4538 => "ANYCOMPATIBLEMULTIRANGE",
        5069 => "XID8",
        5077 => "ANYCOMPATIBLE",
        5078 => "ANYCOMPATIBLEARRAY",
        5079 => "ANYCOMPATIBLENONARRAY",
        5080 => "ANYCOMPATIBLERANG",
        6150 => "INT4MULTIRANGE[]",
        6151 => "NUMMULTIRANGE[]",
        6152 => "TSMULTIRANGE[]",
        6153 => "TSTZMULTIRANGE[]",
        6155 => "DATEMULTIRANGE[]",
        6157 => "INT8MULTIRANGE[]",
        _ => return oid.to_string(),
    };
    known.to_string()
}
