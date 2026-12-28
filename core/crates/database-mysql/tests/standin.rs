//! The driver against a stand-in MySQL server in the test: the handshake,
//! each sign-in (mysql_native_password, caching_sha2_password fast and full —
//! the RSA step checked by openssl decrypting it), an auth switch, result
//! sets with and without DEPRECATE_EOF, OK, ERR, KILL QUERY. No real server,
//! no network beyond 127.0.0.1.

use std::path::Path;
use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use overterm_database::connection::SslMode;
use overterm_database::driver::Driver;
use overterm_database::editing::EditStatement;
use overterm_database::monitoring::Monitored;
use overterm_database::result::DatabaseError;
use overterm_database::users::UserStatement;
use overterm_database_mysql::wire::{
    self, Reader, capability, put_lenenc, read_packet, write_packet,
};
use overterm_database_mysql::{MySqlConfig, MySqlDriver, monitor, users};
use tokio::net::{TcpListener, TcpStream};
use zeroize::Zeroizing;

const SEED: &[u8; 20] = b"0123456789abcdefghij";
const PASSWORD: &str = "otpass";

#[derive(Clone, Default)]
struct Behaviour {
    plugin: &'static str,
    /// caching_sha2: ask for the full sign-in, with this PEM key.
    full_with_key: Option<String>,
    /// Ask for mysql_native_password after the greeting.
    switch_to_native: bool,
    /// An old server: an EOF after the columns and after the rows.
    old_eof: bool,
    no_ssl: bool,
    /// What the server was sent: the statements, and the full sign-in's bytes.
    seen: Arc<Mutex<Vec<String>>>,
    encrypted: Arc<Mutex<Vec<u8>>>,
}

fn capabilities(behaviour: &Behaviour) -> u32 {
    let mut caps = capability::LONG_PASSWORD
        | capability::CONNECT_WITH_DB
        | capability::PROTOCOL_41
        | capability::TRANSACTIONS
        | capability::SECURE_CONNECTION
        | capability::MULTI_RESULTS
        | capability::PLUGIN_AUTH
        | capability::PLUGIN_AUTH_LENENC_DATA;
    if !behaviour.old_eof {
        caps |= capability::DEPRECATE_EOF;
    }
    if !behaviour.no_ssl {
        caps |= capability::SSL;
    }
    caps
}

fn greeting(behaviour: &Behaviour) -> Vec<u8> {
    let caps = capabilities(behaviour);
    let mut out = vec![10];
    out.extend_from_slice(b"8.4.3-standin\0");
    out.extend_from_slice(&42u32.to_le_bytes());
    out.extend_from_slice(&SEED[..8]);
    out.push(0);
    out.extend_from_slice(&(caps as u16).to_le_bytes());
    out.push(255);
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&((caps >> 16) as u16).to_le_bytes());
    out.push(21);
    out.extend_from_slice(&[0; 10]);
    out.extend_from_slice(&SEED[8..]);
    out.push(0);
    out.extend_from_slice(behaviour.plugin.as_bytes());
    out.push(0);
    out
}

fn ok_packet(affected: u64, status: u16, header: u8) -> Vec<u8> {
    let mut out = vec![header];
    put_lenenc(&mut out, affected);
    put_lenenc(&mut out, 0);
    out.extend_from_slice(&status.to_le_bytes());
    out.extend_from_slice(&0u16.to_le_bytes());
    out
}

fn err_packet(code: u16, state: &str, message: &str) -> Vec<u8> {
    let mut out = vec![0xFF];
    out.extend_from_slice(&code.to_le_bytes());
    out.push(b'#');
    out.extend_from_slice(state.as_bytes());
    out.extend_from_slice(message.as_bytes());
    out
}

fn column(name: &str, kind: u8) -> Vec<u8> {
    let mut out = Vec::new();
    for part in ["def", "shop", "t", "t", name, name] {
        put_lenenc(&mut out, part.len() as u64);
        out.extend_from_slice(part.as_bytes());
    }
    out.push(0x0c);
    out.extend_from_slice(&45u16.to_le_bytes());
    out.extend_from_slice(&255u32.to_le_bytes());
    out.push(kind);
    out.extend_from_slice(&0u16.to_le_bytes());
    out.push(0);
    out.extend_from_slice(&[0, 0]);
    out
}

