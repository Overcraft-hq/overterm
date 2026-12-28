//! RabbitMQ against a fake management API.

mod common;

use common::{Fake, Reply};
use futures::executor::block_on;
use overterm_database::connection::Kind;
use overterm_database::driver::Driver;
use overterm_database::result::DatabaseError;
use overterm_database_http::rabbit::RabbitMq;
use overterm_net::Net;
use serde_json::Value;
use zeroize::Zeroizing;

const MESSAGE: &str = r#"[{"payload_bytes":5,"redelivered":false,"exchange":"","routing_key":"jobs","message_count":4,"properties":{},"payload":"hello","payload_encoding":"string"}]"#;

fn fake() -> Fake {
    Fake::start(|asked| match (asked.method.as_str(), asked.route()) {
        (_, "/api/overview") => Reply::json(200, r#"{"rabbitmq_version":"4.0.5"}"#),
        (_, "/api/vhosts") => Reply::json(200, r#"[{"name":"/"},{"name":"staging"}]"#),
        (_, "/api/vhosts/staging") => Reply::json(200, r#"{"name":"staging"}"#),
        (_, "/api/vhosts/nowhere") => {
            Reply::json(404, r#"{"error":"Object Not Found","reason":"Not Found"}"#)
        }
        ("GET", "/api/queues/%2F/jobs") => Reply::json(200, r#"{"type":"quorum"}"#),
        ("POST", "/api/queues/%2F/jobs/get") => Reply::json(200, MESSAGE),
        ("DELETE", "/api/queues/%2F/jobs/contents") => Reply::text(204, ""),
        ("POST", "/api/exchanges/%2F/amq.default/publish") => {
            Reply::json(200, r#"{"routed":true}"#)
        }
        ("GET", "/api/queues/%2F") => Reply::json(
            200,
            r#"[{"name":"jobs","type":"quorum","messages_ready":4,"messages_unacknowledged":0,"consumers":1,"state":"running"}]"#,
        ),
        ("GET", "/api/exchanges/%2F") => Reply::json(
            200,
            r#"[{"name":"","type":"direct","internal":false},{"name":"events","type":"topic","internal":true}]"#,
        ),
        ("GET", "/api/bindings/%2F") => Reply::json(
            200,
            r#"[{"source":"events","destination":"jobs","destination_type":"queue","routing_key":"job.*"}]"#,
        ),
        _ => Reply::json(404, r#"{"error":"Object Not Found","reason":"Not Found"}"#),
    })
}

#[test]
fn commands_go_to_the_management_api() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Rabbitmq);
    connection.user = "guest".into();
    let driver =
        RabbitMq::new(&net, connection, Some(Zeroizing::new("guest".into())), None).unwrap();
    block_on(driver.connect()).unwrap();
    assert_eq!(fake.last().header("Authorization"), Some("Basic Z3Vlc3Q6Z3Vlc3Q="));

    let peeked = block_on(driver.execute("PEEK jobs 3", 100)).unwrap();
    assert_eq!(peeked.rows.len(), 1);
    let said = peeked.message.unwrap();
    assert!(
        said.starts_with(
            "Read 1 of 5 ready messages — put back, marked redelivered. On a quorum queue"
        ),
        "{said}"
    );
    let body: Value = serde_json::from_str(&fake.last().body).unwrap();
    assert_eq!(
        (body["count"].as_i64(), body["ackmode"].as_str()),
        (Some(3), Some("reject_requeue_true"))
    );

    let published = block_on(driver.execute("PUBLISH amq.default jobs hello there", 10)).unwrap();
    assert_eq!(published.message.as_deref(), Some("Published to amq.default with key jobs."));
    assert_eq!(published.affected, Some(1));
    let body: Value = serde_json::from_str(&fake.last().body).unwrap();
    assert_eq!(body["payload"], "hello there");

    let purged = block_on(driver.execute("PURGE jobs", 10)).unwrap();
    assert_eq!(purged.message.as_deref(), Some("Purged jobs: its ready messages are deleted."));

    let missing = block_on(driver.execute("PEEK nothing", 10)).unwrap_err();
    assert_eq!(missing.to_string(), "There's no queue nothing in vhost /.");
    assert_eq!(
        block_on(driver.execute("USE nowhere", 10)).unwrap_err().to_string(),
        "There's no vhost nowhere."
    );

    assert_eq!(block_on(driver.schemas()).unwrap(), ["/", "staging"]);
    let tables = block_on(driver.tables("/")).unwrap();
    let names: Vec<(&str, Option<&str>)> =
        tables.iter().map(|it| (it.name.as_str(), it.detail.as_deref())).collect();
    assert_eq!(names[0].0, "jobs");
    assert_eq!(
        &names[1..],
        [("exchange:amq.default", Some("direct")), ("exchange:events", Some("topic · internal"))]
    );
    let columns = block_on(driver.columns("/")).unwrap();
    assert!(!columns.is_empty());

    block_on(driver.execute("USE staging", 10)).unwrap();
    assert_eq!(driver.vhost(), "staging");
}

#[test]
fn a_read_only_connection_refuses_and_the_amqp_port_and_a_missing_plugin_say_so() {
    let fake = fake();
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Rabbitmq);
    connection.read_only = true;
    let driver = RabbitMq::new(&net, connection.clone(), None, None).unwrap();
    let error = block_on(driver.execute("PURGE jobs", 10)).unwrap_err();
    assert!(matches!(error, DatabaseError::ReadOnly(_)), "{error:?}");
    assert!(fake.asked().is_empty());

    let nothing = Fake::start(|_| Reply::text(404, ""));
    let driver = RabbitMq::new(&net, nothing.connection(Kind::Rabbitmq), None, None).unwrap();
    let said = block_on(driver.connect()).unwrap_err().to_string();
    assert!(
        said.starts_with(&format!(
            "No management API at 127.0.0.1:{} — is the management plugin on",
            nothing.port
        )),
        "{said}"
    );
    assert_eq!(
        nothing.last().header("Authorization"),
        Some("Basic Og=="),
        "always Basic, as Swift's"
    );
}

/// The Server page through the management API: the overview with the nodes
/// (or a note when this user may not read them), connections as sessions,
/// queues by size; a connection closed by DELETE, never on a read-only one.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::{MonitorPart, Monitored};
    let nodes_allowed = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
    let allowed = nodes_allowed.clone();
    let fake = Fake::start(move |asked| match (asked.method.as_str(), asked.route()) {
        (_, "/api/overview") => Reply::json(
            200,
            r#"{"rabbitmq_version":"4.0.5","object_totals":{"connections":1,"channels":2,"queues":1,"consumers":0}}"#,
        ),
        (_, "/api/nodes") if allowed.load(std::sync::atomic::Ordering::SeqCst) => {
            Reply::json(200, r#"[{"name":"rabbit@one","running":true,"fd_used":3,"fd_total":10}]"#)
        }
        (_, "/api/nodes") => Reply::json(403, r#"{"error":"not_authorised"}"#),
        ("GET", "/api/connections") => Reply::json(
            200,
            r#"[{"name":"a -> b","user":"guest","vhost":"/","state":"running","channels":2}]"#,
        ),
        ("GET", "/api/channels") => Reply::json(500, "{}"),
        ("GET", "/api/queues") => {
            Reply::json(200, r#"[{"name":"jobs","vhost":"/","messages":3,"message_bytes":2048}]"#)
        }
        ("DELETE", "/api/connections/a%20-%3E%20b") => Reply::text(204, ""),
        _ => Reply::json(404, r#"{"error":"Object Not Found","reason":"Not Found"}"#),
    });
    let net = Net::new().unwrap();
    let mut connection = fake.connection(Kind::Rabbitmq);
    connection.user = "guest".into();
    let password = || Some(Zeroizing::new("guest".into()));
    let driver = RabbitMq::new(&net, connection.clone(), password(), None).unwrap();
    let page = driver.monitoring().expect("RabbitMQ has a page");
    assert_eq!(page.parts(), [MonitorPart::Overview, MonitorPart::Activity, MonitorPart::Sizes]);

    let overview = block_on(page.overview()).unwrap();
    let titles: Vec<_> = overview.facts.iter().map(|it| it.title.as_str()).collect();
    assert_eq!(titles, ["RabbitMQ", "Connections", "Queues", "File descriptors · one"]);
    assert!(fake.asked().iter().any(|it| it.route() == "/api/nodes"));
    nodes_allowed.store(false, std::sync::atomic::Ordering::SeqCst);
    let overview = block_on(page.overview()).unwrap();
    assert_eq!(overview.facts.len(), 3);
    assert!(overview.notes[0].starts_with("The nodes (memory, disk, file descriptors, alarms)"));

    let Monitored::Value(sessions) = block_on(page.activity()).unwrap() else { panic!() };
    assert_eq!(sessions.len(), 1, "the channels' failure leaves the connections");
    assert_eq!(sessions[0].statement.as_deref(), Some("2 channels"));
    let asked = fake.asked();
    let connections = asked.iter().rev().find(|it| it.route() == "/api/connections").unwrap();
    assert!(connections.query("columns").unwrap().starts_with("name,user,vhost"));
    let stops = page.session_stops(&sessions[0]).unwrap();
    assert_eq!(stops[0].command, "DELETE /api/connections/a%20-%3E%20b");

    let Monitored::Value(sizes) = block_on(page.sizes()).unwrap() else { panic!() };
    assert_eq!(sizes.tables[0].name, "jobs");
    assert_eq!(sizes.tables[0].size(), "2 KB");

    block_on(page.stop_session("a -> b", true)).unwrap();
    assert_eq!(fake.last().method, "DELETE");

    connection.read_only = true;
    let reader = RabbitMq::new(&net, connection, password(), None).unwrap();
    let before = fake.asked().len();
    let refused = block_on(reader.monitoring().unwrap().stop_session("a -> b", true));
    assert!(matches!(refused, Err(DatabaseError::ReadOnly(_))));
    assert_eq!(fake.asked().len(), before, "nothing was sent");
}
