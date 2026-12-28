//! The driver against a real redis-server, as Swift's `RedisDriverTests` run
//! against one on the Mac: `OVERTERM_DB_TESTS=1`, the server on
//! `OVERTERM_REDIS_PORT` (56379) with the password `otpass`. Each test keeps
//! to a database of its own.

use futures::executor::block_on;
use overterm_database::connection::SslMode;
use overterm_database::driver::Driver;
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database_redis::{RedisConfig, RedisDriver};
use zeroize::Zeroizing;

fn wanted() -> bool {
    std::env::var("OVERTERM_DB_TESTS").as_deref() == Ok("1")
}

fn config(database: &str) -> RedisConfig {
    RedisConfig {
        host: "127.0.0.1".into(),
        port: std::env::var("OVERTERM_REDIS_PORT")
            .ok()
            .and_then(|it| it.parse().ok())
            .unwrap_or(56379),
        user: String::new(),
        password: Some(Zeroizing::new("otpass".into())),
        database: database.into(),
        ssl_mode: SslMode::Disable,
        server_name: None,
        read_only: false,
    }
}

struct Server(tokio::runtime::Runtime);

impl Server {
    fn new() -> Server {
        Server(tokio::runtime::Runtime::new().expect("a runtime"))
    }

    fn driver(&self, database: &str) -> RedisDriver {
        let driver = RedisDriver::new(config(database), self.0.handle().clone());
        block_on(driver.connect()).expect("connected");
        driver
    }
}

fn run(driver: &RedisDriver, line: &str) -> QueryResult {
    block_on(driver.execute(line, 100)).unwrap_or_else(|error| panic!("{line}: {error}"))
}

fn rows(result: &QueryResult) -> Vec<Vec<Option<&str>>> {
    result.rows.iter().map(|row| row.iter().map(|it| it.as_deref()).collect()).collect()
}

#[test]
fn commands_and_their_rows() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver("db11");
    run(&driver, "FLUSHDB");
    assert_eq!(run(&driver, "SET greeting \"hello world\"").message.as_deref(), Some("OK"));
    assert_eq!(rows(&run(&driver, "GET greeting")), [[Some("hello world")]]);
    run(&driver, "HSET user:1 name Ada age 36");
    let hash = run(&driver, "HGETALL user:1");
    assert_eq!(hash.columns, ["field", "value"]);
    assert_eq!(rows(&hash), [[Some("name"), Some("Ada")], [Some("age"), Some("36")]]);
    let counted = run(&driver, "INCR visits");
    assert_eq!(
        (counted.columns.as_slice(), counted.types.as_slice()),
        (&["value".to_string()][..], &["integer".to_string()][..])
    );
    assert_eq!(rows(&run(&driver, "GET nowhere")), [[None]]);
    match block_on(driver.execute("HGETALL greeting", 10)) {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.starts_with("WRONGTYPE"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    match block_on(driver.execute("GET \"open", 10)) {
        Err(DatabaseError::Failed(message, _)) => {
            assert_eq!(message, "Couldn't read the command: malformed(\"unbalanced quotes\")")
        }
        other => panic!("{other:?}"),
    }
    match block_on(driver.execute("SUBSCRIBE news", 10)) {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.starts_with("SUBSCRIBE doesn't return"), "{message}")
        }
        other => panic!("{other:?}"),
    }
    run(&driver, "FLUSHDB");
}

#[test]
fn a_keys_value_whatever_its_type() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver("12");
    run(&driver, "FLUSHDB");
    run(&driver, "RPUSH queue a b c");
    run(&driver, "EXPIRE queue 7200");
    let list = run(&driver, "VIEW queue");
    assert_eq!(list.message.as_deref(), Some("list · expires in 2 h"));
    assert_eq!(
        rows(&list),
        [[Some("1"), Some("a")], [Some("2"), Some("b")], [Some("3"), Some("c")]]
    );
    run(&driver, "ZADD scores 1 ada 2 bob");
    let zset = run(&driver, "VIEW scores");
    assert_eq!(zset.message.as_deref(), Some("zset · no expiry"));
    assert_eq!(zset.columns, ["member", "score"]);
    assert_eq!(run(&driver, "VIEW missing").message.as_deref(), Some("No key missing in db12."));
    assert!(block_on(driver.execute("VIEW a b", 1)).is_err());
    run(&driver, "FLUSHDB");
}