fn row(values: &[Option<&str>]) -> Vec<u8> {
    let mut out = Vec::new();
    for value in values {
        match value {
            Some(text) => {
                put_lenenc(&mut out, text.len() as u64);
                out.extend_from_slice(text.as_bytes());
            }
            None => out.push(0xFB),
        }
    }
    out
}

async fn send(socket: &mut TcpStream, sequence: &mut u8, payload: &[u8]) {
    write_packet(socket, sequence, payload).await.expect("sent");
}

async fn result_set(
    socket: &mut TcpStream,
    sequence: &mut u8,
    behaviour: &Behaviour,
    columns: &[(&str, u8)],
    rows: &[Vec<Option<&str>>],
) {
    let mut count = Vec::new();
    put_lenenc(&mut count, columns.len() as u64);
    send(socket, sequence, &count).await;
    for (name, kind) in columns {
        send(socket, sequence, &column(name, *kind)).await;
    }
    if behaviour.old_eof {
        send(socket, sequence, &[0xFE, 0, 0, 2, 0]).await;
    }
    for values in rows {
        send(socket, sequence, &row(values)).await;
    }
    if behaviour.old_eof {
        send(socket, sequence, &[0xFE, 0, 0, 2, 0]).await;
    } else {
        send(socket, sequence, &ok_packet(0, 2, 0xFE)).await;
    }
}

