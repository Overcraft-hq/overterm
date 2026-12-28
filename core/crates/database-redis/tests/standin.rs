//! The driver's Server page against a stand-in Redis in the test: RESP on
//! 127.0.0.1, each command answered as the test says. No real server.

use std::sync::{Arc, Mutex};

use futures::executor::block_on;
use overterm_database::connection::SslMode;
use overterm_database::driver::Driver;
use overterm_database::monitoring::{MonitorPart, Monitored};
use overterm_database::redis::{self, Value};
use overterm_database::result::DatabaseError;
use overterm_database_redis::{RedisConfig, RedisDriver};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn encoded(value: &Value) -> Vec<u8> {
    match value {
        Value::Simple(text) => format!("+{text}\r\n").into_bytes(),
        Value::Error(text) => format!("-{text}\r\n").into_bytes(),
        Value::Integer(n) => format!(":{n}\r\n").into_bytes(),
        Value::Bulk(None) => b"$-1\r\n".to_vec(),
        Value::Bulk(Some(data)) => {
            let mut out = format!("${}\r\n", data.len()).into_bytes();
            out.extend_from_slice(data);
            out.extend_from_slice(b"\r\n");
            out
        }
        Value::Array(None) => b"*-1\r\n".to_vec(),
        Value::Array(Some(items)) => {
            let mut out = format!("*{}\r\n", items.len()).into_bytes();
            for item in items {
                out.extend(encoded(item));
            }
            out
        }
    }
}

fn bulk(text: &str) -> Value {
    Value::Bulk(Some(text.as_bytes().to_vec()))
}

/// What the stand-in answers: INFO, CONFIG GET maxclients, CLIENT ID 3, a
/// CLIENT LIST, SLOWLOG refused for want of a permission, CLIENT KILL.
fn answer(words: &[String]) -> Value {
    let line = words.join(" ").to_uppercase();
    match line.as_str() {
        "PING" => Value::Simple("PONG".into()),
        "INFO" => bulk(
            "# Server\r\nredis_version:7.2.4\r\nuptime_in_seconds:75\r\nconnected_clients:2\r\nused_memory_human:1M\r\nmaxmemory:0\r\n# Keyspace\r\ndb0:keys=4,expires=0\r\n",
        ),
        "CONFIG GET MAXCLIENTS" => Value::Array(Some(vec![bulk("maxclients"), bulk("10000")])),
        "CLIENT ID" => Value::Integer(3),
        "CLIENT LIST" => bulk(
            "id=3 addr=127.0.0.1:5000 name= idle=0 flags=N db=0 cmd=client|list user=default\nid=9 addr=127.0.0.1:5001 name=worker idle=4 flags=b db=0 cmd=blpop user=default\n",
        ),
        "SLOWLOG GET 128" => Value::Error(
            "NOPERM User default has no permissions to run the 'slowlog|get' command".into(),
        ),
        "ACL LIST" => Value::Array(Some(vec![
            bulk("user default on nopass ~* &* +@all"),
            bulk("user alice on #5e88 ~cache:* -@all +get"),
        ])),
        "ACL GETUSER ALICE" => Value::Array(Some(vec![bulk("flags"), Value::Array(Some(vec![]))])),
        "ACL GETUSER BOB" => Value::Array(None),
        "ACL SETUSER BOB RESET ON #AB" | "ACL DELUSER BOB" => Value::Simple("OK".into()),
        "CLIENT KILL ID 9" => Value::Integer(1),
        "CLIENT KILL ID 8" => Value::Integer(0),
        _ => Value::Error(format!("ERR unknown command '{line}'")),
    }
}

