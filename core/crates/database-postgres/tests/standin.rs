//! The driver's Save and Users against a stand-in PostgreSQL in the test: a
//! trust sign-in, then each simple query answered by a script — a command
//! tag, rows, or the server's error. No real server, no network beyond
//! 127.0.0.1.

use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use overterm_database::connection::{Kind, SslMode};
use overterm_database::driver::Driver;
use overterm_database::editing::EditStatement;
use overterm_database::monitoring::Monitored;
use overterm_database::result::DatabaseError;
use overterm_database::users::{DatabaseUser, UserStatement};
use overterm_database_postgres::{PostgresConfig, PostgresDriver};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

/// What the stand-in answers a statement with.
enum Reply {
    /// A command tag: `UPDATE 1`.
    Tag(&'static str),
    /// Rows under these columns, then `SELECT n`.
    Rows(Vec<&'static str>, Vec<Vec<Option<&'static str>>>),
    /// The server's error.
    Error(&'static str),
}

type Script = fn(&str) -> Reply;

fn frame(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut out = vec![kind];
    out.extend_from_slice(&(body.len() as i32 + 4).to_be_bytes());
    out.extend_from_slice(body);
    out
}

fn reply(answer: Reply, in_transaction: bool) -> Vec<u8> {
    let mut out = Vec::new();
    let failed = matches!(answer, Reply::Error(_));
    match answer {
        Reply::Tag(tag) => out.extend(frame(b'C', format!("{tag}\0").as_bytes())),
        Reply::Rows(columns, rows) => {
            let mut body = (columns.len() as i16).to_be_bytes().to_vec();
            for column in &columns {
                body.extend_from_slice(column.as_bytes());
                body.push(0);
                body.extend_from_slice(&0i32.to_be_bytes());
                body.extend_from_slice(&0i16.to_be_bytes());
                body.extend_from_slice(&25i32.to_be_bytes());
                body.extend_from_slice(&(-1i16).to_be_bytes());
                body.extend_from_slice(&(-1i32).to_be_bytes());
                body.extend_from_slice(&0i16.to_be_bytes());
            }
            out.extend(frame(b'T', &body));
            for row in &rows {
                let mut body = (row.len() as i16).to_be_bytes().to_vec();
                for value in row {
                    match value {
                        Some(text) => {
                            body.extend_from_slice(&(text.len() as i32).to_be_bytes());
                            body.extend_from_slice(text.as_bytes());
                        }
                        None => body.extend_from_slice(&(-1i32).to_be_bytes()),
                    }
                }
                out.extend(frame(b'D', &body));
            }
            out.extend(frame(b'C', format!("SELECT {}\0", rows.len()).as_bytes()));
        }
        Reply::Error(message) => {
            let body = format!("SERROR\0C42501\0M{message}\0\0");
            out.extend(frame(b'E', body.as_bytes()));
        }
    }
    let status = match (in_transaction, failed) {
        (true, true) => b'E',
        (true, false) => b'T',
        _ => b'I',
    };
    out.extend(frame(b'Z', &[status]));
    out
}

async fn message(socket: &mut TcpStream, typed: bool) -> Option<(u8, Vec<u8>)> {
    let kind = if typed { socket.read_u8().await.ok()? } else { 0 };
    let length = socket.read_i32().await.ok()? as usize;
    let mut body = vec![0; length - 4];
    socket.read_exact(&mut body).await.ok()?;
    Some((kind, body))
}

async fn serve(mut socket: TcpStream, script: Script, seen: Arc<Mutex<Vec<String>>>) {
    // The startup message, then a trust sign-in.
    if message(&mut socket, false).await.is_none() {
        return;
    }
    let mut hello = frame(b'R', &0i32.to_be_bytes());
    hello.extend(frame(b'Z', b"I"));
    if socket.write_all(&hello).await.is_err() {
        return;
    }
    let mut in_transaction = false;
    while let Some((kind, body)) = message(&mut socket, true).await {
        if kind != b'Q' {
            return;
        }
        let sql = String::from_utf8_lossy(&body).trim_end_matches('\0').to_string();
        seen.lock().unwrap().push(sql.clone());
        let upper = sql.to_uppercase();
        if upper == "BEGIN" {
            in_transaction = true;
        }
        let answer = if ["BEGIN", "COMMIT", "ROLLBACK"].contains(&upper.as_str()) {
            Reply::Tag(if upper == "BEGIN" { "BEGIN" } else { "COMMIT" })
        } else if upper.starts_with("SET ") {
            Reply::Tag("SET")
        } else if upper == "SELECT PG_BACKEND_PID()" {
            Reply::Rows(vec!["pg_backend_pid"], vec![vec![Some("4242")]])
        } else {
            script(&sql)
        };
        if upper == "COMMIT" || upper == "ROLLBACK" {
            in_transaction = false;
        }
        if socket.write_all(&reply(answer, in_transaction)).await.is_err() {
            return;
        }
    }
}

struct Standin {
    runtime: tokio::runtime::Runtime,
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Standin {
    fn start(script: Script) -> Standin {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("a port");
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let kept = seen.clone();
        runtime.spawn(async move {
            while let Ok((socket, _)) = listener.accept().await {
                tokio::spawn(serve(socket, script, kept.clone()));
            }
        });
        Standin { runtime, port, seen }
    }

    fn driver(&self, kind: Kind, read_only: bool) -> PostgresDriver {
        let config = PostgresConfig {
            kind,
            host: "127.0.0.1".into(),
            port: self.port,
            user: "ot".into(),
            password: None,
            database: "shop".into(),
            ssl_mode: SslMode::Disable,
            ca_file: String::new(),
            server_name: None,
            read_only,
        };
        let driver = PostgresDriver::new(config, self.runtime.handle().clone());
        block_on(driver.connect()).expect("connected");
        driver
    }

    /// What was sent after the sign-in's own reads.
    fn sent(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|it| !it.starts_with("SELECT pg_backend_pid") && !it.starts_with("SET "))
            .cloned()
            .collect()
    }
}

fn save(sql: &str) -> EditStatement {
    EditStatement::new(sql.into(), None)
}

fn edits(statement: &str) -> Reply {
    match statement {
        "UPDATE t SET a = 1 WHERE id = 1" | "DELETE FROM t WHERE id = 2" => Reply::Tag("UPDATE 1"),
        "INSERT INTO t (a) VALUES (3)" => Reply::Tag("INSERT 0 1"),
        "UPDATE t SET a = 1 WHERE id = 9" => Reply::Tag("UPDATE 0"),
        _ => Reply::Error("relation \"t\" does not exist"),
    }
}

#[test]
fn a_save_is_one_transaction_each_count_checked() {
    let standin = Standin::start(edits);
    let driver = standin.driver(Kind::Postgres, false);
    let editing = driver.editing().expect("PostgreSQL edits rows");
    block_on(editing.apply(vec![
        save("DELETE FROM t WHERE id = 2"),
        save("UPDATE t SET a = 1 WHERE id = 1"),
        save("INSERT INTO t (a) VALUES (3)"),
    ]))
    .expect("saved");
    assert_eq!(
        standin.sent(),
        [
            "BEGIN",
            "DELETE FROM t WHERE id = 2",
            "UPDATE t SET a = 1 WHERE id = 1",
            "INSERT INTO t (a) VALUES (3)",
            "COMMIT"
        ]
    );
    assert_eq!(driver.in_transaction(), Some(false));
}

#[test]
fn a_wrong_count_or_an_error_rolls_all_of_it_back() {
    let standin = Standin::start(edits);
    let driver = standin.driver(Kind::Postgres, false);
    let editing = driver.editing().unwrap();
    let wrong = block_on(editing.apply(vec![
        save("UPDATE t SET a = 1 WHERE id = 1"),
        save("UPDATE t SET a = 1 WHERE id = 9"),
    ]))
    .unwrap_err();
    assert_eq!(
        wrong.to_string(),
        "Statement 2 changed 0 rows, not 1 — the row has changed or gone since it was read. Nothing was saved.\nUPDATE t SET a = 1 WHERE id = 9"
    );
    let failed = block_on(editing.apply(vec![save("UPDATE u SET a = 1")])).unwrap_err();
    assert_eq!(failed.to_string(), "relation \"t\" does not exist — nothing was saved.");
    assert_eq!(
        standin.sent(),
        [
            "BEGIN",
            "UPDATE t SET a = 1 WHERE id = 1",
            "UPDATE t SET a = 1 WHERE id = 9",
            "ROLLBACK",
            "BEGIN",
            "UPDATE u SET a = 1",
            "ROLLBACK"
        ]
    );
    assert_eq!(driver.in_transaction(), Some(false));
}

#[test]
fn a_read_only_connection_sends_no_save_and_no_user_change() {
    let standin = Standin::start(edits);
    let driver = standin.driver(Kind::Postgres, true);
    let refused = block_on(driver.editing().unwrap().apply(vec![save("DELETE FROM t")]));
    assert_eq!(refused, Err(DatabaseError::ReadOnly("saving the edits".into())));
    let refused =
        block_on(driver.user_management().unwrap().run(vec![UserStatement::new("DROP ROLE ann")]));
    assert_eq!(refused, Err(DatabaseError::ReadOnly("changing users".into())));
    assert!(standin.sent().is_empty());
}

#[test]
fn redshift_lists_its_users_but_edits_no_rows() {
    let standin = Standin::start(|sql| {
        if sql.contains("FROM pg_user ORDER BY") {
            Reply::Rows(
                vec!["name", "rolsuper", "rolcreatedb", "valid_until"],
                vec![vec![Some("ann"), Some("f"), Some("t"), None]],
            )
        } else {
            Reply::Error("permission denied for relation pg_group")
        }
    });
    let driver = standin.driver(Kind::Redshift, false);
    assert!(driver.editing().is_none());
    let users = block_on(driver.user_management().unwrap().users()).unwrap();
    let Monitored::Value(users) = users else { panic!("{users:?}") };
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].name, "ann");
    assert_eq!(users[0].attributes[0], "roles not read");
}