async fn serve(mut socket: TcpStream, behaviour: Behaviour) {
    let mut sequence = 0u8;
    send(&mut socket, &mut sequence, &greeting(&behaviour)).await;
    let Ok(response) = read_packet(&mut socket, &mut sequence).await else { return };
    let mut reader = Reader::new(&response);
    let caps = reader.u32().unwrap();
    assert_ne!(caps & capability::SSL, capability::SSL, "no TLS in the stand-in");
    let _ = reader.take(4 + 1 + 23);
    let user = String::from_utf8_lossy(reader.nul()).into_owned();
    let answer = reader.lenenc_bytes().unwrap().unwrap_or_default().to_vec();
    let database =
        if caps & capability::CONNECT_WITH_DB != 0 { reader.nul().to_vec() } else { Vec::new() };
    let plugin = String::from_utf8_lossy(reader.nul()).into_owned();
    assert_eq!(plugin, behaviour.plugin);
    assert_eq!(database, b"shop");

    let mut signed_in = user == "ot";
    if behaviour.switch_to_native {
        let mut switch = vec![0xFE];
        switch.extend_from_slice(b"mysql_native_password\0");
        switch.extend_from_slice(b"ABCDEFGHIJKLMNOPQRST\0");
        send(&mut socket, &mut sequence, &switch).await;
        let again = read_packet(&mut socket, &mut sequence).await.unwrap();
        let wanted =
            wire::scramble("mysql_native_password", PASSWORD.as_bytes(), b"ABCDEFGHIJKLMNOPQRST");
        signed_in &= Ok(again) == wanted.map_err(|_| ());
    } else if let Some(pem) = &behaviour.full_with_key {
        send(&mut socket, &mut sequence, &[0x01, 0x04]).await;
        let asked = read_packet(&mut socket, &mut sequence).await.unwrap();
        assert_eq!(asked, [0x02], "asks for the key");
        let mut key = vec![0x01];
        key.extend_from_slice(pem.as_bytes());
        send(&mut socket, &mut sequence, &key).await;
        let encrypted = read_packet(&mut socket, &mut sequence).await.unwrap();
        *behaviour.encrypted.lock().unwrap() = encrypted;
    } else {
        let wanted = wire::scramble(behaviour.plugin, PASSWORD.as_bytes(), SEED);
        signed_in &= Ok(answer) == wanted.map_err(|_| ());
        if behaviour.plugin == "caching_sha2_password" {
            send(&mut socket, &mut sequence, &[0x01, 0x03]).await;
        }
    }
    if !signed_in {
        let said = format!("Access denied for user '{user}'@'localhost' (using password: YES)");
        send(&mut socket, &mut sequence, &err_packet(1045, "28000", &said)).await;
        return;
    }
    send(&mut socket, &mut sequence, &ok_packet(0, 2, 0)).await;

    let mut in_transaction = false;
    loop {
        let mut sequence = 0u8;
        let Ok(command) = read_packet(&mut socket, &mut sequence).await else { return };
        match command.first() {
            Some(0x01) => return,
            Some(0x03) => {}
            _ => panic!("an unexpected command"),
        }
        let sql = String::from_utf8_lossy(&command[1..]).into_owned();
        behaviour.seen.lock().unwrap().push(sql.clone());
        let status = if in_transaction { 3 } else { 2 };
        match sql.as_str() {
            "SELECT CONNECTION_ID()" => {
                result_set(
                    &mut socket,
                    &mut sequence,
                    &behaviour,
                    &[("CONNECTION_ID()", 8)],
                    &[vec![Some("42")]],
                )
                .await
            }
            "SELECT * FROM t" => {
                result_set(
                    &mut socket,
                    &mut sequence,
                    &behaviour,
                    &[("id", 3), ("price", 0xf6), ("note", 0xfd), ("at", 0x0c)],
                    &[
                        vec![Some("1"), Some("1.50"), Some("ığ👍"), Some("2026-01-02 03:04:05")],
                        vec![Some("2"), None, Some(""), None],
                        vec![Some("3"), Some("0.00"), Some("x"), None],
                    ],
                )
                .await
            }
            "SHOW DATABASES" => {
                let names = ["information_schema", "b", "shop", "a", "mysql", "sys"];
                let rows: Vec<_> = names.iter().map(|it| vec![Some(*it)]).collect();
                result_set(&mut socket, &mut sequence, &behaviour, &[("Database", 0xfd)], &rows)
                    .await
            }
            "BEGIN" => {
                in_transaction = true;
                send(&mut socket, &mut sequence, &ok_packet(0, 3, 0)).await
            }
            "START TRANSACTION" => {
                in_transaction = true;
                send(&mut socket, &mut sequence, &ok_packet(0, 3, 0)).await
            }
            "COMMIT" | "ROLLBACK" => {
                in_transaction = false;
                send(&mut socket, &mut sequence, &ok_packet(0, 2, 0)).await
            }
            "SELECT @@SESSION.sql_mode" => {
                let rows = [vec![Some("STRICT_TRANS_TABLES,NO_BACKSLASH_ESCAPES")]];
                result_set(&mut socket, &mut sequence, &behaviour, &[("mode", 0xfd)], &rows).await
            }
            "UPDATE t SET a = 1 WHERE id = 1" | "DELETE FROM t WHERE id = 3" => {
                send(&mut socket, &mut sequence, &ok_packet(1, status, 0)).await
            }
            // The same value again: MySQL counts 0 changed.
            "UPDATE t SET a = 1 WHERE id = 2" | "UPDATE t SET a = 1 WHERE id = 9" => {
                send(&mut socket, &mut sequence, &ok_packet(0, status, 0)).await
            }
            "SELECT COUNT(*) FROM t WHERE id = 2" | "SELECT COUNT(*) FROM t WHERE id = 9" => {
                let found = if sql.ends_with('2') { "1" } else { "0" };
                let rows = [vec![Some(found)]];
                result_set(&mut socket, &mut sequence, &behaviour, &[("COUNT(*)", 8)], &rows).await
            }
            users::MYSQL_USERS_SQL => {
                let said = "SELECT command denied to user 'ot'@'localhost' for table 'user'";
                send(&mut socket, &mut sequence, &err_packet(1142, "42000", said)).await
            }
            "CREATE USER 'ann'@'%'" => {
                send(&mut socket, &mut sequence, &ok_packet(0, status, 0)).await
            }
            "UPDATE t SET note = 'y'" => {
                send(&mut socket, &mut sequence, &ok_packet(3, status, 0)).await
            }
            monitor::STATUS_SQL => {
                let rows: Vec<_> =
                    [("Uptime", "75"), ("Threads_connected", "3"), ("Questions", "900")]
                        .iter()
                        .map(|(name, value)| vec![Some(*name), Some(*value)])
                        .collect();
                let columns = [("Variable_name", 0xfd), ("Value", 0xfd)];
                result_set(&mut socket, &mut sequence, &behaviour, &columns, &rows).await
            }
            monitor::VARIABLES_SQL => {
                let columns = [("version", 0xfd), ("max_connections", 8), ("read_only", 8)];
                let rows = [vec![Some("8.4.3"), Some("151"), Some("0")]];
                result_set(&mut socket, &mut sequence, &behaviour, &columns, &rows).await
            }
            monitor::SLOW_SETTINGS_SQL => {
                let columns = [("ps", 8), ("output", 0xfd), ("slow", 8)];
                let rows = [vec![Some("0"), Some("FILE"), Some("0")]];
                result_set(&mut socket, &mut sequence, &behaviour, &columns, &rows).await
            }
            monitor::DATABASE_SIZES_SQL => {
                let columns = [("name", 0xfd), ("bytes", 8)];
                let rows = [vec![Some("shop"), Some("16384")], vec![Some("empty"), Some("0")]];
                result_set(&mut socket, &mut sequence, &behaviour, &columns, &rows).await
            }
            "SET SESSION TRANSACTION READ ONLY" | "KILL QUERY 42" | "KILL 7" => {
                send(&mut socket, &mut sequence, &ok_packet(0, status, 0)).await
            }
            "CALL two()" => {
                // A procedure's result set, then its own OK.
                let mut count = Vec::new();
                put_lenenc(&mut count, 1);
                send(&mut socket, &mut sequence, &count).await;
                send(&mut socket, &mut sequence, &column("n", 8)).await;
                send(&mut socket, &mut sequence, &row(&[Some("7")])).await;
                send(&mut socket, &mut sequence, &ok_packet(0, 2 | 8, 0xFE)).await;
                send(&mut socket, &mut sequence, &ok_packet(0, 2, 0)).await;
            }
            _ => {
                let said = "You have an error in your SQL syntax; check the manual that corresponds to your MySQL server version for the right syntax to use near 'BAD' at line 1";
                send(&mut socket, &mut sequence, &err_packet(1064, "42000", said)).await
            }
        }
    }
}

