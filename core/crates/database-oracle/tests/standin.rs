//! The driver against a stand-in Oracle listener on 127.0.0.1: the recorded
//! 23ai ACCEPT and protocol answer (tests/recorded, from OracleNIO,
//! Apache-2.0), then a server side of O5LOGON made here — its half of the
//! session key, the client's password read back and checked, its proof —
//! then queries: recorded and made rows, a fetch, a repeated column, a CLOB
//! defined and its start read, the server's break and reset, a refusal, a
//! read-only connection's transaction. No real server, nothing beyond
//! 127.0.0.1.

use std::collections::HashMap;
use std::path::Path;
use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use overterm_database::connection::SslMode;
use overterm_database::driver::Driver;
use overterm_database::editing::EditStatement;
use overterm_database::monitoring::Monitored;
use overterm_database::result::DatabaseError;
use overterm_database::users::UserStatement;
use overterm_database_oracle::auth::{self, Challenge};
use overterm_database_oracle::buf::{Reader, Writer, from_hex, hex_upper};
use overterm_database_oracle::packet;
use overterm_database_oracle::{OracleConfig, OracleDriver};
use tokio::io::{AsyncRead, AsyncWrite, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use zeroize::Zeroizing;

const PASSWORD: &str = "tiger pass";
const VERIFIER_DATA: &str = "6E4F2A1B3C5D7E8F9A0B1C2D3E4F5061";
const CSK_SALT: &str = "A0A1A2A3A4A5A6A7A8A9AAABACADAEAFB0B1B2B3B4B5B6B7B8B9BABBBCBDBEBF";

#[derive(Clone, Copy, PartialEq)]
enum Monitor {
    Dba,
    Before18c,
    Unprivileged,
}

#[derive(Clone, Default)]
struct Behaviour {
    /// The listener refuses with this error number.
    refuse: Option<u32>,
    /// The server's proof is made with the wrong key.
    false_proof: bool,
    /// A listener before 23ai: no fast sign-in, no end-of-request message.
    classic: bool,
    /// TCPS with this certificate; `renegotiate`: a RESEND asking for the
    /// handshake again after the first connect.
    tls: Option<Arc<rustls::ServerConfig>>,
    renegotiate: bool,
    /// The Server page's views: read as a DBA would, or refused as a user
    /// without SELECT_CATALOG_ROLE is; `before_18c`: v$instance has no
    /// version_full.
    monitor: Option<Monitor>,
    /// What the client sent, a line each: function codes and SQL.
    seen: Arc<Mutex<Vec<String>>>,
}

fn recorded(name: &str) -> Vec<u8> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/recorded").join(format!("{name}.hex"));
    let text = std::fs::read_to_string(path).expect("the recording");
    text.lines()
        .filter(|it| !it.starts_with('#'))
        .flat_map(|line| {
            line.split_whitespace()
                .map(|it| u8::from_str_radix(it, 16).expect("hex"))
                .collect::<Vec<_>>()
        })
        .collect()
}

/// The recorded fast sign-in answer up to its parameters: its protocol and
/// data types messages.
fn protocol_and_types() -> Vec<u8> {
    let packet = recorded("fast-auth");
    let messages = &packet[10..];
    let mut caps = overterm_database_oracle::request::Caps::default();
    caps.adjust_for_protocol(319, 1, 0x1200_0000);
    let context = overterm_database_oracle::response::Context { caps, ..Default::default() };
    let mut reader = Reader::new(messages);
    overterm_database_oracle::response::message(&mut reader, &context).expect("protocol");
    overterm_database_oracle::response::message(&mut reader, &context).expect("data types");
    messages[..reader.position()].to_vec()
}

fn data(messages: &[u8]) -> Vec<u8> {
    let mut payload = vec![0x20, 0x00];
    payload.extend_from_slice(messages);
    packet::frame(packet::DATA, 0, &payload, true)
}

fn pairs(w: &mut Writer, pairs: &[(&str, &str, u32)]) {
    w.u8(8);
    w.ub2(pairs.len() as u16);
    for (key, value, flags) in pairs {
        w.ub4(key.len() as u32);
        w.bytes(key.as_bytes());
        w.ub4(value.len() as u32);
        if !value.is_empty() {
            w.bytes(value.as_bytes());
        }
        w.ub4(*flags);
    }
}

/// An error message as a 23ai server writes one (TTC field version 24).
fn error(w: &mut Writer, number: u32, message: &str, cursor: u16, row_count: u64) {
    w.u8(4);
    w.ub4(0);
    w.ub2(0);
    w.ub4(0);
    w.ub2(0);
    w.ub2(0);
    w.ub2(0);
    w.ub2(cursor);
    w.ub2(0);
    w.raw(&[0; 6]);
    w.ub4(0);
    w.ub2(0);
    w.u8(0);
    w.ub4(0);
    w.ub2(0);
    w.ub4(0);
    w.raw(&[0, 0]);
    w.ub2(0);
    w.ub4(0);
    w.ub4(0);
    w.ub2(0);
    w.ub2(0);
    w.ub2(0);
    w.ub4(number);
    w.ub8(row_count);
    w.ub4(0);
    w.ub4(0);
    if number != 0 {
        w.bytes(message.as_bytes());
    }
}

/// A describe of `(name, type, csfrm, buffer size)` columns.
fn describe(w: &mut Writer, columns: &[(&str, u8, u8, u32)]) {
    w.u8(16);
    w.u8(0);
    w.ub4(4000);
    w.ub4(columns.len() as u32);
    w.u8(0);
    for (name, kind, csfrm, size) in columns {
        w.u8(*kind);
        w.u8(0);
        w.u8(0);
        w.u8(0);
        w.ub4(*size);
        w.ub4(0);
        w.ub8(0);
        w.ub4(0);
        w.ub2(0);
        w.ub2(if *csfrm != 0 { 873 } else { 0 });
        w.u8(*csfrm);
        w.ub4(*size);
        w.ub4(0);
        w.u8(1);
        w.u8(0);
        w.ub4(name.len() as u32);
        w.bytes(name.as_bytes());
        w.ub4(0);
        w.ub4(0);
        w.ub2(0);
        w.ub4(0);
        w.ub4(0);
        w.ub4(0);
        w.ub4(0);
        w.ub4(0);
        w.u8(0);
        w.u8(0);
    }
    w.ub4(0);
    for _ in 0..4 {
        w.ub4(0);
    }
    w.ub4(0);
}

fn row_header(w: &mut Writer, bits: Option<&[u8]>) {
    w.u8(6);
    w.u8(0);
    w.ub2(0);
    w.ub4(0);
    w.ub4(0);
    w.ub2(0);
    match bits {
        Some(bits) => {
            w.ub4(bits.len() as u32);
            w.u8(bits.len() as u8);
            w.raw(bits);
        }
        None => w.ub4(0),
    }
    w.ub4(0);
}

