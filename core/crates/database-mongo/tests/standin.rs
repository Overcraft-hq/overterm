//! The driver against a stand-in MongoDB in the test: OP_MSG, hello, SCRAM
//! (the proof checked, the server's signature sent back), a cursor over two
//! batches and its kill, the catalog, the shell's statements, a replica
//! set's primary followed, and refusals. No real server, nothing beyond
//! 127.0.0.1.

use std::sync::{Arc, Mutex};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use futures::executor::block_on;
use overterm_database::bson::{Document, Value};
use overterm_database::connection::{Kind, SslMode};
use overterm_database::driver::Driver;
use overterm_database::mongo::{Mechanism, Scram};
use overterm_database::result::DatabaseError;
use overterm_database_mongo::dns::SystemDns;
use overterm_database_mongo::wire;
use overterm_database_mongo::{MongoConfig, MongoDriver};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use zeroize::Zeroizing;

#[derive(Clone, Default)]
struct Behaviour {
    /// A secondary whose primary is at this port.
    primary_at: Option<u16>,
    /// A replica set member: its writes go in transactions.
    replica: bool,
    seen: Arc<Mutex<Vec<String>>>,
}

fn doc(fields: Vec<(&str, Value)>) -> Document {
    Document::new(fields.into_iter().map(|(key, value)| (key.to_string(), value)).collect())
}

fn text(value: &str) -> Value {
    Value::String(value.into())
}

fn ok(mut fields: Vec<(&str, Value)>) -> Document {
    fields.push(("ok", Value::Double(1.0)));
    doc(fields)
}

fn refused(code: i32, name: &str, message: &str) -> Document {
    doc(vec![
        ("ok", Value::Double(0.0)),
        ("errmsg", text(message)),
        ("code", Value::Int32(code)),
        ("codeName", text(name)),
    ])
}

fn user(n: i32) -> Value {
    Value::Document(doc(vec![
        ("_id", Value::Int32(n)),
        ("name", text(&format!("user {n}"))),
        ("age", if n == 2 { Value::Null } else { Value::Int64(30 + i64::from(n)) }),
    ]))
}

fn cursor(ns: &str, id: i64, key: &str, batch: Vec<Value>) -> Document {
    ok(vec![(
        "cursor",
        Value::Document(doc(vec![
            ("id", Value::Int64(id)),
            ("ns", text(ns)),
            (key, Value::Array(batch)),
        ])),
    )])
}

fn binary(value: Option<&Value>) -> String {
    match value {
        Some(Value::Binary(_, bytes)) => String::from_utf8_lossy(bytes).into_owned(),
        _ => String::new(),
    }
}

/// What the stand-in answers a command with.
/// An aggregate's first stage's name.
fn stage(body: &Document) -> String {
    match body.get("pipeline") {
        Some(Value::Array(stages)) => match stages.first() {
            Some(Value::Document(stage)) => {
                stage.fields.first().map(|it| it.0.clone()).unwrap_or_default()
            }
            _ => String::new(),
        },
        _ => String::new(),
    }
}