struct Standin {
    runtime: tokio::runtime::Runtime,
    port: u16,
}

impl Standin {
    fn start(behaviour: Behaviour) -> Standin {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("a port");
        let port = listener.local_addr().unwrap().port();
        runtime.spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, behaviour.clone()));
            }
        });
        Standin { runtime, port }
    }

    fn config(&self) -> MySqlConfig {
        MySqlConfig {
            host: "127.0.0.1".into(),
            port: self.port,
            user: "ot".into(),
            password: Some(Zeroizing::new(PASSWORD.into())),
            database: "shop".into(),
            ssl_mode: SslMode::Disable,
            ca_file: String::new(),
            server_name: None,
            read_only: false,
        }
    }

    fn driver(&self, config: MySqlConfig) -> MySqlDriver {
        MySqlDriver::new(config, self.runtime.handle().clone())
    }
}

fn native() -> Behaviour {
    Behaviour { plugin: "mysql_native_password", ..Behaviour::default() }
}

#[test]
fn rows_come_as_the_server_writes_them() {
    for old_eof in [false, true] {
        let standin = Standin::start(Behaviour { old_eof, ..native() });
        let driver = standin.driver(standin.config());
        block_on(driver.connect()).expect("connected");
        assert_eq!(driver.thread_id(), Some(42));
        let result = block_on(driver.execute("SELECT * FROM t", 2)).expect("rows");
        assert_eq!(result.columns, ["id", "price", "note", "at"]);
        assert_eq!(
            result.types,
            [
                "MYSQL_TYPE_LONG",
                "MYSQL_TYPE_NEWDECIMAL",
                "MYSQL_TYPE_VAR_STRING",
                "MYSQL_TYPE_DATETIME"
            ]
        );
        assert_eq!(
            result.rows,
            vec![
                vec![
                    Some("1".to_string()),
                    Some("1.50".into()),
                    Some("ığ👍".into()),
                    Some("2026-01-02 03:04:05".into())
                ],
                vec![Some("2".into()), None, Some("".into()), None],
            ]
        );
        assert!(result.truncated, "the third row is past the limit");
        assert_eq!(result.affected, None);
        assert_eq!(result.message, None);
        // The connection is still in step after the rows it let go.
        let schemas = block_on(driver.schemas()).expect("schemas");
        assert_eq!(schemas, ["shop", "a", "b"]);
        block_on(driver.close());
    }
}