/// NUMBER's bytes for a small positive integer.
fn number(value: u8) -> Vec<u8> {
    if value < 100 { vec![0xc1, value + 1] } else { vec![0xc2, value / 100 + 1, value % 100 + 1] }
}

/// What the client's call is: a function code, its SQL when it has some.
fn call_of(messages: &[u8]) -> (u8, String) {
    let mut r = Reader::new(messages);
    let mut kind = r.u8().unwrap_or(0);
    if kind == 17 {
        // A piggyback closing cursors: its code, sequence, token, ids.
        r.skip(2).ok();
        r.ub8().ok();
        r.u8().ok();
        let count = r.ub4().unwrap_or(0);
        for _ in 0..count {
            r.ub4().ok();
        }
        kind = r.u8().unwrap_or(0);
    }
    let code = if kind == 3 { r.u8().unwrap_or(0) } else { kind };
    let text = String::from_utf8_lossy(messages).into_owned();
    let sql = [
        "SELECT",
        "SET TRANSACTION",
        "BEGIN",
        "UPDATE",
        "WITH",
        "ALTER SYSTEM",
        "ALTER SESSION",
        "DELETE",
        "DROP",
    ]
    .iter()
    .find_map(|word| {
        text.find(word)
            .map(|at| text[at..].chars().take_while(|c| !c.is_control() || *c == '\n').collect())
    })
    .unwrap_or_default();
    (code, sql)
}

/// The client's second sign-in phase's pairs.
fn phase_two_pairs(messages: &[u8]) -> HashMap<String, String> {
    let mut r = Reader::new(messages);
    r.skip(3).unwrap(); // message, function, sequence
    r.ub8().unwrap(); // token
    r.u8().unwrap();
    r.ub4().unwrap();
    r.ub4().unwrap();
    r.u8().unwrap();
    let count = r.ub4().unwrap();
    r.skip(2).unwrap();
    r.string().unwrap(); // the user
    let mut out = HashMap::new();
    for _ in 0..count {
        r.ub4().unwrap();
        let key = r.string().unwrap();
        let length = r.ub4().unwrap();
        let value = if length > 0 { r.string().unwrap() } else { String::new() };
        r.ub4().unwrap();
        out.insert(key, value);
    }
    out
}

/// Bytes written and flushed (TLS holds them until then).
async fn send(socket: &mut Box<dyn Io>, bytes: &[u8]) {
    socket.write_all(bytes).await.unwrap();
    socket.flush().await.unwrap();
}

trait Io: AsyncRead + AsyncWrite + Unpin + Send {}
impl<T: AsyncRead + AsyncWrite + Unpin + Send> Io for T {}

async fn serve(socket: TcpStream, behaviour: Behaviour) {
    let stream: Box<dyn Io> = match &behaviour.tls {
        None => Box::new(socket),
        Some(config) => {
            let acceptor = tokio_rustls::TlsAcceptor::from(config.clone());
            let mut tls = acceptor.accept(socket).await.expect("a TLS client");
            if behaviour.renegotiate {
                connect_data(&mut tls).await;
                behaviour.seen.lock().unwrap().push("renegotiated".into());
                tls.write_all(&packet::frame(packet::RESEND, packet::FLAG_TLS_RENEG, &[], false))
                    .await
                    .unwrap();
                tls.flush().await.unwrap();
                let (tcp, _) = tls.into_inner();
                tls = acceptor.accept(tcp).await.expect("the handshake again");
            }
            Box::new(tls)
        }
    };
    serving(stream, behaviour).await;
}

/// A CONNECT's descriptor: in it, or in the data packet after it when too
/// long to ride along.
async fn connect_data<S: AsyncRead + Unpin + ?Sized>(socket: &mut S) -> String {
    let connect = packet::read(socket, false).await.expect("connect");
    assert_eq!(connect.kind, packet::CONNECT);
    let length = usize::from(u16::from_be_bytes([connect.payload[16], connect.payload[17]]));
    if connect.payload.len() >= 66 + length {
        return String::from_utf8_lossy(&connect.payload[66..]).into_owned();
    }
    let data = packet::read(socket, false).await.expect("the descriptor");
    assert_eq!(data.kind, packet::DATA);
    String::from_utf8_lossy(&data.payload[2..]).into_owned()
}