fn answer(
    body: &Document,
    behaviour: &Behaviour,
    scram: &mut Option<(String, String)>,
) -> Document {
    let name = body.fields.first().map(|it| it.0.clone()).unwrap_or_default();
    let database = match body.get("$db") {
        Some(Value::String(it)) => it.clone(),
        _ => String::new(),
    };
    let mut flags = String::new();
    if body.get("lsid").is_some() {
        flags.push_str(" in a transaction");
    }
    if body.get("startTransaction").is_some() {
        flags.push_str(", started");
    }
    behaviour.seen.lock().unwrap().push(format!("{name}@{database}{flags}"));
    match name.as_str() {
        "hello" => {
            let mut said = vec![
                ("isWritablePrimary", Value::Bool(behaviour.primary_at.is_none())),
                ("maxWireVersion", Value::Int32(21)),
                ("saslSupportedMechs", Value::Array(vec![text("SCRAM-SHA-256")])),
            ];
            if behaviour.replica {
                said.push(("setName", text("rs0")));
            }
            if let Some(port) = behaviour.primary_at {
                said.push(("primary", text(&format!("127.0.0.1:{port}"))));
            }
            ok(said)
        }
        "saslStart" => {
            let first = binary(body.get("payload"));
            let nonce = first.split("r=").nth(1).unwrap_or_default().to_string();
            let server_first =
                format!("r={nonce}standin,s={},i=4096", STANDARD.encode(b"salt-of-the-test"));
            *scram = Some((nonce, server_first.clone()));
            ok(vec![
                ("conversationId", Value::Int32(1)),
                ("done", Value::Bool(false)),
                ("payload", Value::Binary(0, server_first.into_bytes())),
            ])
        }
        "saslContinue" => {
            let Some((nonce, server_first)) = scram.take() else {
                return ok(vec![
                    ("done", Value::Bool(true)),
                    ("payload", Value::Binary(0, vec![])),
                ]);
            };
            let expected = Scram::new(Mechanism::Sha256, "ot", "otpass", Some(&nonce))
                .unwrap()
                .client_final(&server_first)
                .unwrap();
            if binary(body.get("payload")) != expected.0 {
                return refused(18, "AuthenticationFailed", "Authentication failed.");
            }
            let last = format!("v={}", STANDARD.encode(&expected.1));
            ok(vec![
                ("conversationId", Value::Int32(1)),
                ("done", Value::Bool(true)),
                ("payload", Value::Binary(0, last.into_bytes())),
            ])
        }
        "find" if body.get("find") == Some(&text("system.profile")) => {
            cursor(&format!("{database}.system.profile"), 0, "firstBatch", vec![])
        }
        "find" => {
            let batch = match body.get("batchSize").and_then(Value::int) {
                Some(n) => n as usize,
                None => 101,
            };
            let all: Vec<Value> = (1..=3).map(user).collect();
            // Two at most in a batch, as a server's size cap would.
            let first = batch.min(2);
            cursor(&format!("{database}.users"), 77, "firstBatch", all[..first].to_vec())
        }
        "getMore" => cursor(&format!("{database}.users"), 0, "nextBatch", vec![user(3)]),
        "killCursors" => ok(vec![]),
        "listDatabases" => ok(vec![(
            "databases",
            Value::Array(
                [("shop", 8192), ("admin", 40960), ("local", 1), ("other", 1_500_000)]
                    .iter()
                    .map(|(name, size)| {
                        Value::Document(doc(vec![
                            ("name", text(name)),
                            ("sizeOnDisk", Value::Int64(*size)),
                            ("empty", Value::Bool(false)),
                        ]))
                    })
                    .collect(),
            ),
        )]),
        "listCollections" => cursor(
            &format!("{database}.$cmd.listCollections"),
            0,
            "firstBatch",
            vec![
                Value::Document(doc(vec![("name", text("users")), ("type", text("collection"))])),
                Value::Document(doc(vec![
                    ("name", text("system.views")),
                    ("type", text("collection")),
                ])),
                Value::Document(doc(vec![("name", text("adults")), ("type", text("view"))])),
            ],
        ),
        "insert" => {
            let count = match body.get("documents") {
                Some(Value::Array(items)) => items.len() as i32,
                _ => 0,
            };
            ok(vec![("n", Value::Int32(count))])
        }
        "update" | "delete" => {
            let key = if name == "update" { "updates" } else { "deletes" };
            let first = match body.get(key) {
                Some(Value::Array(items)) => items.first().cloned(),
                _ => None,
            };
            let id = match first {
                Some(Value::Document(it)) => match it.get("q") {
                    Some(Value::Document(q)) => q.get("_id").and_then(Value::int),
                    _ => None,
                },
                _ => None,
            };
            ok(vec![("n", Value::Int32(if id == Some(9) { 0 } else { 1 }))])
        }
        "commitTransaction" | "abortTransaction" | "createUser" | "dropUser" => ok(vec![]),
        "usersInfo" if matches!(body.get("usersInfo"), Some(Value::Document(_))) => refused(
            13,
            "Unauthorized",
            "not authorized on admin to execute command { usersInfo: { forAllDBs: true } }",
        ),
        "usersInfo" => ok(vec![(
            "users",
            Value::Array(vec![Value::Document(doc(vec![
                ("user", text("ann")),
                ("db", text("shop")),
                (
                    "roles",
                    Value::Array(vec![Value::Document(doc(vec![
                        ("role", text("readWrite")),
                        ("db", text("shop")),
                    ]))]),
                ),
            ]))]),
        )]),
        "rolesInfo" if database == "shop" => ok(vec![(
            "roles",
            Value::Array(vec![Value::Document(doc(vec![
                ("role", text("auditors")),
                ("db", text("shop")),
                ("isBuiltin", Value::Bool(false)),
            ]))]),
        )]),
        "rolesInfo" => ok(vec![("roles", Value::Array(vec![]))]),
        "serverStatus" => refused(
            13,
            "Unauthorized",
            "not authorized on admin to execute command { serverStatus: 1 }",
        ),
        "collStats" => ok(vec![
            ("count", Value::Int32(2)),
            ("size", Value::Int32(100)),
            ("storageSize", Value::Int32(4096)),
            ("indexSizes", Value::Document(doc(vec![("_id_", Value::Int32(4096))]))),
        ]),
        "profile" => ok(vec![("was", Value::Int32(0))]),
        "killOp" => ok(vec![("info", text("attempting to kill op"))]),
        "aggregate" if stage(body) == "$queryStats" || stage(body) == "$collStats" => {
            refused(40324, "Location40324", "Unrecognized pipeline stage name")
        }
        "aggregate" if stage(body) == "$currentOp" => cursor(
            "admin.$cmd.aggregate",
            0,
            "firstBatch",
            vec![Value::Document(doc(vec![
                ("opid", Value::Int32(5)),
                ("active", Value::Bool(true)),
                ("op", text("query")),
                ("ns", text("shop.users")),
                ("client", text("127.0.0.1:5000")),
                ("connectionId", Value::Int32(3)),
                ("secs_running", Value::Int32(2)),
                ("command", Value::Document(doc(vec![("find", text("users"))]))),
            ]))],
        ),
        "aggregate" => cursor(
            &format!("{database}.users"),
            0,
            "firstBatch",
            vec![Value::Document(doc(vec![("n", Value::Int32(3))]))],
        ),
        "ping" => ok(vec![]),
        _ => refused(59, "CommandNotFound", &format!("no such command: '{name}'")),
    }
}