#[test]
fn a_write_says_what_it_changed_and_the_transaction_is_the_servers_word() {
    let standin = Standin::start(native());
    let driver = standin.driver(standin.config());
    block_on(driver.connect()).expect("connected");
    assert_eq!(driver.in_transaction(), Some(false));
    block_on(driver.execute("BEGIN", 10)).expect("began");
    assert_eq!(driver.in_transaction(), Some(true));
    let result = block_on(driver.execute("UPDATE t SET note = 'y'", 10)).expect("written");
    assert_eq!(result.affected, Some(3));
    assert_eq!(result.message.as_deref(), Some("Done"));
    let called = block_on(driver.execute("CALL two()", 10)).expect("called");
    assert_eq!(called.rows, vec![vec![Some("7".to_string())]]);
    assert_eq!(driver.in_transaction(), Some(false));
}

#[test]
fn an_error_is_the_servers_and_points_into_the_statement() {
    let standin = Standin::start(native());
    let driver = standin.driver(standin.config());
    block_on(driver.connect()).expect("connected");
    let Err(DatabaseError::Failed(said, place)) = block_on(driver.execute("BAD", 10)) else {
        panic!("refused")
    };
    assert!(said.starts_with("You have an error in your SQL syntax"), "{said}");
    assert_eq!(place, Some(0..3));
    // Still connected.
    block_on(driver.execute("SELECT CONNECTION_ID()", 1)).expect("still open");
}

#[test]
fn caching_sha2_signs_in_fast_and_after_a_switch() {
    for behaviour in [
        Behaviour { plugin: "caching_sha2_password", ..Behaviour::default() },
        Behaviour {
            plugin: "caching_sha2_password",
            switch_to_native: true,
            ..Behaviour::default()
        },
    ] {
        let standin = Standin::start(behaviour);
        let driver = standin.driver(standin.config());
        block_on(driver.connect()).expect("connected");
        block_on(driver.execute("SELECT CONNECTION_ID()", 1)).expect("read");
    }
}

#[test]
fn a_wrong_password_is_the_servers_refusal() {
    let standin = Standin::start(native());
    let mut config = standin.config();
    config.password = Some(Zeroizing::new("nope".into()));
    let said = block_on(standin.driver(config).connect()).expect_err("refused").to_string();
    assert!(said.contains("Access denied for user 'ot'"), "{said}");
}

#[test]
fn require_refuses_a_server_without_tls_and_prefer_goes_plain() {
    let standin = Standin::start(Behaviour { no_ssl: true, ..native() });
    let mut config = standin.config();
    config.ssl_mode = SslMode::Require;
    let said = block_on(standin.driver(config.clone()).connect()).expect_err("refused").to_string();
    assert!(said.contains("doesn't speak TLS"), "{said}");
    config.ssl_mode = SslMode::Prefer;
    block_on(standin.driver(config).connect()).expect("plain");
}

#[test]
fn read_only_and_stop_send_their_statements() {
    let behaviour = native();
    let seen = behaviour.seen.clone();
    let standin = Standin::start(behaviour);
    let mut config = standin.config();
    config.read_only = true;
    let driver = standin.driver(config);
    block_on(driver.connect()).expect("connected");
    block_on(driver.cancel_running().expect("can stop")).expect("stopped");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        seen,
        ["SET SESSION TRANSACTION READ ONLY", "SELECT CONNECTION_ID()", "KILL QUERY 42"]
    );
}

/// A throwaway RSA key, made now by openssl (through overterm-platform);
/// `None` without openssl.
fn openssl(folder: &Path, args: &[&str]) -> bool {
    use overterm_platform::process::warden::Guard;
    use overterm_platform::process::{Cancel, Command, Exit, Processes, Run};
    use overterm_platform::{App, Platform};
    let Ok(platform) = Platform::isolated(App::OVERTERM) else { return false };
    let Ok(processes) = Processes::new(Guard::Nobody) else { return false };
    let command =
        Command::new("/usr/bin/openssl", platform.environment()).args(args.iter().copied());
    let command = command.directory(folder);
    processes
        .run(Run::new(command), &Cancel::new())
        .is_ok_and(|finished| finished.exit == Exit::Code(0))
}