async fn serving(mut socket: Box<dyn Io>, behaviour: Behaviour) {
    let text = connect_data(&mut socket).await;
    behaviour.seen.lock().unwrap().push(text[text.find("(DESCRIPTION").unwrap_or(0)..].to_string());
    if let Some(number) = behaviour.refuse {
        let reason = format!(
            "(DESCRIPTION=(TMP=)(VSNNUM=0)(ERR={number})(ERROR_STACK=(ERROR=(CODE={number})(EMFI=4))))"
        );
        let mut payload = vec![1, 4];
        payload.extend_from_slice(&(reason.len() as u16).to_be_bytes());
        payload.extend_from_slice(reason.as_bytes());
        send(&mut socket, &packet::frame(packet::REFUSE, 0, &payload, false)).await;
        return;
    }
    let end = |w: &mut Writer| {
        if !behaviour.classic {
            w.u8(29);
        }
    };
    if behaviour.classic {
        // 19c's ACCEPT: version 317, no flags.
        let mut accept = Writer::new();
        accept.u16(317);
        accept.u16(1);
        accept.raw(&[0; 20]);
        accept.u32(8192);
        send(&mut socket, &packet::frame(packet::ACCEPT, 0, &accept.out, false)).await;
        let protocol = packet::read(&mut socket, true).await.expect("protocol");
        assert_eq!(protocol.payload[2], 1, "the protocol message");
        let both = protocol_and_types();
        let types_at = {
            let mut caps = overterm_database_oracle::request::Caps::default();
            caps.adjust_for_protocol(317, 1, 0);
            let context =
                overterm_database_oracle::response::Context { caps, ..Default::default() };
            let mut reader = Reader::new(&both);
            overterm_database_oracle::response::message(&mut reader, &context).expect("protocol");
            reader.position()
        };
        send(&mut socket, &data(&both[..types_at])).await;
        let types = packet::read(&mut socket, true).await.expect("data types");
        assert_eq!(types.payload[2], 2, "the data types message");
        send(&mut socket, &data(&both[types_at..])).await;
        let first = packet::read(&mut socket, true).await.expect("phase one");
        assert_eq!(&first.payload[2..4], &[3, 118], "the first sign-in phase");
    } else {
        send(&mut socket, &recorded("accept")).await;
        // The fast sign-in: answered with the recorded protocol, then this
        // server's challenge.
        let first = packet::read(&mut socket, true).await.expect("fast auth");
        assert_eq!(first.payload[2], 34, "a fast sign-in");
    }
    let challenge = Challenge {
        verifier_type: auth::VERIFIER_12C,
        verifier_data: VERIFIER_DATA.into(),
        csk_salt: Some(CSK_SALT.into()),
        vgen_count: Some(4096),
        sder_count: Some(3),
        ..Challenge::default()
    };
    let (hash, _) = auth::password_hash(PASSWORD.as_bytes(), &challenge).unwrap();
    let part_a = [0x42u8; 32];
    let server_key = hex_upper(&auth::encrypt_cbc(&hash, &part_a, false));
    let mut w = Writer::new();
    if !behaviour.classic {
        w.raw(&protocol_and_types());
    }
    pairs(
        &mut w,
        &[
            ("AUTH_SESSKEY", &server_key, 1),
            ("AUTH_VFR_DATA", VERIFIER_DATA, auth::VERIFIER_12C),
            ("AUTH_PBKDF2_CSK_SALT", CSK_SALT, 0),
            ("AUTH_PBKDF2_VGEN_COUNT", "4096", 0),
            ("AUTH_PBKDF2_SDER_COUNT", "3", 0),
        ],
    );
    error(&mut w, 0, "", 0, 0);
    end(&mut w);
    send(&mut socket, &data(&w.out)).await;
    // The second phase: the client's half and password read back.
    let second = packet::read(&mut socket, true).await.expect("phase two");
    let sent = phase_two_pairs(&second.payload[2..]);
    let part_b = auth::decrypt_cbc(&hash, &from_hex(&sent["AUTH_SESSKEY"]).unwrap());
    let combo = auth::combo_key(&challenge, &part_a, &part_b, 32).unwrap();
    let plain = auth::decrypt_cbc(&combo, &from_hex(&sent["AUTH_PASSWORD"]).unwrap());
    // A wrong password decrypts to noise, its padding too.
    let pad = usize::from(*plain.last().unwrap());
    let password = plain
        .get(16..plain.len().saturating_sub(pad))
        .map(|it| String::from_utf8_lossy(it).into_owned())
        .unwrap_or_default();
    assert!(sent.contains_key("AUTH_PBKDF2_SPEEDY_KEY"));
    assert!(sent["AUTH_ALTER_SESSION"].starts_with("ALTER SESSION SET TIME_ZONE='"));
    let mut w = Writer::new();
    if password != PASSWORD {
        error(&mut w, 1017, "ORA-01017: invalid credential or not authorized; logon denied", 0, 0);
        end(&mut w);
        send(&mut socket, &data(&w.out)).await;
        return;
    }
    let key = if behaviour.false_proof { vec![7u8; 32] } else { combo.to_vec() };
    let mut proof = vec![3u8; 16];
    proof.extend_from_slice(b"SERVER_TO_CLIENT");
    let proof = hex_upper(&auth::encrypt_cbc(&key, &proof, true));
    pairs(
        &mut w,
        &[
            ("AUTH_SVR_RESPONSE", &proof, 0),
            ("AUTH_SESSION_ID", "271", 0),
            ("AUTH_SERIAL_NUM", "4021", 0),
            ("AUTH_VERSION_NO", "385875968", 0),
        ],
    );
    error(&mut w, 0, "", 0, 0);
    end(&mut w);
    send(&mut socket, &data(&w.out)).await;
    statements(socket, behaviour).await;
}

async fn statements(mut socket: Box<dyn Io>, behaviour: Behaviour) {
    loop {
        let Ok(request) = packet::read(&mut socket, true).await else { return };
        if request.kind == packet::MARKER {
            continue;
        }
        if request.data_flags() & packet::DATA_EOF != 0 {
            return;
        }
        let (code, sql) = call_of(&request.payload[2..]);
        behaviour.seen.lock().unwrap().push(format!("{code} {sql}"));
        let mut w = Writer::new();
        match (code, sql.as_str()) {
            (94, "SELECT 'hello' FROM dual") => {
                send(&mut socket, &recorded("select-one")).await;
                continue;
            }
            (94, "SELECT id FROM many") => {
                describe(&mut w, &[("ID", 2, 0, 22), ("NAME", 1, 1, 40)]);
                for (id, name) in [(1u8, "one"), (2, "two")] {
                    row_header(&mut w, None);
                    w.u8(7);
                    w.bytes(&number(id));
                    w.bytes(name.as_bytes());
                }
                error(&mut w, 0, "", 9, 2);
            }
            (5, _) => {
                // The fetch: a third row whose name repeats the second's.
                row_header(&mut w, Some(&[0b01]));
                w.u8(7);
                w.bytes(&number(3));
                row_header(&mut w, None);
                w.u8(7);
                w.bytes(&number(4));
                w.u8(0); // NULL
                error(&mut w, 1403, "ORA-01403: no data found", 9, 4);
            }
            (94, "SELECT doc FROM notes") => {
                describe(&mut w, &[("DOC", 112, 1, 4000)]);
                error(&mut w, 0, "", 11, 0);
            }
            (94, "") => {
                // The CLOB's define: its row, a locator.
                row_header(&mut w, None);
                w.u8(7);
                w.ub4(40);
                w.ub8(900);
                w.ub4(8132);
                w.bytes(b"LOCATOR-0001");
                error(&mut w, 1403, "ORA-01403: no data found", 11, 1);
            }
            (96, _) => {
                assert!(String::from_utf8_lossy(&request.payload).contains("LOCATOR-0001"));
                w.u8(14);
                let utf16: Vec<u8> =
                    "Dear diary".encode_utf16().flat_map(u16::to_be_bytes).collect();
                w.bytes(&utf16);
                w.u8(8);
                w.raw(b"LOCATOR-0001");
                w.u8(1);
                w.u8(10);
                error(&mut w, 0, "", 0, 0);
            }
            (94, "SELECT boom FROM nowhere") => {
                // The server's break: its marker, the client's reset, its
                // reset, then the error.
                send(&mut socket, &packet::frame(packet::MARKER, 0, &[1, 0, 1], true)).await;
                let reset = packet::read(&mut socket, true).await.unwrap();
                assert_eq!((reset.kind, reset.payload[2]), (packet::MARKER, packet::MARKER_RESET));
                send(&mut socket, &packet::frame(packet::MARKER, 0, &[1, 0, 2], true)).await;
                error(&mut w, 942, "ORA-00942: table or view \"NOWHERE\" does not exist", 0, 0);
            }
            (94, sql) if sql.starts_with("SELECT column_name") && sql.contains("'DUAL'") => {
                // DESC dual: none of the schema's own; SYS's has DUMMY.
                describe(&mut w, &DICTIONARY_COLUMNS);
                if sql.contains("owner = 'SYS'") {
                    row_header(&mut w, None);
                    w.u8(7);
                    for value in [&b"DUMMY"[..], b"Y", b"VARCHAR2", &number(1)] {
                        w.bytes(value);
                    }
                    w.u8(0);
                    w.u8(0);
                    w.bytes(&number(1));
                    w.bytes(b"B");
                    error(&mut w, 1403, "ORA-01403: no data found", 12, 1);
                } else {
                    error(&mut w, 1403, "ORA-01403: no data found", 12, 0);
                }
            }
            (94, sql) if sql.starts_with("SELECT table_owner") => {
                // The public synonym DUAL names SYS.DUAL.
                describe(&mut w, &[("TABLE_OWNER", 1, 1, 128), ("TABLE_NAME", 1, 1, 128)]);
                row_header(&mut w, None);
                w.u8(7);
                w.bytes(b"SYS");
                w.bytes(b"DUAL");
                error(&mut w, 1403, "ORA-01403: no data found", 13, 1);
            }
            (94, "SELECT 'after a cancel' FROM dual") => {
                // Another session cancelled this one while it was idle: its
                // break went out of band, so the first thing in band is the
                // server's reset; the client's reset, then the error.
                send(&mut socket, &packet::frame(packet::MARKER, 0, &[1, 0, 2], true)).await;
                let reset = packet::read(&mut socket, true).await.unwrap();
                assert_eq!((reset.kind, reset.payload[2]), (packet::MARKER, packet::MARKER_RESET));
                error(&mut w, 1013, "ORA-01013: User requested cancel of current operation.", 0, 0);
            }
            (94, sql) if sql.starts_with("SELECT parameter, value FROM nls_session_parameters") => {
                text_rows(
                    &mut w,
                    &["PARAMETER", "VALUE"],
                    &[&[Some("NLS_DATE_FORMAT"), Some("DD-MON-RR")]],
                )
            }
            (94, "UPDATE t SET a = 1 WHERE id = 1" | "DELETE FROM t WHERE ROWID = 'AAA'") => {
                error(&mut w, 0, "", 0, 1)
            }
            (94, sql) if sql.starts_with("SELECT username AS name") => {
                error(&mut w, 942, "ORA-00942: table or view \"DBA_USERS\" does not exist", 0, 0)
            }
            (94, sql) if sql.starts_with("UPDATE") => error(&mut w, 0, "", 0, 3),
            (9, _) => {
                // Logoff.
                w.u8(9);
                w.ub4(0);
                w.ub2(0);
            }
            (14 | 15, _) => {
                w.u8(9);
                w.ub4(0);
                w.ub2(0);
            }
            _ => {
                if !monitoring(&mut w, &sql, behaviour.monitor) {
                    error(&mut w, 0, "", 0, 0);
                }
            }
        }
        if !behaviour.classic {
            w.u8(29);
        }
        send(&mut socket, &data(&w.out)).await;
    }
}