async fn serve(mut socket: TcpStream, behaviour: Behaviour) {
    let mut buffer = Vec::new();
    let mut scram = None;
    let mut chunk = [0u8; 8192];
    loop {
        while let Ok(Some(message)) = wire::reply(&buffer) {
            buffer.drain(..message.length);
            let said = answer(&message.body, &behaviour, &mut scram);
            let mut out = wire::message(&said, 1000 + message.request_id);
            out[8..12].copy_from_slice(&message.request_id.to_le_bytes());
            if socket.write_all(&out).await.is_err() {
                return;
            }
        }
        match socket.read(&mut chunk).await {
            Ok(0) | Err(_) => return,
            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
        }
    }
}

struct Standin {
    runtime: tokio::runtime::Runtime,
}

impl Standin {
    fn new() -> Standin {
        Standin { runtime: tokio::runtime::Runtime::new().expect("a runtime") }
    }

    fn start(&self, behaviour: Behaviour) -> u16 {
        let listener = self.runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("a port");
        let port = listener.local_addr().unwrap().port();
        self.runtime.spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, behaviour.clone()));
            }
        });
        port
    }

    fn driver(&self, config: MongoConfig) -> MongoDriver {
        MongoDriver::new(config, self.runtime.handle().clone(), Arc::new(SystemDns))
    }
}

fn config(host: String) -> MongoConfig {
    MongoConfig {
        kind: Kind::Mongodb,
        host,
        port: None,
        srv: false,
        user: "ot".into(),
        password: Some(Zeroizing::new("otpass".into())),
        database: "shop".into(),
        auth_source: String::new(),
        ssl_mode: SslMode::Disable,
        ca_file: String::new(),
        server_name: None,
        read_only: false,
    }
}

fn texts(row: &[Option<String>]) -> Vec<Option<&str>> {
    row.iter().map(|it| it.as_deref()).collect()
}

