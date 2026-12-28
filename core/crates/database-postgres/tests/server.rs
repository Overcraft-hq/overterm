//! The driver against a real PostgreSQL: the test servers'
//! (`Scripts/database-test-servers.sh`, `ot-pg` on :55432, `ot` / `otpass`,
//! database `shop`). Run with `OVERTERM_DB_TESTS=1`; without it every test
//! passes by doing nothing, as Swift's `DatabaseDriverTests` do.
//! `OVERTERM_PG_PORT` names another port for a server started by hand.

use std::sync::Arc;
use std::time::Duration;

use futures::executor::block_on;
use overterm_database::connection::{Kind, SslMode};
use overterm_database::driver::Driver;
use overterm_database::result::{DatabaseError, QueryResult};
use overterm_database::sql;
use overterm_database_postgres::{PostgresConfig, PostgresDriver};
use zeroize::Zeroizing;

fn wanted() -> bool {
    std::env::var("OVERTERM_DB_TESTS").as_deref() == Ok("1")
}

fn config() -> PostgresConfig {
    PostgresConfig {
        kind: Kind::Postgres,
        host: "127.0.0.1".into(),
        port: std::env::var("OVERTERM_PG_PORT")
            .ok()
            .and_then(|it| it.parse().ok())
            .unwrap_or(55432),
        user: "ot".into(),
        password: Some(Zeroizing::new("otpass".into())),
        database: "shop".into(),
        ssl_mode: SslMode::Disable,
        ca_file: String::new(),
        server_name: None,
        read_only: false,
    }
}

struct Server {
    runtime: tokio::runtime::Runtime,
}

impl Server {
    fn new() -> Server {
        Server { runtime: tokio::runtime::Runtime::new().expect("a runtime") }
    }

    fn driver(&self, config: PostgresConfig) -> PostgresDriver {
        let driver = PostgresDriver::new(config, self.runtime.handle().clone());
        block_on(driver.connect()).expect("connected");
        driver
    }
}

fn run(driver: &PostgresDriver, sql: &str) -> QueryResult {
    block_on(driver.execute(sql, 100)).unwrap_or_else(|error| panic!("{sql}: {error}"))
}

fn texts(result: &QueryResult, row: usize) -> Vec<Option<&str>> {
    result.rows[row].iter().map(|it| it.as_deref()).collect()
}

#[test]
fn values_as_the_server_writes_them() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver(config());
    run(&driver, "DROP TABLE IF EXISTS ot_values");
    let made = run(
        &driver,
        "CREATE TABLE ot_values (id int PRIMARY KEY, price numeric(10,2), ratio float8, ok bool, note text, at timestamptz, doc jsonb, key uuid, data bytea, tags int[])",
    );
    assert_eq!(made.message.as_deref(), Some("Done"));
    run(
        &driver,
        "SET TIME ZONE 'UTC'; INSERT INTO ot_values VALUES (1, 1.50, 3.0, true, 'ığ👍', '2026-01-02 03:04:05+00', '{\"b\": 1, \"a\": [2]}', 'a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11', '\\x00ff', '{1,2}'), (2, NULL, 1e20, false, '', NULL, NULL, NULL, NULL, '{}')",
    );
    let result = run(&driver, "SELECT * FROM ot_values ORDER BY id");
    assert_eq!(
        result.columns,
        ["id", "price", "ratio", "ok", "note", "at", "doc", "key", "data", "tags"]
    );
    assert_eq!(
        result.types,
        [
            "INTEGER",
            "NUMERIC",
            "DOUBLE PRECISION",
            "BOOLEAN",
            "TEXT",
            "TIMESTAMPTZ",
            "JSONB",
            "UUID",
            "BYTEA",
            "INTEGER[]"
        ]
    );
    assert_eq!(
        texts(&result, 0),
        [
            Some("1"),
            Some("1.50"),
            Some("3"),
            Some("t"),
            Some("ığ👍"),
            Some("2026-01-02 03:04:05+00"),
            Some("{\"a\": [2], \"b\": 1}"),
            Some("a0eebc99-9c0b-4ef8-bb6d-6bb9bd380a11"),
            Some("\\x00ff"),
            Some("{1,2}")
        ]
    );
    assert_eq!(
        texts(&result, 1),
        [Some("2"), None, Some("1e+20"), Some("f"), Some(""), None, None, None, None, Some("{}")]
    );
    run(&driver, "DROP TABLE ot_values");
}