/// What DESC asks of `all_tab_columns`.
const DICTIONARY_COLUMNS: [(&str, u8, u8, u32); 8] = [
    ("COLUMN_NAME", 1, 1, 128),
    ("NULLABLE", 1, 1, 1),
    ("DATA_TYPE", 1, 1, 128),
    ("DATA_LENGTH", 2, 0, 22),
    ("DATA_PRECISION", 2, 0, 22),
    ("DATA_SCALE", 2, 0, 22),
    ("CHAR_LENGTH", 2, 0, 22),
    ("CHAR_USED", 1, 1, 1),
];

/// Rows of text columns — VARCHAR2 each, NULL as none — then no more.
fn text_rows(w: &mut Writer, columns: &[&str], rows: &[&[Option<&str>]]) {
    let described: Vec<(&str, u8, u8, u32)> = columns.iter().map(|it| (*it, 1, 1, 400)).collect();
    describe(w, &described);
    for row in rows {
        row_header(w, None);
        w.u8(7);
        for value in *row {
            match value {
                Some(text) => w.bytes(text.as_bytes()),
                None => w.u8(0),
            }
        }
    }
    error(w, 1403, "ORA-01403: no data found", 21, rows.len() as u64);
}

/// The Server page's statements answered, by their first line; false: not one.
fn monitoring(w: &mut Writer, sql: &str, monitor: Option<Monitor>) -> bool {
    let Some(monitor) = monitor else { return false };
    let refused = "ORA-00942: table or view does not exist";
    let catalog = |sql: &str| {
        [
            "SELECT i.version",
            "SELECT s.sid",
            "SELECT sql_id",
            "SELECT w.sid",
            "SELECT owner",
            "SELECT s.owner",
        ]
        .iter()
        .any(|it| sql.starts_with(it))
    };
    if monitor == Monitor::Unprivileged && catalog(sql) {
        error(w, 942, refused, 0, 0);
        return true;
    }
    if sql.starts_with("SELECT i.version_full") && monitor == Monitor::Before18c {
        error(w, 904, "ORA-00904: \"I\".\"VERSION_FULL\": invalid identifier", 0, 0);
    } else if sql.starts_with("SELECT i.version") {
        let version = if monitor == Monitor::Before18c { "12.2.0.1.0" } else { "23.5.0.24.07" };
        text_rows(
            w,
            &[
                "VERSION",
                "INSTANCE_NAME",
                "HOST_NAME",
                "UPTIME",
                "DB_NAME",
                "ROLE",
                "OPEN_MODE",
                "CONTAINER",
                "SESSIONS",
                "ACTIVE",
                "MAX_SESSIONS",
                "PROCESSES",
                "MAX_PROCESSES",
                "PHYSICAL_READS",
                "LOGICAL_READS",
                "COMMITS",
                "ROLLBACKS",
            ],
            &[&[
                Some(version),
                Some("FREE"),
                Some("db.example"),
                Some("90061"),
                Some("FREE"),
                Some("PRIMARY"),
                Some("READ WRITE"),
                Some("FREEPDB1"),
                Some("12"),
                Some("3"),
                Some("472"),
                Some("80"),
                Some("300"),
                Some("1500"),
                Some("100000"),
                Some("4242"),
                Some("7"),
            ]],
        );
    } else if sql.starts_with("SELECT banner_full") {
        text_rows(
            w,
            &["VERSION", "CONTAINER", "DB_NAME"],
            &[&[
                Some("Oracle Database 23ai Free Release 23.0.0.0.0"),
                Some("FREEPDB1"),
                Some("FREE"),
            ]],
        );
    } else if sql.starts_with("SELECT s.sid") {
        text_rows(
            w,
            &[
                "ID",
                "user",
                "database",
                "CLIENT",
                "APPLICATION",
                "STATE",
                "WAITING",
                "SECONDS",
                "QUERY",
                "OWN",
            ],
            &[
                &[
                    Some("123,4567"),
                    Some("APP"),
                    Some("APP"),
                    Some("web1"),
                    Some("JDBC Thin Client"),
                    Some("ACTIVE"),
                    Some("enq: TX - row lock contention"),
                    Some("12"),
                    Some("UPDATE orders SET paid = 1"),
                    Some("0"),
                ],
                &[
                    Some("271,4021"),
                    Some("SCOTT"),
                    Some("SCOTT"),
                    Some("mac"),
                    Some("Overterm"),
                    Some("ACTIVE"),
                    None,
                    Some("0"),
                    Some("SELECT s.sid FROM v$session s"),
                    Some("1"),
                ],
                &[
                    Some("45,6"),
                    Some("SCOTT"),
                    Some("SCOTT"),
                    Some("mac"),
                    Some("Overterm"),
                    Some("INACTIVE"),
                    None,
                    Some("600"),
                    None,
                    Some("0"),
                ],
            ],
        );
    } else if sql.starts_with("SELECT sql_id") {
        text_rows(
            w,
            &["ID", "CALLS", "TOTAL", "MEAN", "rows", "CPU", "BUFFER_GETS", "QUERY"],
            &[
                &[
                    Some("8vh7cbn1k2sx3"),
                    Some("10"),
                    Some("50.5"),
                    Some("5.05"),
                    Some("100"),
                    Some("40.25"),
                    Some("123456"),
                    Some("SELECT * FROM orders"),
                ],
                &[
                    Some("1qz0k5d2w9m4p"),
                    Some("1"),
                    Some("80"),
                    Some("80"),
                    Some("1"),
                    Some("2"),
                    Some("7"),
                    Some("BEGIN dbms_stats.gather_schema_stats('APP'); END;"),
                ],
            ],
        );
    } else if sql.starts_with("SELECT w.sid") {
        text_rows(
            w,
            &[
                "WAITING",
                "WAITING_USER",
                "WAITING_QUERY",
                "BLOCKING",
                "BLOCKING_USER",
                "BLOCKING_QUERY",
                "lock",
                "SECONDS",
            ],
            &[&[
                Some("123,4567"),
                Some("APP"),
                Some("UPDATE orders SET paid = 1"),
                Some("45,6"),
                Some("SCOTT"),
                Some("UPDATE orders SET paid = 0"),
                Some("enq: TX - row lock contention on APP.ORDERS"),
                Some("12.5"),
            ]],
        );
    } else if sql.starts_with("SELECT owner AS name") {
        text_rows(
            w,
            &["NAME", "bytes", "DETAIL"],
            &[&[Some("APP"), Some("10485760"), Some("12 segments")]],
        );
    } else if sql.starts_with("SELECT s.owner")
        || sql.starts_with("SELECT SYS_CONTEXT('USERENV', 'CURRENT_USER') AS \"schema\"")
    {
        let schema = if sql.starts_with("SELECT s.owner") { "APP" } else { "SCOTT" };
        if sql.contains("'on '") {
            text_rows(
                w,
                &["schema", "NAME", "bytes", "DETAIL"],
                &[&[Some(schema), Some("ORDERS_PK"), Some("65536"), Some("on ORDERS")]],
            );
        } else {
            text_rows(
                w,
                &["schema", "NAME", "bytes", "DETAIL"],
                &[&[Some(schema), Some("ORDERS"), Some("2097152"), Some("TABLE, USERS")]],
            );
        }
    } else if sql.starts_with("SELECT program FROM v$session WHERE sid = 45 ") {
        text_rows(w, &["PROGRAM"], &[&[Some("Overterm")]]);
    } else if sql.starts_with("SELECT program FROM v$session") {
        text_rows(w, &["PROGRAM"], &[&[Some("JDBC Thin Client")]]);
    } else if sql.starts_with("ALTER SYSTEM") && monitor == Monitor::Unprivileged {
        error(w, 1031, "ORA-01031: insufficient privileges", 0, 0);
    } else {
        return false;
    }
    true
}