#[test]
fn the_full_sign_in_on_a_plain_socket_encrypts_the_password_to_the_servers_key() {
    let folder = tempfile::tempdir().expect("a folder");
    let made = openssl(
        folder.path(),
        &["genpkey", "-algorithm", "RSA", "-pkeyopt", "rsa_keygen_bits:2048", "-out", "key.pem"],
    ) && openssl(
        folder.path(),
        &["pkey", "-in", "key.pem", "-pubout", "-out", "public.pem"],
    );
    if !made {
        eprintln!("no openssl here: the RSA step is skipped");
        return;
    }
    let pem = std::fs::read_to_string(folder.path().join("public.pem")).expect("the key");
    let behaviour = Behaviour {
        plugin: "caching_sha2_password",
        full_with_key: Some(pem),
        ..Behaviour::default()
    };
    let encrypted = behaviour.encrypted.clone();
    let standin = Standin::start(behaviour);
    let driver = standin.driver(standin.config());
    block_on(driver.connect()).expect("connected");
    let encrypted = encrypted.lock().unwrap().clone();
    assert_eq!(encrypted.len(), 256);
    std::fs::write(folder.path().join("sent.bin"), &encrypted).expect("written");
    assert!(openssl(
        folder.path(),
        &[
            "pkeyutl",
            "-decrypt",
            "-inkey",
            "key.pem",
            "-pkeyopt",
            "rsa_padding_mode:oaep",
            "-in",
            "sent.bin",
            "-out",
            "plain.bin",
        ]
    ));
    let plain = std::fs::read(folder.path().join("plain.bin")).expect("decrypted");
    let undone: Vec<u8> = plain.iter().enumerate().map(|(at, b)| b ^ SEED[at % 20]).collect();
    assert_eq!(undone, b"otpass\0");
}

/// The Server page through the stand-in: the overview from SHOW GLOBAL
/// STATUS and the variables (no replica: its statement refused); slow
/// queries said off with performance_schema's fix; sizes with what couldn't
/// be read noted; KILL sent, never for this connection's own thread nor on
/// a read-only connection.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::{MonitorPart, Monitored};
    let behaviour = native();
    let seen = behaviour.seen.clone();
    let standin = Standin::start(behaviour);
    let driver = standin.driver(standin.config());
    block_on(driver.connect()).expect("connected");
    let page = driver.monitoring().expect("MySQL has a page");
    assert_eq!(page.parts().len(), 5);
    assert_eq!(page.parts()[3], MonitorPart::Locks);

    let overview = block_on(page.overview()).unwrap();
    let facts: Vec<_> =
        overview.facts.iter().map(|it| (it.title.as_str(), it.value.as_str())).collect();
    assert_eq!(
        facts,
        [
            ("Version", "8.4.3"),
            ("Uptime", "1 min 15 s"),
            ("Connections", "3 / 151"),
            ("Running", "—"),
            ("Queries", "900"),
            ("Row lock waits", "—")
        ]
    );
    assert!(seen.lock().unwrap().contains(&monitor::REPLICA_SQL.to_string()));

    let Monitored::Unavailable(gap) = block_on(page.slow_queries()).unwrap() else { panic!() };
    assert_eq!(gap, monitor::performance_schema_off(false), "the greeting says MySQL");

    let Monitored::Value(sizes) = block_on(page.sizes()).unwrap() else { panic!() };
    assert_eq!(sizes.databases.len(), 2);
    assert_eq!(sizes.databases[0].size(), "16 KB");
    assert!(sizes.notes[0].starts_with("Tables: You have an error"));
    assert_eq!(sizes.notes.last().map(String::as_str), Some(monitor::MYSQL_SIZES_NOTE));

    block_on(page.stop_session("7", true)).expect("killed");
    assert_eq!(seen.lock().unwrap().last().map(String::as_str), Some("KILL 7"));
    assert_eq!(
        block_on(page.stop_session("42", false)).unwrap_err().to_string(),
        "That is this connection's own session."
    );
    let stops = page.session_stops(&Default::default()).unwrap();
    assert_eq!(stops[0].command, "KILL QUERY ");

    let mut config = standin.config();
    config.read_only = true;
    let reader = standin.driver(config);
    block_on(reader.connect()).expect("connected");
    let before = seen.lock().unwrap().len();
    let refused = block_on(reader.monitoring().unwrap().stop_session("7", true));
    assert!(matches!(refused, Err(DatabaseError::ReadOnly(_))));
    assert_eq!(seen.lock().unwrap().len(), before);
}