#[test]
fn an_empty_read_still_has_its_columns() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver(config());
    let result = run(&driver, "SELECT 1 AS one, 'x'::text AS two WHERE false");
    assert_eq!(result.columns, ["one", "two"]);
    assert_eq!(
        result.types,
        ["integer", "text"],
        "a temporary view's attributes, as Swift reads them"
    );
    assert!(result.rows.is_empty());
    assert_eq!(result.message, None);
}

#[test]
fn rows_past_the_limit_are_said() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver(config());
    let result = block_on(driver.execute("SELECT generate_series(1, 50)", 10)).expect("ran");
    assert_eq!(result.rows.len(), 10);
    assert!(result.truncated);
}

#[test]
fn an_error_says_where() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver(config());
    let statement = "SELECT 'ığ👍',\r\n  nope FROM pg_class";
    match block_on(driver.execute(statement, 1)) {
        Err(DatabaseError::Failed(message, place)) => {
            assert!(message.starts_with("column \"nope\" does not exist"), "{message}");
            assert_eq!(place.map(|it| sql::substring(statement, &it)).as_deref(), Some("nope"));
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(run(&driver, "SELECT 1").rows, [[Some("1".to_string())]], "the connection goes on");
}

#[test]
fn a_wrong_password_is_the_servers_word() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let mut wrong = config();
    wrong.password = Some(Zeroizing::new("not-it".into()));
    let driver = PostgresDriver::new(wrong, server.runtime.handle().clone());
    match block_on(driver.connect()) {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.contains("password authentication failed"), "{message}")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_read_only_connection_refuses_a_write() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let mut reading = config();
    reading.read_only = true;
    let driver = server.driver(reading);
    match block_on(driver.execute("CREATE TABLE ot_never (x int)", 1)) {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.contains("read-only transaction"), "{message}")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn the_catalog() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver(config());
    run(&driver, "DROP SCHEMA IF EXISTS ot_catalog CASCADE; CREATE SCHEMA ot_catalog");
    run(
        &driver,
        "CREATE TABLE ot_catalog.orders (id int NOT NULL, note text); CREATE VIEW ot_catalog.totals AS SELECT id FROM ot_catalog.orders",
    );
    let schemas = block_on(driver.schemas()).expect("schemas");
    assert_eq!(schemas.first().map(String::as_str), Some("public"));
    assert!(schemas.contains(&"ot_catalog".to_string()));
    let tables = block_on(driver.tables("ot_catalog")).expect("tables");
    assert_eq!(
        tables.iter().map(|it| (it.name.as_str(), it.is_view)).collect::<Vec<_>>(),
        [("orders", false), ("totals", true)]
    );
    let columns = block_on(driver.columns("ot_catalog")).expect("columns");
    let seen: Vec<_> = columns
        .iter()
        .map(|it| (it.table.as_str(), it.name.as_str(), it.kind.as_str(), it.nullable))
        .collect();
    assert_eq!(
        seen,
        [
            ("orders", "id", "integer", false),
            ("orders", "note", "text", true),
            ("totals", "id", "integer", true)
        ]
    );
    run(&driver, "DROP SCHEMA ot_catalog CASCADE");
}

#[test]
fn a_transaction_is_the_servers_word() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver(config());
    assert_eq!(driver.in_transaction(), Some(false));
    run(&driver, "BEGIN");
    assert_eq!(driver.in_transaction(), Some(true));
    let _ = block_on(driver.execute("SELECT nope", 1));
    assert_eq!(driver.in_transaction(), Some(true), "a failed transaction is still open");
    run(&driver, "ROLLBACK");
    assert_eq!(driver.in_transaction(), Some(false));
}

