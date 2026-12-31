//! A Redis database's keys over a stand-in Redis in the test: RESP on
//! 127.0.0.1, each command answered as the test says. No real server.

use std::sync::{Arc, Mutex};

use gpui::TestAppContext;
use overterm_database::connection::{Connection, Kind, SslMode};
use overterm_database::redis::{self, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::Stage;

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

/// Two keys in two SCAN steps, a hash's fields, its TTL.
fn answer(words: &[String]) -> Value {
    let line = words.join(" ");
    match line.as_str() {
        "PING" => Value::Simple("PONG".into()),
        "SELECT 0" => Value::Simple("OK".into()),
        "SCAN 0 MATCH * COUNT 1000" => {
            Value::Array(Some(vec![bulk("17"), Value::Array(Some(vec![bulk("user:1")]))]))
        }
        "SCAN 17 MATCH * COUNT 1000" => Value::Array(Some(vec![
            bulk("0"),
            Value::Array(Some(vec![bulk("session:9"), bulk("user:1")])),
        ])),
        "SCAN 0 MATCH user:* COUNT 1000 TYPE hash" => {
            Value::Array(Some(vec![bulk("0"), Value::Array(Some(vec![bulk("user:1")]))]))
        }
        "TYPE user:1" => Value::Simple("hash".into()),
        "TYPE session:9" => Value::Simple("string".into()),
        "DBSIZE" => Value::Integer(2),
        "TTL user:1" => Value::Integer(-1),
        "HGETALL user:1" => Value::Array(Some(vec![bulk("name"), bulk("Ada")])),
        "HLEN user:1" => Value::Integer(1),
        "HSCAN user:1 0 MATCH * COUNT 500" => {
            Value::Array(Some(vec![bulk("0"), Value::Array(Some(vec![bulk("name"), bulk("Ada")]))]))
        }
        "UNLINK user:1" => Value::Integer(1),
        "HSET user:1 name Grace" | "HSET user:1 age 36" => Value::Integer(1),
        "HDEL user:1 name" | "EXPIRE user:1 60" | "EXISTS user:1" => Value::Integer(1),
        "RENAMENX user:1 session:9" | "EXISTS fresh" => Value::Integer(0),
        "RENAMENX user:1 user:2" | "EXPIRE fresh 30" => Value::Integer(1),
        "SET fresh hello" | "SET fresh bye KEEPTTL" => Value::Simple("OK".into()),
        "TTL fresh" => Value::Integer(30),
        "STRLEN fresh" => Value::Integer(5),
        "GET fresh" => bulk("hello"),
        _ => Value::Error(format!("ERR unknown command '{line}'")),
    }
}

fn standin(runtime: &tokio::runtime::Runtime) -> (u16, Arc<Mutex<Vec<String>>>) {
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
    (port, seen)
}

#[gpui::test]
fn the_keys_are_scanned_a_page_at_a_time_and_one_opened_on_its_page(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, seen) = standin(&runtime);
    let mut cache = Connection::new("1", "Cache", Kind::Redis);
    cache.host = "127.0.0.1".into();
    cache.port = Some(i64::from(port));
    cache.ssl_mode = SslMode::Disable;
    let mut stage = Stage::new(vec![cache], cx);
    let console = stage.console("1");
    stage.update(|it, _, cx| {
        let connection = it.connection("1", cx).unwrap();
        it.connect(&connection, cx);
    });
    stage.until("open", |it| it.state("1") == Some(crate::session::State::Open));
    stage.press("redis keys");
    let keys = stage.cx.update(|_, cx| console.read(cx).keys.as_ref().unwrap().0.clone());
    stage.until("scanned", |it| {
        it.cx.update(|_, cx| keys.read(cx).scanned && !keys.read(cx).is_scanning())
    });
    let (names, total, more) = stage.cx.update(|_, cx| {
        let it = keys.read(cx);
        let names: Vec<(String, String)> =
            it.keys.iter().map(|key| (key.name.clone(), key.kind.clone())).collect();
        (names, it.total, it.has_more())
    });
    assert_eq!(
        names,
        [("user:1".to_owned(), "hash".to_owned()), ("session:9".to_owned(), "string".to_owned())],
        "both steps, a key said twice once"
    );
    assert_eq!((total, more), (Some(2), false));
    assert!(!seen.lock().unwrap().iter().any(|it| it.starts_with("KEYS")), "never KEYS");
    // A pattern and a type, filtered on the server.
    stage.cx.update(|_, cx| {
        keys.update(cx, |it, cx| {
            it.pattern.update(cx, |field, cx| field.set_text("user:*", cx));
            it.set_kind(Some("hash"), cx);
        })
    });
    stage.until("filtered", |it| {
        it.cx.update(|_, cx| !keys.read(cx).is_scanning() && keys.read(cx).keys.len() == 1)
    });
    // A key's page in the list's place: its expiry, its length, its fields.
    stage.press("key 0");
    let page = stage.cx.update(|_, cx| keys.read(cx).key.as_ref().unwrap().0.clone());
    stage.until("read", |it| it.cx.update(|_, cx| !page.read(cx).is_reading()));
    let (ttl, length, rows) = stage.cx.update(|_, cx| {
        let it = page.read(cx);
        let rows: Vec<Vec<String>> = it.rows.iter().map(|row| row.cells.clone()).collect();
        (it.ttl, it.length, rows)
    });
    assert_eq!((ttl, length), (Some(-1), Some(1)));
    assert_eq!(rows, [["name", "Ada"]]);
    // Deleted, asked first.
    stage.press("delete the key");
    stage.until("asked", |it| it.confirming().is_some());
    let asked = stage.confirming().unwrap();
    assert!(asked.lines.iter().any(|it| it.as_ref() == "UNLINK user:1"), "{:?}", asked.lines);
    stage.press("say yes");
    let (words, failed) = stage.ran(&console);
    assert!(!failed, "{words}");
    assert!(seen.lock().unwrap().iter().any(|it| it == "UNLINK user:1"));
    assert!(stage.cx.update(|_, cx| keys.read(cx).key.is_none()), "the page closed");
}

