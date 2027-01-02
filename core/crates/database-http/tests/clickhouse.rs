//! ClickHouse against a fake HTTP interface.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database::result::DatabaseError;
use overterm_database_http::clickhouse::{self, ClickHouse};
use overterm_net::Net;
use zeroize::Zeroizing;

const ROWS: &str = r#"{"meta":[{"name":"id","type":"UInt64"},{"name":"name","type":"Nullable(String)"},{"name":"ok","type":"Bool"}],
"data":[["1","a",true],["2",null,false],["3","c",true]],"rows":3,"statistics":{"elapsed":0.001,"rows_read":3}}"#;

fn fake() -> Fake {
    Fake::start(|asked| {
        let statement = asked.body.as_str();
        if asked.header("X-ClickHouse-Key") != Some("secret") {
            return Reply::text(
                516,
                "Code: 516. DB::Exception: default: Authentication failed. (AUTHENTICATION_FAILED) (version 24.8.1.1)",
            );
        }
        if statement.starts_with("SELECT name FROM system.databases") {
            return Reply::json(
                200,
                r#"{"meta":[{"name":"name","type":"String"}],"data":[["analytics"],["default"],["shop"]],"rows":3}"#,
            );
        }
        if statement.starts_with("SELECT name, engine FROM system.tables") {
            return Reply::json(
                200,
                r#"{"meta":[{"name":"name"},{"name":"engine"}],"data":[["orders","MergeTree"],["recent","MaterializedView"]]}"#,
            );
        }
        if statement.starts_with("SELECT table, name, type FROM system.columns") {
            return Reply::json(
                200,
                r#"{"meta":[],"data":[["orders","id","UInt64"],["orders","note","Nullable(String)"]]}"#,
            );
        }
        if statement.starts_with("SELECT * FROM nowhere") {
            return Reply::text(
                400,
                "Code: 62. DB::Exception: Syntax error: failed at position 15 ('nowhere') (line 1, col 15): nowhere. Expected one of: token. (SYNTAX_ERROR) (version 24.8.1.1)\n",
            );
        }
        if statement.starts_with("INSERT") {
            return Reply::text(200, "");
        }
        Reply::json(200, ROWS)
    })
}

#[test]
fn statements_are_posted_and_their_rows_read_as_swift_does() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Clickhouse);
    connection.database = "shop".into();
    connection.read_only = true;
    let driver =
        ClickHouse::new(&net, connection, Some(Zeroizing::new("secret".into())), None).unwrap();
    block_on(driver.connect()).unwrap();

    let result = block_on(driver.execute("SELECT * FROM orders", 2)).unwrap();
    assert_eq!(result.columns, ["id", "name", "ok"]);
    assert_eq!(result.types, ["UInt64", "Nullable(String)", "Bool"]);
    assert_eq!(
        result.rows,
        [
            vec![Some("1".into()), Some("a".into()), Some("1".into())],
            vec![Some("2".into()), None, Some("0".into())]
        ]
    );
    assert!(result.truncated);
    assert_eq!(result.message.as_deref(), Some("3 rows read"));
    let asked = fake.last();
    assert_eq!((asked.method.as_str(), asked.route()), ("POST", "/"));
    assert_eq!(asked.header("X-ClickHouse-User"), Some("default"));
    assert_eq!(asked.query("default_format").as_deref(), Some("JSONCompact"));
    assert_eq!(asked.query("database").as_deref(), Some("shop"));
    assert_eq!(asked.query("max_result_rows").as_deref(), Some("3"), "the limit and one");
    assert_eq!(asked.query("result_overflow_mode").as_deref(), Some("break"));
    assert_eq!(asked.query("readonly").as_deref(), Some("1"));
    assert_eq!(asked.query("query_id").map(|it| it.len()), Some(36));

    let written = block_on(driver.execute("INSERT INTO orders VALUES (4)", 10)).unwrap();
    assert_eq!(written.message.as_deref(), Some("Done"));
    assert_eq!(fake.last().query("max_result_rows"), None, "only a read is limited");

    let error = block_on(driver.execute("SELECT * FROM nowhere", 10)).unwrap_err();
    let DatabaseError::Failed(said, place) = error else { panic!() };
    assert_eq!(
        said,
        "Syntax error: failed at position 15 ('nowhere') (line 1, col 15): nowhere. Expected one of: token. (SYNTAX_ERROR)"
    );
    assert_eq!(place, Some(14..21));

    assert_eq!(block_on(driver.schemas()).unwrap(), ["shop", "analytics", "default"]);
    let tables = block_on(driver.tables("shop")).unwrap();
    assert_eq!(
        tables.iter().map(|it| (it.name.as_str(), it.is_view)).collect::<Vec<_>>(),
        [("orders", false), ("recent", true)]
    );
    assert!(fake.last().body.ends_with("WHERE database = 'shop' ORDER BY name"));
    let columns = block_on(driver.columns("shop")).unwrap();
    assert_eq!(
        columns.iter().map(|it| (it.name.as_str(), it.nullable)).collect::<Vec<_>>(),
        [("id", false), ("note", true)]
    );

    let refused = block_on(driver.cancel_running().unwrap()).unwrap_err();
    assert_eq!(refused.to_string(), "Nothing of this connection's is running.");
    block_on(driver.close());
}