fn start(behaviour: Behaviour) -> (tokio::runtime::Runtime, u16) {
    let runtime =
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    runtime.spawn(async move {
        while let Ok((socket, _)) = listener.accept().await {
            tokio::spawn(serve(socket, behaviour.clone()));
        }
    });
    (runtime, port)
}

fn config(port: u16, password: &str) -> OracleConfig {
    OracleConfig {
        host: "127.0.0.1".into(),
        port: Some(port),
        user: "scott".into(),
        password: Some(Zeroizing::new(password.into())),
        database: "FREEPDB1".into(),
        sid: false,
        ssl_mode: SslMode::Disable,
        ca_file: String::new(),
        server_name: None,
        read_only: false,
    }
}

#[test]
fn signs_in_and_queries() {
    let behaviour = Behaviour::default();
    let (runtime, port) = start(behaviour.clone());
    let driver = OracleDriver::new(config(port, PASSWORD), runtime.handle().clone());
    block_on(driver.connect()).expect("signed in");
    assert_eq!(driver.own_session().as_deref(), Some("271"));

    let hello = block_on(driver.execute("SELECT 'hello' FROM dual;", 100)).expect("rows");
    assert_eq!(hello.columns, ["'HELLO'"]);
    assert_eq!(hello.types, ["CHAR"]);
    assert_eq!(hello.rows, [[Some("hello".to_string())]]);
    assert!(!hello.truncated);

    let many = block_on(driver.execute("SELECT id FROM many", 100)).expect("rows");
    assert_eq!(many.types, ["NUMBER", "VARCHAR2"]);
    let rows: Vec<Vec<Option<&str>>> =
        many.rows.iter().map(|row| row.iter().map(Option::as_deref).collect()).collect();
    assert_eq!(
        rows,
        [
            vec![Some("1"), Some("one")],
            vec![Some("2"), Some("two")],
            vec![Some("3"), Some("two")],
            vec![Some("4"), None]
        ]
    );
    let cut = block_on(driver.execute("SELECT id FROM many", 2)).expect("rows");
    assert_eq!(cut.rows.len(), 2);
    assert!(cut.truncated);

    let doc = block_on(driver.execute("SELECT doc FROM notes", 10)).expect("a CLOB");
    assert_eq!(doc.types, ["CLOB"]);
    assert_eq!(doc.rows, [[Some("Dear diary… (CLOB, 900 characters)".to_string())]]);

    let update = block_on(driver.execute("UPDATE t SET a = 1 WHERE b = 2", 10)).expect("done");
    assert_eq!(update.affected, Some(3));
    assert_eq!(update.message.as_deref(), Some("Done"));

    let refused = block_on(driver.execute("SELECT boom FROM nowhere", 10));
    assert_eq!(
        refused,
        Err(DatabaseError::failed("ORA-00942: table or view \"NOWHERE\" does not exist"))
    );
    // The session is still there after the break.
    assert!(block_on(driver.execute("SELECT 'hello' FROM dual", 10)).is_ok());
    block_on(driver.close());

    let seen = behaviour.seen.lock().unwrap().clone();
    assert!(seen[0].contains("(SERVICE_NAME=FREEPDB1)"), "{}", seen[0]);
    assert!(seen.iter().any(|it| it == "5 "), "a fetch: {seen:?}");
    assert!(seen.iter().any(|it| it.starts_with("96")), "a LOB read: {seen:?}");
    assert_eq!(seen.last().map(String::as_str), Some("9 "), "logoff last: {seen:?}");
    // The statement goes without its `;`.
    assert!(seen.iter().any(|it| it == "94 SELECT 'hello' FROM dual"), "{seen:?}");
}