fn cache(port: u16) -> Connection {
    let mut cache = Connection::new("1", "Cache", Kind::Redis);
    cache.host = "127.0.0.1".into();
    cache.port = Some(i64::from(port));
    cache.ssl_mode = SslMode::Disable;
    cache
}

fn set(field: &gpui::Entity<overterm_field::Field>, text: &str, stage: &mut Stage) {
    stage.cx.update(|_, cx| field.update(cx, |it, cx| it.set_text(text, cx)));
}

#[gpui::test]
fn a_keys_values_are_edited_in_place_and_a_new_key_made(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, seen) = standin(&runtime);
    let heard = |it: &str| seen.lock().unwrap().iter().any(|line| line == it);
    let mut stage = Stage::new(vec![cache(port)], cx);
    let console = stage.console("1");
    stage.update(|it, _, cx| {
        let connection = it.connection("1", cx).unwrap();
        it.connect(&connection, cx);
    });
    stage.until("open", |it| it.state("1") == Some(crate::session::State::Open));
    stage.press("redis keys");
    let keys = stage.cx.update(|_, cx| console.read(cx).keys.as_ref().unwrap().0.clone());
    stage.until("scanned", |it| it.cx.update(|_, cx| !keys.read(cx).keys.is_empty()));
    stage.press("key 0");
    let page = stage.cx.update(|_, cx| keys.read(cx).key.as_ref().unwrap().0.clone());
    stage.until("read", |it| it.cx.update(|_, cx| page.read(cx).rows.len() == 1));

    // A field's value, changed in place.
    stage.press("member 0");
    let field = stage.cx.update(|_, cx| page.read(cx).selected.as_ref().unwrap().1.clone());
    set(&field, "Grace", &mut stage);
    stage.press("save the value");
    // The stand-in hears it before the page has its answer.
    let has = |stage: &mut Stage, cells: &[&str]| {
        stage.cx.update(|_, cx| page.read(cx).rows.iter().any(|it| it.cells == cells))
    };
    stage.until("saved", |it| heard("HSET user:1 name Grace") && has(it, &["name", "Grace"]));
    let rows = stage.cx.update(|_, cx| page.read(cx).rows[0].cells.clone());
    assert_eq!(rows, ["name", "Grace"]);
    assert!(stage.confirming().is_none(), "an edit isn't asked, as in Swift");

    // A new field.
    stage.press("begin adding a value");
    let (first, second) = stage.cx.update(|_, cx| page.read(cx).adding.clone().unwrap());
    set(&first, "age", &mut stage);
    set(&second.unwrap(), "36", &mut stage);
    stage.press("add the value");
    // Answered, it is read again.
    let added = |it: &mut Stage| it.cx.update(|_, cx| page.read(cx).adding.is_none());
    stage.until("added", |it| heard("HSET user:1 age 36") && added(it));

    // Its expiry.
    stage.until("read again", |it| it.cx.update(|_, cx| !page.read(cx).is_reading()));
    stage.press("edit the ttl");
    stage.types("60");
    stage.keys("enter");
    stage.until("expires", |it| it.cx.update(|_, cx| page.read(cx).ttl == Some(60)));
    assert!(heard("EXPIRE user:1 60"));

    // A field removed, asked first.
    stage.press("member 0");
    assert!(stage.cx.update(|_, cx| page.read(cx).selected.is_some()), "chosen");
    stage.press("delete the value");
    stage.until("asked", |it| it.confirming().is_some());
    assert_eq!(stage.confirming().unwrap().title.as_ref(), "Delete “name”?");
    stage.press("say yes");
    let gone = |it: &mut Stage| {
        it.cx.update(|_, cx| page.read(cx).rows.iter().all(|row| row.cells[0] != "name"))
    };
    stage.until("removed", |it| heard("HDEL user:1 name") && gone(it));

    // Renamed, never over a key that is there.
    stage.press("begin renaming the key");
    let field = stage.cx.update(|_, cx| page.read(cx).rename_field.clone().unwrap());
    set(&field, "session:9", &mut stage);
    stage.press("rename the key");
    stage.until("refused", |it| it.cx.update(|_, cx| page.read(cx).error.is_some()));
    let error = stage.cx.update(|_, cx| page.read(cx).error.clone().unwrap());
    assert_eq!(error, "There is already a key “session:9”.");
    set(&field, "user:2", &mut stage);
    stage.press("rename the key");
    stage.until("renamed", |it| it.cx.update(|_, cx| page.read(cx).name == "user:2"));
    let listed = stage.cx.update(|_, cx| keys.read(cx).keys.iter().any(|it| it.name == "user:2"));
    assert!(listed, "the list calls it by its new name");

    // A new key: refused over one that is there, then made and opened.
    stage.press("back to the keys");
    stage.press("new key");
    let form = |stage: &mut Stage| {
        stage.cx.update(|_, cx| {
            let it = keys.read(cx).creating.as_ref().unwrap();
            (it.name.clone(), it.ttl.clone(), it.first.clone())
        })
    };
    let (name, ttl, first) = form(&mut stage);
    set(&name, "user:1", &mut stage);
    set(&first, "hello", &mut stage);
    stage.press("add the key");
    stage.until("refused", |it| {
        it.cx.update(|_, cx| keys.read(cx).creating.as_ref().is_some_and(|it| it.error.is_some()))
    });
    set(&name, "fresh", &mut stage);
    set(&ttl, "30", &mut stage);
    stage.press("add the key");
    stage.until("made", |_| heard("EXPIRE fresh 30"));
    assert!(heard("SET fresh hello"));
    stage.until("opened", |it| {
        it.cx.update(|_, cx| {
            keys.read(cx).key.as_ref().is_some_and(|(it, _)| it.read(cx).editor.is_some())
        })
    });
    let page = stage.cx.update(|_, cx| keys.read(cx).key.as_ref().unwrap().0.clone());
    let editor = stage.cx.update(|_, cx| page.read(cx).editor.clone().unwrap());
    set(&editor, "bye", &mut stage);
    stage.press("save the text");
    stage.until("saved", |_| heard("SET fresh bye KEEPTTL"));
}