#[test]
fn users_are_read_and_changed_one_statement_at_a_time() {
    let standin = Standin::start(|sql| {
        if sql.contains("FROM pg_roles r") {
            Reply::Rows(
                vec!["name", "rolsuper", "rolcanlogin", "member_of"],
                vec![
                    vec![Some("ann"), Some("f"), Some("t"), Some("[\"readers\"]")],
                    vec![Some("readers"), Some("f"), Some("f"), Some("[]")],
                ],
            )
        } else if sql.starts_with("WITH r AS") {
            Reply::Rows(
                vec!["kind", "object", "schema_name", "object_name", "privileges", "grantable"],
                vec![vec![
                    Some("database"),
                    Some("shop"),
                    None,
                    Some("shop"),
                    Some("CONNECT"),
                    Some("f"),
                ]],
            )
        } else if sql.starts_with("CREATE ROLE") {
            Reply::Tag("CREATE ROLE")
        } else {
            Reply::Error("role \"ann\" can't take PASSWORD 'hunter22'")
        }
    });
    let driver = standin.driver(Kind::Postgres, false);
    let manage = driver.user_management().unwrap();
    let Monitored::Value(users) = block_on(manage.users()).unwrap() else { panic!() };
    assert_eq!(users.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["ann", "readers"]);
    assert_eq!(users[0].member_of, ["readers"]);
    let Monitored::Value(grants) = block_on(manage.grants(&DatabaseUser::new("ann"))).unwrap()
    else {
        panic!()
    };
    assert_eq!(grants[0].privileges, ["CONNECT"]);
    let failed = block_on(manage.run(vec![
        UserStatement::new("CREATE ROLE ann"),
        UserStatement::masked(
            "ALTER ROLE ann PASSWORD 'hunter22'",
            "ALTER ROLE ann PASSWORD '••••••••'",
        ),
        UserStatement::new("never sent"),
    ]))
    .unwrap_err();
    assert_eq!(failed.to_string(), "role \"ann\" can't take PASSWORD '••••'");
    let sent = standin.sent();
    assert_eq!(sent[sent.len() - 2..], ["CREATE ROLE ann", "ALTER ROLE ann PASSWORD 'hunter22'"]);
    assert!(block_on(manage.statements()).form().login);
}