#[test]
fn a_listener_before_23ai_signs_in_the_classic_way() {
    let behaviour = Behaviour { classic: true, ..Behaviour::default() };
    let (runtime, port) = start(behaviour.clone());
    let driver = OracleDriver::new(config(port, PASSWORD), runtime.handle().clone());
    block_on(driver.connect()).expect("signed in");
    let many = block_on(driver.execute("SELECT id FROM many", 100)).expect("rows");
    assert_eq!(many.rows.len(), 4);
    let hello = block_on(driver.execute("SELECT 'hello' FROM dual", 100)).expect("rows");
    assert_eq!(hello.rows, [[Some("hello".to_string())]]);
    block_on(driver.close());
}

/// The tests' certificate for localhost and 127.0.0.1, signed by their CA.
fn tls_config() -> Arc<rustls::ServerConfig> {
    use overterm_database_tls::pki_types::pem::PemObject;
    use overterm_database_tls::pki_types::{CertificateDer, PrivateKeyDer};
    let fixture = |name: &str| {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../database-tls/tests/fixtures/mtls").join(name)
    };
    let provider = overterm_database_tls::client(&overterm_database_tls::Trust::System)
        .unwrap()
        .crypto_provider()
        .clone();
    let chain = vec![CertificateDer::from_pem_file(fixture("server.pem")).unwrap()];
    let key = PrivateKeyDer::from_pem_file(fixture("server.key")).unwrap();
    let config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(chain, key)
        .unwrap();
    Arc::new(config)
}

#[test]
fn tcps_checks_the_certificate_and_renegotiates_when_asked() {
    let behaviour =
        Behaviour { tls: Some(tls_config()), renegotiate: true, ..Behaviour::default() };
    let (runtime, port) = start(behaviour.clone());
    let ca = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../database-tls/tests/fixtures/mtls/ca.pem")
        .display()
        .to_string();
    let verified = OracleConfig {
        ssl_mode: SslMode::VerifyFull,
        ca_file: ca,
        server_name: Some("localhost".into()),
        ..config(port, PASSWORD)
    };
    let driver = OracleDriver::new(verified.clone(), runtime.handle().clone());
    block_on(driver.connect()).expect("signed in over TLS");
    let hello = block_on(driver.execute("SELECT 'hello' FROM dual", 10)).expect("rows");
    assert_eq!(hello.rows, [[Some("hello".to_string())]]);
    block_on(driver.close());
    let seen = behaviour.seen.lock().unwrap().clone();
    assert_eq!(seen[0], "renegotiated");
    assert!(
        seen[1].contains("(PROTOCOL=tcps)") && seen[1].contains("(SSL_SERVER_DN_MATCH=ON)"),
        "{}",
        seen[1]
    );

    // The system's roots don't know the tests' CA.
    let system = OracleConfig { ca_file: String::new(), ..verified };
    let said = block_on(OracleDriver::new(system, runtime.handle().clone()).connect())
        .expect_err("not trusted")
        .to_string();
    assert!(said.starts_with("TLS failed with 127.0.0.1:"), "{said}");
}

#[test]
fn a_wrong_password_is_refused_in_words() {
    let (runtime, port) = start(Behaviour::default());
    let driver = OracleDriver::new(config(port, "wrong"), runtime.handle().clone());
    assert_eq!(
        block_on(driver.connect()),
        Err(DatabaseError::failed(
            "Oracle refused the user or password (ORA-01017: invalid credential or not authorized; logon denied)."
        ))
    );
}

#[test]
fn a_server_that_cant_prove_the_password_is_left() {
    let (runtime, port) = start(Behaviour { false_proof: true, ..Behaviour::default() });
    let driver = OracleDriver::new(config(port, PASSWORD), runtime.handle().clone());
    let said = block_on(driver.connect()).expect_err("not signed in").to_string();
    assert!(said.contains("didn't prove it knows the password"), "{said}");
}

#[test]
fn the_listeners_refusal_names_the_service() {
    let (runtime, port) = start(Behaviour { refuse: Some(12514), ..Behaviour::default() });
    let driver = OracleDriver::new(config(port, PASSWORD), runtime.handle().clone());
    let said = block_on(driver.connect()).expect_err("refused").to_string();
    assert!(said.contains("doesn't know the service “FREEPDB1”"), "{said}");
}

#[test]
fn a_read_only_connection_reads_inside_a_read_only_transaction() {
    let behaviour = Behaviour::default();
    let (runtime, port) = start(behaviour.clone());
    let driver = OracleDriver::new(
        OracleConfig { read_only: true, ..config(port, PASSWORD) },
        runtime.handle().clone(),
    );
    block_on(driver.connect()).expect("signed in");
    assert_eq!(
        block_on(driver.execute("UPDATE t SET a = 1", 10)),
        Err(DatabaseError::ReadOnly("UPDATE".into()))
    );
    block_on(driver.execute("SELECT 'hello' FROM dual", 10)).expect("rows");
    let seen = behaviour.seen.lock().unwrap().clone();
    let calls: Vec<&str> = seen.iter().skip(1).map(String::as_str).collect();
    assert_eq!(calls, ["94 SET TRANSACTION READ ONLY", "94 SELECT 'hello' FROM dual", "15 "]);
}

#[test]
fn nothing_listening_is_said() {
    let port = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    let driver = OracleDriver::new(config(port, PASSWORD), runtime.handle().clone());
    let said = block_on(driver.connect()).expect_err("nobody").to_string();
    assert!(said.starts_with("Nothing answers at 127.0.0.1:"), "{said}");
}

#[test]
fn a_host_that_isnt_there_is_said() {
    let runtime = tokio::runtime::Builder::new_multi_thread().enable_all().build().unwrap();
    // Longer than any name may be: no server is asked for it.
    let host = "x".repeat(300);
    let nowhere = OracleConfig { host: host.clone(), ..config(1521, PASSWORD) };
    let driver = OracleDriver::new(nowhere, runtime.handle().clone());
    assert_eq!(
        block_on(driver.connect()),
        Err(DatabaseError::failed(format!("There's no host {host} — check the name.")))
    );
}

/// DESC of a name only a synonym gives — `dual`, the public synonym for
/// `SYS.DUAL` — describes what it names, as SQL*Plus does: a real 23ai
/// answered ORA-04043 when only the schema's own objects were looked at.
#[test]
fn desc_follows_a_public_synonym() {
    let behaviour = Behaviour::default();
    let (runtime, port) = start(behaviour.clone());
    let driver = OracleDriver::new(config(port, PASSWORD), runtime.handle().clone());
    block_on(driver.connect()).expect("signed in");
    let desc = block_on(driver.execute("DESC dual", 10)).expect("described");
    assert_eq!(desc.columns, ["Name", "Null?", "Type"]);
    assert_eq!(desc.rows, [[Some("DUMMY".to_string()), None, Some("VARCHAR2(1)".to_string())]]);
    let seen = behaviour.seen.lock().unwrap().clone();
    let asked: Vec<&String> = seen.iter().filter(|it| it.starts_with("94 SELECT")).collect();
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(asked[0].contains("owner = SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA')"), "{}", asked[0]);
    assert!(
        asked[1].contains("owner IN (SYS_CONTEXT('USERENV', 'CURRENT_SCHEMA'), 'PUBLIC')"),
        "{}",
        asked[1]
    );
    assert!(asked[2].contains("owner = 'SYS' AND table_name = 'DUAL'"), "{}", asked[2]);
}