struct Standin {
    runtime: tokio::runtime::Runtime,
    port: u16,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Standin {
    fn start() -> Standin {
        let runtime = tokio::runtime::Runtime::new().expect("a runtime");
        let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("a port");
        let port = listener.local_addr().unwrap().port();
        let seen = Arc::new(Mutex::new(Vec::new()));
        let heard = seen.clone();
        runtime.spawn(async move {
            while let Ok((mut socket, _)) = listener.accept().await {
                let heard = heard.clone();
                tokio::spawn(async move {
                    let mut buffer = Vec::new();
                    let mut chunk = [0u8; 4096];
                    loop {
                        while let Ok(Some((value, used))) = redis::decode(&buffer) {
                            buffer.drain(..used);
                            let Value::Array(Some(items)) = value else { return };
                            let words: Vec<String> =
                                items.iter().map(|it| it.text().unwrap_or_default()).collect();
                            heard.lock().unwrap().push(words.join(" "));
                            if socket.write_all(&encoded(&answer(&words))).await.is_err() {
                                return;
                            }
                        }
                        match socket.read(&mut chunk).await {
                            Ok(0) | Err(_) => return,
                            Ok(read) => buffer.extend_from_slice(&chunk[..read]),
                        }
                    }
                });
            }
        });
        Standin { runtime, port, seen }
    }

    fn driver(&self, read_only: bool) -> RedisDriver {
        let config = RedisConfig {
            host: "127.0.0.1".into(),
            port: self.port,
            user: String::new(),
            password: None,
            database: String::new(),
            ssl_mode: SslMode::Disable,
            server_name: None,
            read_only,
        };
        RedisDriver::new(config, self.runtime.handle().clone())
    }
}

/// INFO and maxclients as the overview; CLIENT LIST with this connection's
/// own client marked; the slow log refused said with its ACL fix; a client
/// killed by its id — never this connection's own, never read-only.
#[test]
fn the_server_page() {
    let standin = Standin::start();
    let driver = standin.driver(false);
    block_on(driver.connect()).expect("connected");
    let page = driver.monitoring().expect("Redis has a page");
    assert_eq!(
        page.parts(),
        [MonitorPart::Overview, MonitorPart::Activity, MonitorPart::SlowQueries]
    );

    let overview = block_on(page.overview()).unwrap();
    let facts: Vec<_> = overview
        .facts
        .iter()
        .map(|it| (it.title.as_str(), it.value.as_str(), it.detail.as_deref()))
        .collect();
    assert_eq!(
        facts,
        [
            ("Redis", "7.2.4", None),
            ("Up", "1 min", None),
            ("Clients", "2", Some("of 10000 (maxclients)")),
            ("Memory", "1M", Some("no maxmemory")),
            ("Keys", "4", Some("in 1 database")),
        ]
    );

    let Monitored::Value(sessions) = block_on(page.activity()).unwrap() else { panic!() };
    assert_eq!(sessions.len(), 2);
    assert!(sessions[0].is_own);
    assert_eq!(sessions[1].state.as_deref(), Some("blocked"));
    assert_eq!(sessions[1].statement.as_deref(), Some("BLPOP"));

    let Monitored::Unavailable(gap) = block_on(page.slow_queries()).unwrap() else { panic!() };
    assert!(gap.reason.starts_with("This user may not run SLOWLOG GET: NOPERM"));
    assert_eq!(gap.fix.as_deref(), Some("ACL SETUSER default +slowlog"));

    block_on(page.stop_session("9", true)).expect("killed");
    assert_eq!(
        block_on(page.stop_session("8", true)).unwrap_err().to_string(),
        "No client 8 — it has gone already."
    );
    assert_eq!(
        block_on(page.stop_session("3", true)).unwrap_err().to_string(),
        "That is this connection's own client."
    );
    assert_eq!(
        block_on(page.stop_session("x", true)).unwrap_err().to_string(),
        "x isn't a client's id."
    );

    let reader = standin.driver(true);
    block_on(reader.connect()).expect("connected");
    let before = standin.seen.lock().unwrap().len();
    let refused = block_on(reader.monitoring().unwrap().stop_session("9", true));
    assert!(matches!(refused, Err(DatabaseError::ReadOnly(_))));
    assert_eq!(standin.seen.lock().unwrap().len(), before, "nothing was sent");
}

#[test]
fn users_are_acl_lines_and_their_changes_acl_commands() {
    use overterm_database::users::{DatabaseUser, UserStatement};
    let standin = Standin::start();
    let driver = standin.driver(false);
    let manage = driver.user_management().expect("Redis has users");
    let Monitored::Value(users) = block_on(manage.users()).unwrap() else { panic!() };
    assert_eq!(users.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["default", "alice"]);
    assert!(users[0].superuser);
    let Monitored::Value(grants) = block_on(manage.grants(&DatabaseUser::new("alice"))).unwrap()
    else {
        panic!()
    };
    assert_eq!(grants[0].privileges, ["-@all", "+get"]);
    assert!(matches!(
        block_on(manage.grants(&DatabaseUser::new("zed"))).unwrap(),
        Monitored::Unavailable(gap) if gap.reason == "zed is gone."
    ));
    let taken = block_on(manage.run(vec![UserStatement::new("ACL SETUSER alice reset on #ab")]))
        .unwrap_err();
    assert_eq!(taken.to_string(), "There is already a user alice — nothing was changed.");
    let not_acl = block_on(manage.run(vec![UserStatement::new("FLUSHALL")])).unwrap_err();
    assert_eq!(not_acl.to_string(), "Only ACL commands change users: FLUSHALL");
    block_on(manage.run(vec![
        UserStatement::new("ACL SETUSER bob reset on #ab"),
        UserStatement::new("ACL DELUSER bob"),
    ]))
    .expect("ran");
    let seen = standin.seen.lock().unwrap().clone();
    assert!(seen.ends_with(&[
        "ACL GETUSER bob".to_string(),
        "ACL SETUSER bob reset on #ab".to_string(),
        "ACL DELUSER bob".to_string()
    ]));

    let read_only = standin.driver(true);
    assert_eq!(
        block_on(
            read_only.user_management().unwrap().run(vec![UserStatement::new("ACL DELUSER bob")])
        ),
        Err(DatabaseError::ReadOnly("changing users".into()))
    );
}