#[test]
fn finds_come_back_a_row_each_and_the_cursor_is_followed_then_killed() {
    let standin = Standin::new();
    let behaviour = Behaviour::default();
    let seen = behaviour.seen.clone();
    let port = standin.start(behaviour);
    let driver = standin.driver(config(format!("127.0.0.1:{port}")));
    block_on(driver.connect()).expect("signed in");

    let all = block_on(driver.execute("db.users.find({})", 10)).expect("found");
    assert_eq!(all.columns, ["_id", "name", "age"]);
    assert_eq!(all.types, ["int", "string", "long"]);
    assert_eq!(all.rows.len(), 3);
    assert_eq!(texts(&all.rows[1]), [Some("2"), Some("user 2"), None]);
    assert!(!all.truncated);

    let two = block_on(driver.execute("db.users.find({})", 1)).expect("found");
    assert_eq!(two.rows.len(), 1);
    assert!(two.truncated, "one past the limit says there are more");

    let seen = seen.lock().unwrap().clone();
    assert_eq!(&seen[..3], ["hello@admin", "saslStart@admin", "saslContinue@admin"]);
    // The first read the cursor to its end; the second stopped one past its
    // limit and closed the rest.
    assert_eq!(&seen[3..], ["find@shop", "getMore@shop", "find@shop", "killCursors@shop"]);
}

#[test]
fn the_shells_statements_run_and_say_what_they_did() {
    let standin = Standin::new();
    let port = standin.start(Behaviour::default());
    let driver = standin.driver(config(format!("127.0.0.1:{port}")));
    block_on(driver.connect()).expect("signed in");

    let inserted = block_on(driver.execute("db.users.insertOne({ name: 'x' })", 10)).expect("in");
    assert_eq!(inserted.affected, Some(1));
    assert_eq!(inserted.message.as_deref(), Some("1 inserted"));

    let databases = block_on(driver.execute("show dbs", 10)).expect("listed");
    assert_eq!(databases.columns, ["name", "size", "empty"]);
    assert_eq!(texts(&databases.rows[0]), [Some("shop"), Some("8 KB"), Some("false")]);

    let ping = block_on(driver.execute("db.runCommand({ ping: 1 })", 10)).expect("pinged");
    assert_eq!(ping.message.as_deref(), Some("Done"));

    let moved = block_on(driver.execute("use other", 10)).expect("moved");
    assert_eq!(moved.message.as_deref(), Some("Now on other"));
    assert_eq!(block_on(driver.schemas()).expect("schemas"), ["other", "shop"]);

    let Err(DatabaseError::Failed(said, _)) =
        block_on(driver.execute("db.runCommand({ frobnicate: 1 })", 10))
    else {
        panic!("refused")
    };
    assert_eq!(said, "no such command: 'frobnicate' (CommandNotFound)");
}

#[test]
fn the_catalog_is_databases_collections_and_sampled_fields() {
    let standin = Standin::new();
    let port = standin.start(Behaviour::default());
    let driver = standin.driver(config(format!("127.0.0.1:{port}")));
    assert_eq!(block_on(driver.schemas()).expect("schemas"), ["shop", "other"]);
    let tables = block_on(driver.tables("shop")).expect("tables");
    let names: Vec<_> = tables.iter().map(|it| (it.name.as_str(), it.is_view)).collect();
    assert_eq!(names, [("adults", true), ("users", false)]);
    let columns = block_on(driver.columns("shop")).expect("columns");
    let users: Vec<_> = columns
        .iter()
        .filter(|it| it.table == "users")
        .map(|it| (it.name.as_str(), it.kind.as_str()))
        .collect();
    assert_eq!(users, [("_id", "int"), ("name", "string"), ("age", "long")]);
}

#[test]
fn read_only_refuses_a_write_before_sending_it() {
    let standin = Standin::new();
    let behaviour = Behaviour::default();
    let seen = behaviour.seen.clone();
    let port = standin.start(behaviour);
    let mut config = config(format!("127.0.0.1:{port}"));
    config.read_only = true;
    let driver = standin.driver(config);
    let refused = block_on(driver.execute("db.users.insertOne({ a: 1 })", 10));
    assert!(matches!(refused, Err(DatabaseError::ReadOnly(_))), "{refused:?}");
    assert!(seen.lock().unwrap().is_empty(), "nothing went");
}

#[test]
fn a_wrong_password_is_said_as_authentication() {
    let standin = Standin::new();
    let port = standin.start(Behaviour::default());
    let mut config = config(format!("127.0.0.1:{port}"));
    config.password = Some(Zeroizing::new("nope".into()));
    let said = block_on(standin.driver(config).connect()).expect_err("refused").to_string();
    assert_eq!(
        said,
        "Authentication failed: MongoDB refused ot in the auth database admin (SCRAM-SHA-256) — the user, the password or the auth database is wrong."
    );
    let mut nobody = self::config(format!("127.0.0.1:{port}"));
    nobody.password = None;
    let said = block_on(standin.driver(nobody).connect()).expect_err("refused").to_string();
    assert!(said.contains("none was given"), "{said}");
}