fn monitored(
    monitor: Monitor,
    read_only: bool,
) -> (tokio::runtime::Runtime, OracleDriver, Behaviour) {
    let behaviour = Behaviour { monitor: Some(monitor), ..Behaviour::default() };
    let (runtime, port) = start(behaviour.clone());
    let driver = OracleDriver::new(
        OracleConfig { read_only, ..config(port, PASSWORD) },
        runtime.handle().clone(),
    );
    block_on(driver.connect()).expect("signed in");
    (runtime, driver, behaviour)
}

fn value<T>(read: Monitored<T>) -> T {
    match read {
        Monitored::Value(value) => value,
        Monitored::Unavailable(gap) => panic!("unavailable: {}", gap.reason),
    }
}

#[test]
fn the_server_page_reads_the_views() {
    let (_runtime, driver, behaviour) = monitored(Monitor::Dba, false);
    let page = driver.monitoring().expect("a page");
    assert_eq!(page.parts().len(), 5);

    let overview = block_on(page.overview()).expect("overview");
    let facts: Vec<(&str, &str, Option<&str>)> = overview
        .facts
        .iter()
        .map(|it| (it.title.as_str(), it.value.as_str(), it.detail.as_deref()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Version", "23.5.0.24.07", Some("on db.example")),
            ("Uptime", "1 d 1 h", Some("FREE")),
            ("Sessions", "12 / 472", Some("3 active")),
            ("Processes", "80 / 300", Some("26.7% used")),
            ("Buffer cache hit", "98.5%", Some("since the instance started")),
            ("Database", "FREE / FREEPDB1", Some("primary, read write")),
            ("Transactions", "4242", Some("7 rolled back")),
        ]
    );
    assert!(overview.notes.is_empty());

    let sessions = value(block_on(page.activity()).expect("sessions"));
    assert_eq!(sessions.len(), 3);
    assert_eq!(sessions[0].waiting.as_deref(), Some("enq: TX - row lock contention"));
    assert!(sessions[1].is_own);
    assert_eq!(sessions[2].state.as_deref(), Some("idle"));
    // One of Overterm's own connections is only cancelled.
    let stops = page.session_stops(&sessions[2]).expect("Oracle's stops");
    assert_eq!(stops.len(), 1);
    assert_eq!(stops[0].command, "ALTER SYSTEM CANCEL SQL '45,6'");
    let stops = page.session_stops(&sessions[0]).unwrap();
    assert_eq!(stops[1].command, "ALTER SYSTEM KILL SESSION '123,4567' IMMEDIATE");

    let slow = value(block_on(page.slow_queries()).expect("slow"));
    let ids: Vec<&str> = slow.iter().map(|it| it.id.as_str()).collect();
    assert_eq!(ids, ["1qz0k5d2w9m4p", "8vh7cbn1k2sx3"], "merged, by total");
    assert_eq!(slow[1].detail.as_deref(), Some("CPU 40.2 s, 123456 buffer gets"));

    let locks = value(block_on(page.locks()).expect("locks"));
    assert_eq!(locks.len(), 1);
    assert_eq!((locks[0].waiting.as_str(), locks[0].blocking.as_str()), ("123,4567", "45,6"));
    assert_eq!(locks[0].lock.as_deref(), Some("enq: TX - row lock contention on APP.ORDERS"));

    let sizes = value(block_on(page.sizes()).expect("sizes"));
    assert_eq!(sizes.databases[0].name, "APP");
    assert_eq!(sizes.databases[0].size(), "10 MB");
    assert_eq!(
        (sizes.tables[0].schema.as_deref(), sizes.tables[0].name.as_str()),
        (Some("APP"), "ORDERS")
    );
    assert_eq!(sizes.indexes[0].detail.as_deref(), Some("on ORDERS"));
    assert_eq!(sizes.notes.len(), 1);

    // Stopping: never this connection's own session (its sign-in's SID),
    // never killing one of Overterm's own, a bad id refused before sending.
    let own = block_on(page.stop_session("271,4021", true)).unwrap_err().to_string();
    assert_eq!(own, "That is this connection's own session.");
    let ours = block_on(page.stop_session("45,6", true)).unwrap_err().to_string();
    assert!(ours.starts_with("45,6 is one of Overterm's own connections"), "{ours}");
    let bad = block_on(page.stop_session("45; DROP TABLE t", false)).unwrap_err().to_string();
    assert_eq!(bad, "No session 45; DROP TABLE t.");
    block_on(page.stop_session("45,6", false)).expect("cancelled");
    block_on(page.stop_session("123,4567", true)).expect("killed");

    let seen = behaviour.seen.lock().unwrap().clone();
    let sent: Vec<&str> =
        seen.iter().filter_map(|it| it.strip_prefix("94 ALTER SYSTEM ")).collect();
    assert_eq!(sent, ["CANCEL SQL '45,6'", "KILL SESSION '123,4567' IMMEDIATE"]);
    assert!(
        !seen.iter().any(|it| it.starts_with("94 SELECT i.version AS")),
        "18c+: one overview read"
    );
}

#[test]
fn before_18c_the_overview_reads_version() {
    let (_runtime, driver, behaviour) = monitored(Monitor::Before18c, false);
    let overview = block_on(driver.monitoring().unwrap().overview()).expect("overview");
    assert_eq!(overview.facts[0].value, "12.2.0.1.0");
    let seen = behaviour.seen.lock().unwrap().clone();
    assert!(seen.iter().any(|it| it.starts_with("94 SELECT i.version_full")));
    assert!(seen.iter().any(|it| it.starts_with("94 SELECT i.version AS")));
}

