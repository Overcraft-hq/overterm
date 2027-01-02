//! Prometheus's graph and Loki's lines over a stand-in HTTP API in the test,
//! on 127.0.0.1, each path answered as the test says. No real server.

use std::sync::{Arc, Mutex};

use gpui::TestAppContext;
use overterm_database::connection::{Connection, Kind, SslMode};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

use super::{Stage, State};

/// What the stand-in heard: each request's path and query.
type Heard = Arc<Mutex<Vec<String>>>;

fn answer(path: &str) -> (u16, String) {
    let route = path.split('?').next().unwrap_or_default();
    let body = match route {
        "/api/v1/status/buildinfo" => r#"{"status":"success","data":{"version":"3.0.0"}}"#,
        "/api/v1/label/__name__/values" => r#"{"status":"success","data":["up","uptime_seconds"]}"#,
        "/api/v1/query_range" => {
            r#"{"status":"success","data":{"resultType":"matrix","result":[{"metric":{"__name__":"up","job":"api"},"values":[[1699996400,"1"],[1699996412,"0"]]},{"metric":{"__name__":"up","job":"db"},"values":[[1699996400,"1"]]}]}}"#
        }
        "/loki/api/v1/labels" => r#"{"status":"success","data":["app"]}"#,
        "/loki/api/v1/label/app/values" => r#"{"status":"success","data":["api","web"]}"#,
        // Backward: the first read; forward: what Live asks for after it.
        "/loki/api/v1/query_range" if path.contains("direction=forward") => {
            r#"{"status":"success","data":{"resultType":"streams","result":[{"stream":{"app":"api"},"values":[["1700000003000000000","level=error came later traceID=4bf92f3577b34da6a3ce929d0e0e4736"]]}]}}"#
        }
        "/loki/api/v1/query_range" => {
            r#"{"status":"success","data":{"resultType":"streams","result":[{"stream":{"app":"api"},"values":[["1700000002000000000","level=info started"],["1700000001000000000","level=warn slow disk"]]}]}}"#
        }
        _ => return (404, r#"{"status":"error","error":"not found"}"#.into()),
    };
    (200, body.into())
}

fn standin(runtime: &tokio::runtime::Runtime) -> (u16, Heard) {
    let listener = runtime.block_on(TcpListener::bind("127.0.0.1:0")).expect("a port");
    let port = listener.local_addr().unwrap().port();
    let heard: Heard = Arc::default();
    let seen = heard.clone();
    runtime.spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let seen = seen.clone();
            tokio::spawn(async move {
                let mut buffer = Vec::new();
                let mut chunk = [0u8; 4096];
                loop {
                    if let Some(end) = buffer.windows(4).position(|it| it == b"\r\n\r\n") {
                        let head = String::from_utf8_lossy(&buffer[..end]).into_owned();
                        buffer.drain(..end + 4);
                        let path = head.split(' ').nth(1).unwrap_or_default().to_owned();
                        seen.lock().unwrap().push(path.clone());
                        let (status, body) = answer(&path);
                        let reply = format!(
                            "HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                            body.len()
                        );
                        if socket.write_all(reply.as_bytes()).await.is_err() {
                            return;
                        }
                        continue;
                    }
                    match socket.read(&mut chunk).await {
                        Ok(0) | Err(_) => return,
                        Ok(read) => buffer.extend_from_slice(&chunk[..read]),
                    }
                }
            });
        }
    });
    (port, heard)
}

fn connection(id: &str, kind: Kind, port: u16) -> Connection {
    let mut connection = Connection::new(id, kind.title(), kind);
    connection.host = "127.0.0.1".into();
    connection.port = Some(i64::from(port));
    connection.ssl_mode = SslMode::Disable;
    connection
}