fn save(sql: &str, count: Option<&str>) -> EditStatement {
    EditStatement::new(sql.into(), count.map(str::to_string))
}

#[test]
fn a_save_is_one_transaction_and_a_same_value_update_counts_its_key() {
    let behaviour = native();
    let seen = behaviour.seen.clone();
    let standin = Standin::start(behaviour);
    let driver = standin.driver(standin.config());
    block_on(driver.connect()).expect("connected");
    let editing = driver.editing().expect("MySQL edits rows");
    let dialect = block_on(editing.edit_dialect());
    assert!(!dialect.backslash_escapes, "the session's sql_mode says so");
    block_on(editing.apply(vec![
        save("DELETE FROM t WHERE id = 3", None),
        save("UPDATE t SET a = 1 WHERE id = 1", Some("SELECT COUNT(*) FROM t WHERE id = 1")),
        save("UPDATE t SET a = 1 WHERE id = 2", Some("SELECT COUNT(*) FROM t WHERE id = 2")),
    ]))
    .expect("saved");
    let wrong = block_on(editing.apply(vec![save(
        "UPDATE t SET a = 1 WHERE id = 9",
        Some("SELECT COUNT(*) FROM t WHERE id = 9"),
    )]))
    .unwrap_err();
    assert!(wrong.to_string().starts_with("Statement 1 changed 0 rows, not 1"), "{wrong}");
    let seen = seen.lock().unwrap().clone();
    assert_eq!(
        seen[1..],
        [
            "SELECT @@SESSION.sql_mode",
            "START TRANSACTION",
            "DELETE FROM t WHERE id = 3",
            "UPDATE t SET a = 1 WHERE id = 1",
            "UPDATE t SET a = 1 WHERE id = 2",
            "SELECT COUNT(*) FROM t WHERE id = 2",
            "COMMIT",
            "START TRANSACTION",
            "UPDATE t SET a = 1 WHERE id = 9",
            "SELECT COUNT(*) FROM t WHERE id = 9",
            "ROLLBACK",
        ]
    );
    assert_eq!(driver.in_transaction(), Some(false));
}

#[test]
fn users_unreadable_are_a_gap_and_a_read_only_connection_changes_none() {
    let behaviour = native();
    let seen = behaviour.seen.clone();
    let standin = Standin::start(behaviour);
    let driver = standin.driver(standin.config());
    block_on(driver.connect()).expect("connected");
    let manage = driver.user_management().expect("MySQL has users");
    let Monitored::Unavailable(gap) = block_on(manage.users()).unwrap() else { panic!() };
    assert!(gap.reason.starts_with("This user may not read the users' catalog"), "{gap:?}");
    assert_eq!(gap.fix.as_deref(), Some(users::USERS_UNREAD_FIX));
    block_on(manage.run(vec![UserStatement::new("CREATE USER 'ann'@'%'")])).expect("ran");
    assert_eq!(seen.lock().unwrap().last().unwrap(), "CREATE USER 'ann'@'%'");

    let mut config = standin.config();
    config.read_only = true;
    let driver = standin.driver(config);
    block_on(driver.connect()).expect("connected");
    let before = seen.lock().unwrap().len();
    let refused = block_on(driver.editing().unwrap().apply(vec![save("DELETE FROM t", None)]));
    assert_eq!(refused, Err(DatabaseError::ReadOnly("saving the edits".into())));
    let refused = block_on(
        driver.user_management().unwrap().run(vec![UserStatement::new("DROP USER 'ann'@'%'")]),
    );
    assert_eq!(refused, Err(DatabaseError::ReadOnly("changing users".into())));
    assert_eq!(seen.lock().unwrap().len(), before);
}
