//! The mock server on 127.0.0.1: an example served with its headers, a
//! delay, a 404 naming what it has, a body too large, the log, new routes,
//! and the port let go once stopped. Spoken to over a plain socket.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use overterm_api::mock::Route;
use overterm_api_script::mock_server::{BODY_LIMIT, LogEntry, MockServer, is_token};

const USER: &str = "meta {\n  name: Get user\n}\n\nget {\n  url: {{baseUrl}}/users/:id\n}\n\nexample {\n  name: Found\n  description: mock-delay: 150ms\n  request: {\n    url: {{baseUrl}}/users/:id\n    method: get\n  }\n  response: {\n    headers: {\n      Content-Type: application/json\n      Bad Name: x\n    }\n    status: {\n      code: 200\n      text: OK\n    }\n    body: {\n      type: json\n      content: '''\n        {\"id\": 7}\n      '''\n    }\n  }\n}\n";

/// One request, the connection closed after: the status line, headers and body.
fn ask(port: u16, head: &str, body: &[u8]) -> (String, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let request =
        format!("{head}\r\nHost: x\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", body.len());
    stream.write_all(request.as_bytes()).unwrap();
    let _ = stream.write_all(body);
    let mut answer = Vec::new();
    let _ = stream.read_to_end(&mut answer);
    let text = String::from_utf8_lossy(&answer).into_owned();
    let (head, body) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    (head.to_owned(), body.to_owned())
}

#[test]
fn an_example_is_served_and_logged() {
    let heard = Arc::new(Mutex::new(Vec::<LogEntry>::new()));
    let told = heard.clone();
    let route = Route::of_file(USER, "Get user", "users/Get user.bru").unwrap();
    let mut server = MockServer::start(vec![route], 0, move |entry| {
        told.lock().unwrap().push(entry.clone());
    })
    .unwrap();
    let port = server.port();
    assert_eq!(server.url(), format!("http://127.0.0.1:{port}"));

    let started = Instant::now();
    let (head, body) = ask(port, "GET /users/7 HTTP/1.1", b"");
    assert!(head.starts_with("HTTP/1.1 200 OK"), "{head}");
    assert!(head.to_lowercase().contains("content-type: application/json"), "{head}");
    assert!(!head.contains("Bad Name"), "a header HTTP can't carry is left out: {head}");
    assert_eq!(body.trim(), "{\"id\": 7}");
    assert!(started.elapsed() >= Duration::from_millis(150), "its delay kept");

    let (head, body) = ask(port, "POST /nothing HTTP/1.1", b"x");
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");
    assert!(body.contains("\"path\" : \"/users/:id\""), "{body}");

    let big = vec![b'a'; BODY_LIMIT + 1];
    let (head, _) = ask(port, "POST /users/7 HTTP/1.1", &big);
    assert!(head.starts_with("HTTP/1.1 413"), "{head}");

    let log = server.log();
    assert_eq!(log.len(), 2, "the 413 is no route's: {log:?}");
    assert_eq!(
        (log[0].method.as_str(), log[0].target.as_str(), log[0].status),
        ("GET", "/users/7", 200)
    );
    assert_eq!(
        log[0].why(),
        format!("GET /users/:id — “Found” — {} — after 150 ms", log[0].reason)
    );
    assert_eq!(heard.lock().unwrap().len(), 2, "each told as it was answered");
    server.clear_log();
    assert!(server.log().is_empty());

    // Its routes read again: the request answers nothing now.
    server.set_routes(Vec::new());
    let (head, _) = ask(port, "GET /users/7 HTTP/1.1", b"");
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");

    server.stop();
    assert_eq!(server.port(), 0);
    assert!(TcpStream::connect(("127.0.0.1", port)).is_err(), "the port let go");
}

#[test]
fn a_header_name_is_a_token() {
    assert!(is_token("X-Trace-Id"));
    assert!(!is_token("X Trace"));
    assert!(!is_token(""));
    assert!(!is_token("Ünï"));
}