#[gpui::test]
fn a_promql_query_is_a_graph_over_the_window_picked(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, heard) = standin(&runtime);
    let mut stage = Stage::new(vec![connection("1", Kind::Prometheus, port)], cx);
    let console = stage.console("1");
    stage.run(&console, "up");
    let (words, failed) = stage.ran(&console);
    assert!(!failed, "{words}");
    stage.until("drawn", |it| it.cx.update(|_, cx| console.read(cx).observed.is_some()));
    let observed = stage.cx.update(|_, cx| console.read(cx).observed.as_ref().unwrap().0.clone());
    assert!(stage.cx.update(|_, cx| observed.read(cx).is_series()));
    stage.press("series Table");
    assert_eq!(stage.rows(&console).len(), 2, "a row a series in the table");
    // Another window: asked again over the last 6 hours.
    stage.cx.update(|_, cx| {
        console.update(cx, |it, cx| {
            it.set_range(overterm_database::observability::TimeRange::H6, cx);
        });
    });
    stage.until("asked again", |_| {
        heard.lock().unwrap().iter().filter(|it| it.starts_with("/api/v1/query_range")).count() == 2
    });
    let asked = heard.lock().unwrap().clone();
    let ranges: Vec<&String> =
        asked.iter().filter(|it| it.starts_with("/api/v1/query_range")).collect();
    assert!(ranges[1].contains("step=72"), "six hours in about 300 steps: {}", ranges[1]);
}

#[gpui::test]
fn loki_lines_are_filtered_by_level_and_followed_live(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, heard) = standin(&runtime);
    let mut stage = Stage::new(vec![connection("1", Kind::Loki, port)], cx);
    let console = stage.console("1");
    stage.run(&console, r#"{app="api"}"#);
    let (words, failed) = stage.ran(&console);
    assert!(!failed, "{words}");
    stage.until("shown", |it| it.cx.update(|_, cx| console.read(cx).observed.is_some()));
    let observed = stage.cx.update(|_, cx| console.read(cx).observed.as_ref().unwrap().0.clone());
    let lines = |stage: &mut Stage| {
        stage.cx.update(|_, cx| {
            observed.read(cx).lines().iter().map(|it| it.line.clone()).collect::<Vec<_>>()
        })
    };
    assert_eq!(lines(&mut stage), ["level=info started", "level=warn slow disk"]);
    stage.press("level warn");
    stage.press("live");
    assert!(stage.cx.update(|_, cx| observed.read(cx).is_live()));
    stage.until("a line came", |it| lines(it).len() == 3);
    assert!(lines(&mut stage)[0].starts_with("level=error came later"), "the newest on top");
    let forward = heard.lock().unwrap().iter().find(|it| it.contains("direction=forward")).cloned();
    let forward = forward.expect("Live asked for what came after");
    assert!(forward.contains("start=1700000002000000001"), "after the newest: {forward}");
    stage.press("stop live");
    assert!(!stage.cx.update(|_, cx| observed.read(cx).is_live()));
}

#[gpui::test]
fn a_loki_label_opens_to_its_values_and_one_is_queried(cx: &mut TestAppContext) {
    use crate::tree::Node;
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, heard) = standin(&runtime);
    let mut stage = Stage::new(vec![connection("1", Kind::Loki, port)], cx);
    stage.toggle();
    stage.update(|it, _, cx| it.toggle(&Node::Connection("1".into()), cx));
    stage.until("open", |it| it.state("1") == Some(crate::session::State::Open));
    let session = stage.cx.update(|_, cx| stage.hub.read(cx).session_of("1").cloned().unwrap());
    stage.until("its folders", |it| it.cx.update(|_, cx| !session.read(cx).schemas.is_empty()));
    let schema = stage.cx.update(|_, cx| session.read(cx).schemas[0].clone());
    stage.update(|it, _, cx| it.toggle(&Node::Schema("1".into(), schema.clone()), cx));
    stage.until("its labels", |it| {
        it.cx.update(|_, cx| session.read(cx).tables.get(&schema).is_some_and(|it| !it.is_empty()))
    });
    let label = Node::Table("1".into(), schema.clone(), "app".into());
    stage.update(|it, _, cx| it.toggle(&label, cx));
    stage.until("its values", |it| it.words().iter().any(|it| it == "web"));
    assert!(heard.lock().unwrap().iter().any(|it| it.starts_with("/loki/api/v1/label/app/values")));
    let value = Node::Value("1".into(), "app".into(), "api".into());
    stage.update(|it, window, cx| it.query_value(&value, window, cx));
    let console = stage.update(|it, _, _| it.consoles[0].clone());
    let text = stage.cx.update(|_, cx| console.read(cx).statement(cx));
    assert_eq!(text, r#"{app="api"}"#);
}

/// Its console offers the catalog's metric names.
#[gpui::test]
fn a_promql_console_completes_a_metric(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, _) = standin(&runtime);
    let mut stage = Stage::new(vec![connection("1", Kind::Prometheus, port)], cx);
    let console = stage.console("1");
    stage.run(&console, "up");
    assert!(!stage.ran(&console).1);
    assert_eq!(stage.offered(&console, "sum(|)", "up"), ["uptime_seconds"]);
}

