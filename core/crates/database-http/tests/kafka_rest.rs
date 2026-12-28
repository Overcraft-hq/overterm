//! Kafka Connect and ksqlDB against fake REST APIs.

mod common;

use std::time::{Duration, Instant};

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database::result::DatabaseError;
use overterm_database_http::connect::KafkaConnect;
use overterm_database_http::ksql::KsqlDb;
use overterm_net::Net;
use serde_json::Value;

const CONNECTORS: &str = r#"{"orders-sink":{"status":{"name":"orders-sink","connector":{"state":"RUNNING","worker_id":"w:8083"},"tasks":[{"id":0,"state":"RUNNING","worker_id":"w:8083"},{"id":1,"state":"FAILED","worker_id":"w:8083","trace":"org.apache.kafka.connect.errors.ConnectException: boom\n\tat x"}],"type":"sink"},"info":{"name":"orders-sink","config":{"connector.class":"FileStreamSink","tasks.max":"2"},"tasks":[],"type":"sink"}}}"#;

fn connect_fake() -> Fake {
    Fake::start(|asked| match (asked.method.as_str(), asked.route()) {
        ("GET", "/") => {
            Reply::json(200, r#"{"version":"3.9.0","commit":"abc","kafka_cluster_id":"k"}"#)
        }
        ("GET", "/connectors") => Reply::json(200, CONNECTORS),
        ("GET", "/connectors/orders-sink/config") => Reply::json(
            200,
            r#"{"connector.class":"FileStreamSink","tasks.max":"2","file":"/tmp/out"}"#,
        ),
        ("PUT", "/connectors/orders-sink/config") => Reply::json(200, "{}"),
        ("PUT", "/connectors/orders-sink/pause") => Reply::text(202, ""),
        ("POST", "/connectors") => Reply::json(201, r#"{"name":"new","config":{},"tasks":[]}"#),
        _ => Reply::json(404, r#"{"error_code":404,"message":"Connector nothing not found"}"#),
    })
}

#[test]
fn connectors_are_read_and_changed_through_connects_api() {
    let fake = connect_fake();
    let net = Net::new().unwrap();
    let driver = KafkaConnect::new(&net, fake.connection(Kind::KafkaConnect), None, None).unwrap();
    block_on(driver.connect()).unwrap();

    let all = block_on(driver.execute("CONNECTORS", 100)).unwrap();
    assert_eq!(
        all.message.as_deref(),
        Some("1 connector, 1 with a failure — STATUS shows its trace.")
    );
    let asked = fake.last();
    assert!(asked.path.contains("expand=status&expand=info"), "{}", asked.path);

    let changed =
        block_on(driver.execute("UPDATE orders-sink {\"tasks.max\": \"4\"}", 10)).unwrap();
    assert_eq!(
        changed.message.as_deref(),
        Some("Changed 1 key of orders-sink's config, the rest kept; its tasks restart with it.")
    );
    let put = fake.last();
    assert_eq!((put.method.as_str(), put.route()), ("PUT", "/connectors/orders-sink/config"));
    let body: Value = serde_json::from_str(&put.body).unwrap();
    assert_eq!(body["tasks.max"], "4");
    assert_eq!(body["file"], "/tmp/out", "the rest kept");

    let same = block_on(driver.execute("UPDATE orders-sink {\"tasks.max\": \"2\"}", 10)).unwrap();
    assert!(same.message.unwrap().starts_with("Nothing changes"));
    assert_eq!(fake.last().method, "GET", "nothing was sent");

    let paused = block_on(driver.execute("PAUSE orders-sink", 10)).unwrap();
    assert_eq!(
        paused.message.as_deref(),
        Some("Pausing orders-sink: its tasks stop until RESUME.")
    );
    let missing = block_on(driver.execute("RESUME nothing", 10)).unwrap_err();
    assert_eq!(missing.to_string(), "There's no connector nothing.");

    let tables = block_on(driver.tables("connectors")).unwrap();
    assert_eq!(tables[0].name, "orders-sink");
    let tasks = block_on(driver.columns("connectors")).unwrap();
    let tasks: Vec<(&str, &str)> =
        tasks.iter().map(|it| (it.name.as_str(), it.kind.as_str())).collect();
    assert_eq!(tasks, [("task 0", "RUNNING · w:8083"), ("task 1", "FAILED · w:8083")]);
}

#[test]
fn connect_refuses_a_write_on_a_read_only_connection_and_ksqldb_is_not_connect() {
    let fake = Fake::start(|_| Reply::json(200, r#"{"version":"0.29.0"}"#));
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::KafkaConnect);
    connection.read_only = true;
    let driver = KafkaConnect::new(&net, connection, None, None).unwrap();
    let error = block_on(driver.execute("DELETE orders-sink", 10)).unwrap_err();
    assert!(matches!(error, DatabaseError::ReadOnly(_)), "{error:?}");
    assert!(fake.asked().is_empty());
    let said = block_on(driver.connect()).unwrap_err().to_string();
    assert_eq!(said, format!("127.0.0.1:{} answers, but not as Kafka Connect does.", fake.port));
}

const SHOW_STREAMS: &str = r#"[{"@type":"streams","statementText":"SHOW STREAMS;","streams":[{"type":"STREAM","name":"PAGEVIEWS","topic":"pageviews","keyFormat":"KAFKA","valueFormat":"JSON","isWindowed":false}],"warnings":[]}]"#;
const HEADER: &str =
    "[{\"header\":{\"queryId\":\"q1\",\"schema\":\"`ID` STRING, `N` INTEGER\"}},\n";

fn ksql_fake() -> Fake {
    Fake::start(|asked| {
        let body: Value = serde_json::from_str(&asked.body).unwrap_or_default();
        let statement = body["ksql"].as_str().unwrap_or_default().to_owned();
        match asked.route() {
            "/info" => Reply::json(
                200,
                r#"{"KsqlServerInfo":{"version":"0.29.0","serverStatus":"RUNNING"}}"#,
            ),
            "/ksql" if statement.starts_with("SHOW STREAMS") => Reply::json(200, SHOW_STREAMS),
            "/ksql" => Reply::json(
                400,
                r#"{"@type":"statement_error","error_code":40001,"message":"line 1:1: mismatched input"}"#,
            ),
            "/query" if statement.contains("EMIT CHANGES") => Reply::held(
                200,
                format!("{HEADER}{{\"row\":{{\"columns\":[\"a\",1]}}}},\n"),
                Duration::from_secs(5),
            ),
            "/query" => Reply::text(
                200,
                format!(
                    "{HEADER}{{\"row\":{{\"columns\":[\"a\",1]}}}},\n{{\"row\":{{\"columns\":[\"b\",2]}}}}]\n"
                ),
            ),
            _ => Reply::json(404, "{}"),
        }
    })
}

#[test]
fn ksqldb_runs_statements_and_reads_queries_a_line_at_a_time() {
    let fake = ksql_fake();
    let net = Net::new().unwrap();
    let driver = KsqlDb::new(&net, fake.connection(Kind::Ksqldb), None, None).unwrap();
    block_on(driver.connect()).unwrap();
    assert_eq!(fake.last().header("Accept"), Some("application/vnd.ksql.v1+json"));

    let pull = block_on(driver.execute("SELECT * FROM T WHERE ID = 'a';", 100)).unwrap();
    assert_eq!(pull.columns, ["ID", "N"]);
    assert_eq!(
        pull.rows,
        [vec![Some("a".into()), Some("1".into())], vec![Some("b".into()), Some("2".into())]]
    );
    let body: Value = serde_json::from_str(&fake.last().body).unwrap();
    assert_eq!(body["ksql"], "SELECT * FROM T WHERE ID = 'a';");

    let limited = block_on(driver.execute("SELECT * FROM T;", 1)).unwrap();
    assert!(limited.truncated);

    driver.set_push_window(Duration::from_millis(300));
    let started = Instant::now();
    let push = block_on(driver.execute("SELECT * FROM S EMIT CHANGES;", 100)).unwrap();
    assert!(
        started.elapsed() < Duration::from_secs(4),
        "closed at the window, not the server's end"
    );
    assert_eq!(push.rows.len(), 1);
    assert_eq!(
        push.message.as_deref(),
        Some(
            "1 row in 0 s — a push query runs until stopped; it is closed now (LIMIT n ends it sooner)."
        )
    );

    let error = block_on(driver.execute("CREATE STREAM;", 10)).unwrap_err();
    assert_eq!(error.to_string(), "line 1:1: mismatched input");
    let tables = block_on(driver.tables("streams")).unwrap();
    assert_eq!(tables.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["PAGEVIEWS"]);
}

#[test]
fn ksqldb_refuses_a_write_on_a_read_only_connection() {
    let fake = ksql_fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Ksqldb);
    connection.read_only = true;
    let driver = KsqlDb::new(&net, connection, None, None).unwrap();
    let error = block_on(driver.execute("DROP STREAM S;", 10)).unwrap_err();
    assert!(matches!(error, DatabaseError::ReadOnly(_)), "{error:?}");
    assert!(fake.asked().is_empty());
}