#[test]
fn a_refusal_and_an_empty_port_say_why() {
    let fake = fake();
    let net = Net::new().unwrap();
    let driver = ClickHouse::new(&net, fake.connection(Kind::Clickhouse), None, None).unwrap();
    let error = block_on(driver.connect()).unwrap_err();
    assert_eq!(error.to_string(), "default: Authentication failed. (AUTHENTICATION_FAILED)");

    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let mut nobody = fake.connection(Kind::Clickhouse);
    nobody.port = Some(i64::from(listener.local_addr().unwrap().port()));
    drop(listener);
    let place = format!("127.0.0.1:{}", nobody.port.unwrap());
    let driver = ClickHouse::new(&net, nobody, None, None).unwrap();
    assert_eq!(
        block_on(driver.connect()).unwrap_err().to_string(),
        format!("Nothing answers at {place} — is ClickHouse running, and on that port?")
    );

    let mut nowhere = fake.connection(Kind::Clickhouse);
    nowhere.host = "x".repeat(300);
    let said = format!("There's no host {} — check the name.", nowhere.host);
    let driver = ClickHouse::new(&net, nowhere, None, None).unwrap();
    assert_eq!(block_on(driver.connect()).unwrap_err().to_string(), said);
}

#[test]
fn what_is_read_of_answers() {
    assert_eq!(clickhouse::parse(b"", 10).message.as_deref(), Some("Done"));
    assert_eq!(clickhouse::message(""), "ClickHouse refused it.");
    assert_eq!(clickhouse::message("plain"), "plain");
    assert_eq!(clickhouse::kill("a'b"), r"KILL QUERY WHERE query_id = 'a\'b'");
    let big = r#"{"meta":[{"name":"n"}],"data":[[1]],"rows_before_limit_at_least":500}"#;
    assert!(clickhouse::parse(big.as_bytes(), 10).truncated);
}

#[test]
fn tls_to_a_server_that_speaks_none_says_so() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Clickhouse);
    connection.ssl_mode = overterm_database::connection::SslMode::Require;
    let driver = ClickHouse::new(&net, connection, None, Some("db.internal")).unwrap();
    let said = block_on(driver.connect()).unwrap_err().to_string();
    assert!(said.starts_with(&format!("TLS failed with 127.0.0.1:{}: ", fake.port)), "{said}");
}