/// Another page's: a pod's older lines, and a trace that a line tells of.
#[gpui::test]
fn another_page_reads_a_saved_loki_and_opens_a_trace(cx: &mut TestAppContext) {
    const TRACE: &str = "4bf92f3577b34da6a3ce929d0e0e4736";
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, heard) = standin(&runtime);
    let made = vec![
        connection("1", Kind::Loki, port),
        connection("2", Kind::Tempo, port),
        connection("3", Kind::Prometheus, port),
    ];
    let mut stage = Stage::new(made, cx);
    let hub = stage.hub.clone();
    let reads = |stage: &mut Stage, id: &str| {
        let query = r#"{pod="cart-7f9"}"#.to_owned();
        let times = (1_699_990_000.0, 1_700_000_003.0, 500);
        let read = stage.cx.update(|_, cx| crate::Databases::logs(&hub, id, query, times, cx));
        let answer = std::rc::Rc::new(std::cell::RefCell::new(None));
        let heard = answer.clone();
        let heard = stage.cx.spawn(async move |_| {
            heard.replace(Some(read.await));
        });
        stage.until("it answers", |_| answer.borrow().is_some());
        drop(heard);
        answer.take().unwrap()
    };
    let lines = reads(&mut stage, "1").unwrap();
    assert_eq!(lines.len(), 2);
    let asked = heard.lock().unwrap().iter().find(|it| it.contains("query_range")).cloned();
    let asked = asked.unwrap();
    assert!(asked.contains("limit=500") && asked.contains("start=1699990000000000000"), "{asked}");
    assert!(reads(&mut stage, "3").unwrap_err().contains("isn't a Loki connection"));
    assert!(reads(&mut stage, "gone").unwrap_err().contains("is gone"));

    stage.cx.update(|window, cx| crate::open_trace("2".into(), TRACE.into(), window, cx));
    stage.until("its console", |it| it.update(|it, _, _| !it.consoles.is_empty()));
    let console = stage.update(|it, _, _| it.consoles[0].clone());
    assert_eq!(stage.cx.update(|_, cx| console.read(cx).statement(cx)), TRACE);
    stage.until("it is asked for", |_| {
        heard.lock().unwrap().iter().any(|it| it.contains(&format!("traces/{TRACE}")))
    });
}

/// One that is reached by a forward: who knows its address is asked at each connect, and told
/// whether a person connects.
#[gpui::test]
fn a_connection_goes_where_it_answers_now(cx: &mut TestAppContext) {
    let runtime = tokio::runtime::Runtime::new().unwrap();
    let (port, _) = standin(&runtime);
    let made = vec![connection("1", Kind::Loki, 1), connection("2", Kind::Loki, 1)];
    let mut stage = Stage::new(made, cx);
    let hub = stage.hub.clone();
    let by = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let heard = by.clone();
    hub.update(&mut stage.cx, |it, _| {
        it.set_reaches(std::rc::Rc::new(move |it, by_a_person, _| {
            heard.borrow_mut().push((it.id.clone(), by_a_person));
            let there = Connection { port: Some(port.into()), ..it.clone() };
            Some(gpui::Task::ready(match by_a_person {
                true => Ok(there),
                false => Err("Only you start it.".into()),
            }))
        }));
    });
    let sessions: Vec<_> = stage.cx.update(|_, cx| {
        let all = hub.read(cx).connections();
        hub.update(cx, |it, cx| all.iter().map(|of| it.session(of, cx)).collect())
    });
    sessions[0].update(&mut stage.cx, |it, cx| it.open(cx));
    sessions[1].update(&mut stage.cx, |it, cx| it.open_for(false, cx));
    let state =
        |stage: &Stage, at: usize| sessions[at].read_with(&stage.cx, |it, _| it.state.clone());
    stage.until("it is connected", |it| state(it, 0) == State::Open);
    stage.until(
        "it is refused",
        |it| matches!(state(it, 1), State::Failed(why) if why.contains("Only you")),
    );
    assert_eq!(*by.borrow(), [("1".to_owned(), true), ("2".to_owned(), false)]);
    // What is saved stays as it was.
    assert_eq!(hub.read_with(&stage.cx, |it, _| it.connection("1").unwrap().port), Some(1));
}