#[test]
fn a_replica_sets_primary_is_followed() {
    let standin = Standin::new();
    let primary = Behaviour::default();
    let on_primary = primary.seen.clone();
    let primary_port = standin.start(primary);
    let secondary_port =
        standin.start(Behaviour { primary_at: Some(primary_port), ..Behaviour::default() });
    let driver =
        standin.driver(config(format!("127.0.0.1:{secondary_port},127.0.0.1:{}", primary_port)));
    block_on(driver.execute("db.users.find({})", 10)).expect("found");
    assert!(on_primary.lock().unwrap().contains(&"find@shop".to_string()));
}

#[test]
fn nobody_listening_is_said_with_the_address() {
    let standin = Standin::new();
    let port = {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.local_addr().unwrap().port()
    };
    let said = block_on(standin.driver(config(format!("127.0.0.1:{port}"))).connect())
        .expect_err("refused")
        .to_string();
    assert!(said.starts_with(&format!("Couldn't reach MongoDB at 127.0.0.1:{port}")), "{said}");
}

/// The Server page through the stand-in: serverStatus refused said as a
/// note; `$currentOp`'s operations as sessions; no `$queryStats` and the
/// profiler off said with its command; sizes from listDatabases and
/// collStats (no `$collStats` here), views left out; killOp sent, never a
/// session ended and never on a read-only connection.
#[test]
fn the_server_page() {
    use overterm_database::monitoring::{MonitorPart, Monitored};
    let standin = Standin::new();
    let behaviour = Behaviour::default();
    let seen = behaviour.seen.clone();
    let port = standin.start(behaviour);
    let driver = standin.driver(config(format!("127.0.0.1:{port}")));
    let page = driver.monitoring().expect("MongoDB has a page");
    assert_eq!(page.parts().len(), 5);
    assert_eq!(page.parts()[2], MonitorPart::SlowQueries);

    let overview = block_on(page.overview()).unwrap();
    assert_eq!(overview.facts[0].value, "—");
    assert_eq!(overview.facts.last().unwrap().value, "standalone");
    assert!(overview.notes[0].starts_with("serverStatus was refused (not authorized"));

    let Monitored::Value(sessions) = block_on(page.activity()).unwrap() else { panic!() };
    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].statement.as_deref(), Some(r#"{ "find": "users" }"#));

    let Monitored::Unavailable(gap) = block_on(page.slow_queries()).unwrap() else { panic!() };
    assert!(gap.reason.starts_with("The profiler of shop is off"));
    assert_eq!(
        gap.fix.as_deref(),
        Some(r#"db.getSiblingDB("shop").runCommand({ profile: 1, slowms: 100 })"#)
    );

    let Monitored::Value(sizes) = block_on(page.sizes()).unwrap() else { panic!() };
    assert_eq!(sizes.databases[0].name, "other");
    let tables: Vec<_> = sizes.tables.iter().map(|it| it.name.as_str()).collect();
    assert_eq!(tables, ["users"], "a view and a system collection left out");
    assert_eq!(sizes.tables[0].detail.as_deref(), Some("2 docs · data 100 bytes"));
    assert_eq!(sizes.indexes[0].detail.as_deref(), Some("on users"));

    block_on(page.stop_session("5", false)).expect("killed");
    assert_eq!(seen.lock().unwrap().last().map(String::as_str), Some("killOp@admin"));
    assert!(block_on(page.stop_session("5", true)).is_err());
    assert_eq!(
        block_on(page.stop_session("?", false)).unwrap_err().to_string(),
        "MongoDB didn't say which operation holds the lock."
    );

    let mut read_only = config(format!("127.0.0.1:{port}"));
    read_only.read_only = true;
    let reader = standin.driver(read_only);
    let before = seen.lock().unwrap().len();
    let refused = block_on(reader.monitoring().unwrap().stop_session("5", false));
    assert!(matches!(refused, Err(DatabaseError::ReadOnly(_))));
    assert_eq!(seen.lock().unwrap().len(), before);
}

fn save(sql: &str) -> overterm_database::editing::EditStatement {
    overterm_database::editing::EditStatement::new(sql.into(), None)
}

const ONE: &str = "db.getSiblingDB(\"shop\").getCollection(\"users\").updateOne({ \"_id\": 1 }, { \"$set\": { \"name\": \"x\" } })";
const GONE: &str = "db.getSiblingDB(\"shop\").getCollection(\"users\").updateOne({ \"_id\": 9 }, { \"$set\": { \"name\": \"x\" } })";
const DELETE: &str = "db.getSiblingDB(\"shop\").getCollection(\"users\").deleteOne({ \"_id\": 2 })";

fn writes(seen: &Arc<Mutex<Vec<String>>>) -> Vec<String> {
    seen.lock()
        .unwrap()
        .iter()
        .filter(|it| !it.starts_with("hello") && !it.starts_with("sasl"))
        .cloned()
        .collect()
}

#[test]
fn a_standalone_servers_save_goes_one_by_one() {
    let standin = Standin::new();
    let behaviour = Behaviour::default();
    let seen = behaviour.seen.clone();
    let port = standin.start(behaviour);
    let driver = standin.driver(config(format!("127.0.0.1:{port}")));
    let editing = driver.editing().expect("documents are edited");
    assert!(block_on(editing.save_note()).starts_with("One by one"));
    block_on(editing.apply(vec![save(DELETE), save(ONE)])).expect("saved");
    let stopped = block_on(editing.apply(vec![save(GONE), save(ONE)])).unwrap_err();
    assert!(
        stopped.to_string().ends_with(
            "found 0 documents, not 1 — it may have been changed or deleted since it was read."
        ),
        "{stopped}"
    );
    assert_eq!(writes(&seen), ["delete@shop", "update@shop", "update@shop"]);
    let refused = block_on(editing.apply(vec![save("db.users.find()")])).unwrap_err();
    assert!(refused.to_string().starts_with("Not a write: "), "{refused}");
}

#[test]
fn a_replica_sets_save_is_one_transaction() {
    let standin = Standin::new();
    let behaviour = Behaviour { replica: true, ..Behaviour::default() };
    let seen = behaviour.seen.clone();
    let port = standin.start(behaviour);
    let driver = standin.driver(config(format!("127.0.0.1:{port}")));
    let editing = driver.editing().unwrap();
    assert!(block_on(editing.save_note()).starts_with("In one transaction"));
    block_on(editing.apply(vec![save(DELETE), save(ONE)])).expect("saved");
    assert!(block_on(editing.apply(vec![save(ONE), save(GONE)])).is_err());
    assert_eq!(
        writes(&seen),
        [
            "delete@shop in a transaction, started",
            "update@shop in a transaction",
            "commitTransaction@admin in a transaction",
            "update@shop in a transaction, started",
            "update@shop in a transaction",
            "abortTransaction@admin in a transaction",
        ]
    );
}

#[test]
fn users_fall_back_to_the_auth_database_and_read_only_changes_nothing() {
    use overterm_database::monitoring::Monitored;
    use overterm_database::users::UserStatement;
    let standin = Standin::new();
    let behaviour = Behaviour::default();
    let seen = behaviour.seen.clone();
    let port = standin.start(behaviour);
    let mut config = config(format!("127.0.0.1:{port}"));
    config.auth_source = "shop".into();
    let driver = standin.driver(config.clone());
    let manage = driver.user_management().expect("MongoDB has users");
    let Monitored::Value(users) = block_on(manage.users()).unwrap() else { panic!() };
    let names: Vec<String> = users.iter().map(|it| it.display()).collect();
    assert_eq!(names, ["ann@shop", "auditors@shop"]);
    assert_eq!(block_on(manage.statements()).form().account_fill.as_deref(), Some("shop"));
    let create = "db.getSiblingDB(\"shop\").runCommand({ \"createUser\": \"bo\", \"roles\": [], \"pwd\": \"pw\" })";
    block_on(manage.run(vec![UserStatement::new(create)])).expect("ran");
    assert_eq!(writes(&seen).last().unwrap(), "createUser@shop");

    config.read_only = true;
    let driver = standin.driver(config);
    let before = seen.lock().unwrap().len();
    assert_eq!(
        block_on(driver.user_management().unwrap().run(vec![UserStatement::new(create)])),
        Err(DatabaseError::ReadOnly("a user change".into()))
    );
    assert_eq!(
        block_on(driver.editing().unwrap().apply(vec![save(ONE)])),
        Err(DatabaseError::ReadOnly("a write".into()))
    );
    assert_eq!(seen.lock().unwrap().len(), before);
}