#[test]
fn select_moves_the_console_and_the_browser_moves_it_back() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver("13");
    run(&driver, "FLUSHDB");
    run(&driver, "SET here 13");
    run(&driver, "SELECT 14");
    run(&driver, "FLUSHDB");
    run(&driver, "SET there 14");
    // The browser reads database 13 while the console is on 14.
    let keys = block_on(driver.tables("db13")).expect("keys");
    assert_eq!(keys.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["here"]);
    assert_eq!(rows(&run(&driver, "GET there")), [[Some("14")]], "the console is still on 14");
    let schemas = block_on(driver.schemas()).expect("schemas");
    assert!(
        schemas.contains(&"db13".to_string()) && schemas.contains(&"db14".to_string()),
        "{schemas:?}"
    );
    assert!(block_on(driver.columns("db13")).expect("columns").is_empty());
    run(&driver, "FLUSHDB");
    run(&driver, "SELECT 13");
    run(&driver, "FLUSHDB");
}

#[test]
fn a_scan_is_capped() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver("15");
    run(&driver, "FLUSHDB");
    let many: Vec<String> = (0..1200).flat_map(|it| [format!("k{it:04}"), "v".into()]).collect();
    let mut command = vec!["MSET".to_string()];
    command.extend(many);
    block_on(driver.command(command, None)).expect("set");
    let keys = block_on(driver.tables("db15")).expect("keys");
    assert_eq!(keys.len(), overterm_database_redis::KEY_LIMIT);
    assert!(keys.windows(2).all(|it| it[0].name < it[1].name), "sorted");
    run(&driver, "FLUSHDB");
}

#[test]
fn a_wrong_password_is_the_servers_word() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let mut wrong = config("0");
    wrong.password = Some(Zeroizing::new("not-it".into()));
    let driver = RedisDriver::new(wrong, server.0.handle().clone());
    match block_on(driver.connect()) {
        Err(DatabaseError::Failed(message, _)) => assert!(
            message.contains("WRONGPASS") || message.contains("invalid password"),
            "{message}"
        ),
        other => panic!("{other:?}"),
    }
    let mut none = config("0");
    none.password = None;
    let driver = RedisDriver::new(none, server.0.handle().clone());
    match block_on(driver.connect()) {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.starts_with("NOAUTH"), "{message}")
        }
        other => panic!("{other:?}"),
    }
}

/// TLS from the first byte, against the server's TLS port when
/// `OVERTERM_REDIS_TLS_PORT` names one (its certificate a test CA's):
/// Require encrypts and takes it, Verify Full checks it against the
/// system's certificates and refuses it, and Require against the plain
/// port fails rather than sending in the clear.
#[test]
fn tls_from_the_first_byte() {
    if !wanted() {
        return;
    }
    let Some(port) = std::env::var("OVERTERM_REDIS_TLS_PORT").ok().and_then(|it| it.parse().ok())
    else {
        return;
    };
    let server = Server::new();
    let mut require = config("5");
    require.port = port;
    require.ssl_mode = SslMode::Require;
    let driver = RedisDriver::new(require.clone(), server.0.handle().clone());
    block_on(driver.connect()).expect("connected over TLS");
    run(&driver, "SET over_tls yes");
    assert_eq!(rows(&run(&driver, "GET over_tls")), [[Some("yes")]]);
    run(&driver, "FLUSHDB");
    let mut verify = require.clone();
    verify.ssl_mode = SslMode::VerifyFull;
    let driver = RedisDriver::new(verify, server.0.handle().clone());
    assert!(
        matches!(block_on(driver.connect()), Err(DatabaseError::Failed(ref message, _)) if message.starts_with("TLS failed")),
        "the test CA isn't the system's"
    );
    let mut plain = config("5");
    plain.ssl_mode = SslMode::Require;
    let driver = RedisDriver::new(plain, server.0.handle().clone());
    assert!(
        matches!(block_on(driver.connect()), Err(DatabaseError::Failed(..))),
        "a plain port refuses TLS"
    );
}