#[test]
fn a_running_statement_is_cancelled_from_another_connection() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = Arc::new(server.driver(config()));
    assert!(driver.backend_pid().is_some());
    let running = {
        let driver = driver.clone();
        std::thread::spawn(move || block_on(driver.execute("SELECT pg_sleep(30)", 1)))
    };
    std::thread::sleep(Duration::from_millis(500));
    block_on(driver.cancel_running().expect("it can")).expect("cancelled");
    match running.join().expect("joined") {
        Err(DatabaseError::Failed(message, _)) => {
            assert!(message.contains("canceling statement due to user request"), "{message}")
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn tls_as_libpq_has_it() {
    if !wanted() {
        return;
    }
    let server = Server::new();
    let mut prefer = config();
    prefer.ssl_mode = SslMode::Prefer;
    let driver = server.driver(prefer);
    assert_eq!(run(&driver, "SELECT 1").rows.len(), 1, "Prefer connects, with TLS or without");
    let mut require = config();
    require.ssl_mode = SslMode::Require;
    let driver = PostgresDriver::new(require, server.runtime.handle().clone());
    let said = block_on(driver.connect());
    let ssl = run(&server.driver(config()), "SHOW ssl").rows[0][0].clone();
    if ssl.as_deref() == Some("off") {
        assert!(
            matches!(said, Err(DatabaseError::Failed(ref message, _)) if message.contains("doesn't speak TLS")),
            "{said:?}"
        );
    } else {
        assert_eq!(said, Ok(()));
        assert_eq!(
            run(&driver, "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()").rows,
            [[Some("t".to_string())]]
        );
    }
}

/// Verify Full against a private CA's bundle: the test server's own CA,
/// when `OVERTERM_PG_CA` names it; the system's certificates refuse it.
#[test]
fn verify_full_checks_the_certificate() {
    if !wanted() {
        return;
    }
    let Ok(ca) = std::env::var("OVERTERM_PG_CA") else { return };
    let server = Server::new();
    let mut verified = config();
    verified.ssl_mode = SslMode::VerifyFull;
    verified.ca_file = ca;
    let driver = server.driver(verified.clone());
    assert_eq!(
        run(&driver, "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()").rows,
        [[Some("t".to_string())]]
    );
    let mut system = verified;
    system.ca_file = String::new();
    let refused = PostgresDriver::new(system, server.runtime.handle().clone());
    assert!(
        matches!(block_on(refused.connect()), Err(DatabaseError::Failed(ref message, _)) if message.starts_with("TLS failed"))
    );
}

/// The Server page against the real server: its overview, this
/// connection's own session among the others (never stopped from here),
/// pg_stat_statements' absence said with its fix, `shop` in Sizes.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::{MonitorPart, Monitored};
    if !wanted() {
        return;
    }
    let server = Server::new();
    let driver = server.driver(config());
    let page = driver.monitoring().expect("PostgreSQL has a page");
    assert_eq!(page.parts().len(), 5);
    assert_eq!(page.parts()[0], MonitorPart::Overview);
    let overview = block_on(page.overview()).unwrap();
    assert_eq!(overview.facts[0].title, "Version");
    assert!(overview.facts.iter().any(|it| it.title == "Connections"));
    assert!(overview.measures.iter().any(|it| it.name == "Transactions/s" && it.cumulative));
    let Monitored::Value(sessions) = block_on(page.activity()).unwrap() else { panic!() };
    let own = sessions.iter().find(|it| it.is_own).expect("this connection's own session");
    assert_eq!(Some(own.id.parse::<i64>().unwrap()), driver.backend_pid());
    // The client's address as a host, never inet's text with its mask
    // ("127.0.0.1/32").
    assert_eq!(own.client.as_deref(), Some("127.0.0.1"));
    assert_eq!(
        block_on(page.stop_session(&own.id, false)).unwrap_err().to_string(),
        "That is this connection's own session."
    );
    match block_on(page.slow_queries()).unwrap() {
        Monitored::Value(_) => {}
        Monitored::Unavailable(gap) => assert!(gap.reason.starts_with("pg_stat_statements")),
    }
    let Monitored::Value(_) = block_on(page.locks()).unwrap() else { panic!() };
    let Monitored::Value(sizes) = block_on(page.sizes()).unwrap() else { panic!() };
    assert!(sizes.databases.iter().any(|it| it.name == "shop" && it.bytes > 0), "{sizes:?}");
}