/// The Server page from the `system` tables, each read marked: the
/// overview; a privilege refused said with its GRANT; no query_log said with
/// its setting; sizes read from their `size` column; KILL QUERY only, never
/// on a read-only connection.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::{MonitorPart, Monitored};
    use overterm_database_http::clickhouse_monitor::MARKER;
    let fake = Fake::start(|asked| {
        let statement = asked.body.as_str();
        let Some(read) = statement.strip_prefix(MARKER) else {
            return if statement.starts_with("KILL QUERY WHERE query_id = 'q-1'") {
                Reply::json(200, r#"{"meta":[{"name":"kill_status"}],"data":[["finished"]]}"#)
            } else {
                Reply::text(400, "Code: 62. DB::Exception: unexpected. (SYNTAX_ERROR)")
            };
        };
        if read.starts_with("SELECT version()") {
            Reply::json(
                200,
                r#"{"meta":[{"name":"version"},{"name":"uptime"},{"name":"running"},{"name":"connections"}],"data":[["24.8.4.13","120","1","3"]]}"#,
            )
        } else if read.contains("system.server_settings") {
            Reply::json(200, r#"{"meta":[{"name":"value"}],"data":[["4096"]]}"#)
        } else if read.contains("FROM system.processes") {
            Reply::text(
                497,
                "Code: 497. DB::Exception: ot: Not enough privileges. To execute this query, it's necessary to have the grant SHOW PROCESSLIST ON *.*. (ACCESS_DENIED) (version 24.8.4.13)",
            )
        } else if read.contains("system.query_log") {
            Reply::text(
                404,
                "Code: 60. DB::Exception: Unknown table expression identifier 'system.query_log'. (UNKNOWN_TABLE) (version 24.8.4.13)",
            )
        } else if read.contains("GROUP BY database ORDER BY") {
            Reply::json(
                200,
                r#"{"meta":[{"name":"name"},{"name":"size"},{"name":"detail"}],"data":[["shop","4096","10 rows, 1 parts"]]}"#,
            )
        } else if read.contains("GROUP BY database, table") {
            Reply::json(
                200,
                r#"{"meta":[{"name":"schema"},{"name":"name"},{"name":"size"}],"data":[]}"#,
            )
        } else if read.contains("data_skipping_indices") {
            Reply::text(404, "Code: 60. DB::Exception: no such table. (UNKNOWN_TABLE)")
        } else {
            Reply::json(500, "{}")
        }
    });
    let net = Net::new().unwrap();
    let connection = fake.connection(Kind::Clickhouse);
    let driver = ClickHouse::new(&net, connection.clone(), None, None).unwrap();
    let page = driver.monitoring().expect("ClickHouse has a page");
    assert_eq!(
        page.parts(),
        [
            MonitorPart::Overview,
            MonitorPart::Activity,
            MonitorPart::SlowQueries,
            MonitorPart::Sizes
        ]
    );
    let overview = block_on(page.overview()).unwrap();
    let connections = overview.facts.iter().find(|it| it.title == "Connections").unwrap();
    assert_eq!(
        (connections.value.as_str(), connections.detail.as_deref()),
        ("3 / 4096", Some("0.1% used"))
    );

    let Monitored::Unavailable(gap) = block_on(page.activity()).unwrap() else { panic!() };
    assert!(
        gap.reason.starts_with("This user can't read system.processes: ot: Not enough privileges")
    );
    assert_eq!(gap.fix.as_deref(), Some("GRANT SHOW PROCESSLIST ON *.* TO <this user>;"));
    let Monitored::Unavailable(gap) = block_on(page.slow_queries()).unwrap() else { panic!() };
    assert!(gap.reason.starts_with("There is no system.query_log"));

    let Monitored::Value(sizes) = block_on(page.sizes()).unwrap() else { panic!() };
    assert_eq!((sizes.databases[0].name.as_str(), sizes.databases[0].bytes), ("shop", 4096));
    assert!(sizes.notes[0].starts_with("Data-skipping indexes: no such table."));

    block_on(page.stop_session("q-1", false)).unwrap();
    assert_eq!(
        block_on(page.stop_session("q-1", true)).unwrap_err().to_string(),
        "ClickHouse ends no session: a query is cancelled (KILL QUERY)."
    );
    let mut read_only = connection;
    read_only.read_only = true;
    let reader = ClickHouse::new(&net, read_only, None, None).unwrap();
    let before = fake.asked().len();
    let refused = block_on(reader.monitoring().unwrap().stop_session("q-1", false));
    assert!(matches!(refused, Err(DatabaseError::ReadOnly(_))));
    assert_eq!(fake.asked().len(), before);
}