#[test]
fn a_user_without_the_catalog_role_is_told_the_grant() {
    let (_runtime, driver, _behaviour) = monitored(Monitor::Unprivileged, false);
    let page = driver.monitoring().unwrap();
    let fix = "GRANT SELECT_CATALOG_ROLE TO SCOTT; (by a DBA — or SELECT ANY DICTIONARY)";

    let overview = block_on(page.overview()).expect("what every user may read");
    assert_eq!(overview.facts[0].value, "Oracle Database 23ai Free Release 23.0.0.0.0");
    assert_eq!(
        overview.notes,
        [format!(
            "This user can't read v$instance: ORA-00942: table or view does not exist — {fix}"
        )]
    );
    for (read, what) in [
        (block_on(page.activity()).map(|it| matches!(it, Monitored::Value(_))), "v$session"),
        (block_on(page.slow_queries()).map(|it| matches!(it, Monitored::Value(_))), "v$sqlstats"),
        (block_on(page.locks()).map(|it| matches!(it, Monitored::Value(_))), "v$session"),
    ] {
        assert_eq!(read, Ok(false), "{what}");
    }
    let Monitored::Unavailable(gap) = block_on(page.activity()).unwrap() else { unreachable!() };
    assert_eq!(
        gap.reason,
        "This user can't read v$session: ORA-00942: table or view does not exist"
    );
    assert_eq!(gap.fix.as_deref(), Some(fix));

    let sizes = value(block_on(page.sizes()).expect("this user's own"));
    assert!(sizes.databases.is_empty());
    assert_eq!(sizes.tables[0].schema.as_deref(), Some("SCOTT"));
    assert_eq!(sizes.indexes[0].name, "ORDERS_PK");
    assert_eq!(
        sizes.notes,
        [
            "Only this user's own segments (user_segments): every schema's needs SELECT_CATALOG_ROLE (by a DBA)."
        ]
    );

    let refused = block_on(page.stop_session("123,4567", false)).unwrap_err().to_string();
    assert_eq!(
        refused,
        "ORA-01031: insufficient privileges — cancelling another session needs ALTER SYSTEM."
    );
}

#[test]
fn a_read_only_connection_stops_no_session() {
    let (_runtime, driver, behaviour) = monitored(Monitor::Dba, true);
    let page = driver.monitoring().unwrap();
    assert_eq!(
        block_on(page.stop_session("123,4567", true)),
        Err(DatabaseError::ReadOnly("KILL SESSION".into()))
    );
    assert_eq!(
        block_on(page.stop_session("123,4567", false)),
        Err(DatabaseError::ReadOnly("CANCEL SQL".into()))
    );
    assert!(!behaviour.seen.lock().unwrap().iter().any(|it| it.contains("ALTER SYSTEM")));
}

/// A real 23ai, cancelled by another session while idle (the Server page's
/// Cancel Statement…), sent its break out of band: the next request met the
/// server's reset first, and waiting for a second one hung the connection.
/// Now that statement is ORA-01013 and the session goes on.
#[test]
fn a_cancel_while_idle_is_said_and_the_session_goes_on() {
    let (runtime, port) = start(Behaviour::default());
    let driver = OracleDriver::new(config(port, PASSWORD), runtime.handle().clone());
    block_on(driver.connect()).expect("signed in");
    let said = runtime.block_on(async {
        tokio::time::timeout(
            std::time::Duration::from_secs(10),
            driver.execute("SELECT 'after a cancel' FROM dual", 10),
        )
        .await
    });
    assert_eq!(
        said.expect("answered, not hung"),
        Err(DatabaseError::failed("ORA-01013: User requested cancel of current operation."))
    );
    let hello = block_on(driver.execute("SELECT 'hello' FROM dual", 10)).expect("rows");
    assert_eq!(hello.rows, [[Some("hello".to_string())]]);
}

fn save(sql: &str) -> EditStatement {
    EditStatement::new(sql.into(), None)
}

#[test]
fn a_save_commits_once_each_row_is_found_and_puts_the_formats_back() {
    let behaviour = Behaviour::default();
    let (runtime, port) = start(behaviour.clone());
    let driver = OracleDriver::new(config(port, PASSWORD), runtime.handle().clone());
    block_on(driver.connect()).expect("signed in");
    let editing = driver.editing().expect("Oracle edits rows");
    block_on(editing.apply(vec![
        save("DELETE FROM t WHERE ROWID = 'AAA'"),
        save("UPDATE t SET a = 1 WHERE id = 1"),
    ]))
    .expect("saved");
    let wrong = block_on(editing.apply(vec![save("UPDATE t SET a = 2")])).unwrap_err();
    assert!(wrong.to_string().starts_with("Statement 1 changed 3 rows, not 1"), "{wrong}");
    let seen = behaviour.seen.lock().unwrap().clone();
    let calls: Vec<&str> = seen.iter().skip(1).map(String::as_str).collect();
    let formats = [
        "94 ALTER SESSION SET NLS_DATE_FORMAT = 'YYYY-MM-DD HH24:MI:SS'",
        "94 ALTER SESSION SET NLS_TIMESTAMP_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF'",
        "94 ALTER SESSION SET NLS_TIMESTAMP_TZ_FORMAT = 'YYYY-MM-DD HH24:MI:SS.FF TZR'",
        "94 ALTER SESSION SET NLS_NUMERIC_CHARACTERS = '.,'",
    ];
    let read = "94 SELECT parameter, value FROM nls_session_parameters WHERE parameter IN ('NLS_DATE_FORMAT', 'NLS_TIMESTAMP_FORMAT', 'NLS_TIMESTAMP_TZ_FORMAT', 'NLS_NUMERIC_CHARACTERS')";
    let restore = "94 ALTER SESSION SET NLS_DATE_FORMAT = 'DD-MON-RR'";
    let mut wanted = vec![read];
    wanted.extend(formats);
    wanted.extend(["94 DELETE FROM t WHERE ROWID = 'AAA'", "94 UPDATE t SET a = 1 WHERE id = 1"]);
    wanted.extend(["14 ", restore, read]);
    wanted.extend(formats);
    wanted.extend(["94 UPDATE t SET a = 2", "15 ", restore]);
    assert_eq!(calls, wanted);
    assert_eq!(block_on(editing.save_note()), overterm_database_oracle::edit::save_note());
}

#[test]
fn users_unreadable_are_a_gap_and_read_only_changes_nothing() {
    let behaviour = Behaviour::default();
    let (runtime, port) = start(behaviour.clone());
    let driver = OracleDriver::new(config(port, PASSWORD), runtime.handle().clone());
    block_on(driver.connect()).expect("signed in");
    let manage = driver.user_management().expect("Oracle has users");
    let Monitored::Unavailable(gap) = block_on(manage.users()).unwrap() else { panic!() };
    assert!(
        gap.reason.starts_with("This user may not read Oracle's users (dba_users): "),
        "{gap:?}"
    );
    assert_eq!(gap.fix.as_deref(), Some("GRANT SELECT_CATALOG_ROLE TO SCOTT; (by a DBA)"));
    block_on(manage.run(vec![UserStatement::new("DROP USER ann")])).expect("ran");
    assert_eq!(behaviour.seen.lock().unwrap().last().unwrap(), "94 DROP USER ann");

    let driver = OracleDriver::new(
        OracleConfig { read_only: true, ..config(port, PASSWORD) },
        runtime.handle().clone(),
    );
    block_on(driver.connect()).expect("signed in");
    let before = behaviour.seen.lock().unwrap().len();
    assert_eq!(
        block_on(driver.editing().unwrap().apply(vec![save("DELETE FROM t")])),
        Err(DatabaseError::ReadOnly("saving the edits".into()))
    );
    assert_eq!(
        block_on(driver.user_management().unwrap().run(vec![UserStatement::new("DROP USER ann")])),
        Err(DatabaseError::ReadOnly("changing users".into()))
    );
    assert_eq!(behaviour.seen.lock().unwrap().len(), before);
}
