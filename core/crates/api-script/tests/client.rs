//! The client over a server of the test's own on 127.0.0.1: redirects,
//! cookies, an event stream, the timeout, headers as URLSession lists them.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use overterm_api::plan::Plan;
use overterm_api::response::Options;
use overterm_api_script::client::{self, Client};
use overterm_api_script::execution::Sender;
use overterm_net::Net;

fn answer(mut stream: TcpStream) {
    let mut reader = BufReader::new(stream.try_clone().expect("a stream"));
    let mut line = String::new();
    if reader.read_line(&mut line).is_err() {
        return;
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_owned();
    let path = parts.next().unwrap_or_default().to_owned();
    let mut cookie = String::new();
    let mut length = 0;
    loop {
        let mut header = String::new();
        if reader.read_line(&mut header).is_err() || header.trim().is_empty() {
            break;
        }
        let (name, value) = header.split_once(':').unwrap_or((&header, ""));
        if name.eq_ignore_ascii_case("cookie") {
            cookie = value.trim().to_owned();
        }
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    let _ = reader.read_exact(&mut body);
    let reply = |status: &str, headers: &[&str], body: &str| {
        let mut text =
            format!("HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n", body.len());
        for header in headers {
            text.push_str(header);
            text.push_str("\r\n");
        }
        text.push_str("\r\n");
        text.push_str(body);
        text
    };
    let text = match path.as_str() {
        "/login" => reply("302 Found", &["Location: /home", "Set-Cookie: session=abc; Path=/"], ""),
        "/post" => reply("303 See Other", &["Location: home"], ""),
        "/home" => reply(
            "200 OK",
            &["Content-Type: text/plain"],
            &format!("{method} cookie={cookie} body={}", String::from_utf8_lossy(&body)),
        ),
        "/loop" => reply("302 Found", &["Location: /loop"], ""),
        "/headers" => reply("200 OK", &["X-B: 1", "x-a: one", "X-A: two"], "ok"),
        "/stream" => reply(
            "200 OK",
            &["Content-Type: text/event-stream"],
            "event: hi\ndata: one\n\ndata: two\n\n",
        ),
        "/slow" => {
            thread::sleep(Duration::from_millis(1500));
            reply("200 OK", &[], "late")
        }
        _ => reply("404 Not Found", &[], "nothing"),
    };
    let _ = stream.write_all(text.as_bytes());
}

fn server() -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("an address").port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || answer(stream));
        }
    });
    format!("http://127.0.0.1:{port}")
}

fn plan(method: &str, url: &str, body: Option<&str>) -> Plan {
    Plan {
        method: method.into(),
        url: url.into(),
        headers: vec![("Content-Type".into(), "text/plain".into())],
        body: body.map(|it| it.as_bytes().to_vec()),
        ..Plan::default()
    }
}

#[test]
fn a_redirect_is_followed_and_its_cookie_kept() {
    let base = server();
    let client = Client::new(Net::new().expect("a network"));
    let response = client
        .send(&plan("GET", &format!("{base}/login"), None), &Options::default())
        .expect("an answer");
    assert_eq!(response.status, 200);
    assert_eq!(response.redirects, 1);
    assert_eq!(String::from_utf8_lossy(&response.body), "GET cookie=session=abc body=");
    assert_eq!(response.url.as_deref(), Some(format!("{base}/home").as_str()));
    assert_eq!(client.cookie_header(&format!("{base}/anything")).as_deref(), Some("session=abc"));
    // The next request carries it, and says so.
    let again = client
        .send(&plan("GET", &format!("{base}/home"), None), &Options::default())
        .expect("an answer");
    assert_eq!(again.sent_cookie.as_deref(), Some("session=abc"));
}

#[test]
fn a_post_redirected_by_a_303_is_a_get_without_its_body() {
    let base = server();
    let client = Client::new(Net::new().expect("a network"));
    let response = client
        .send(&plan("POST", &format!("{base}/post"), Some("payload")), &Options::default())
        .expect("an answer");
    assert_eq!(String::from_utf8_lossy(&response.body), "GET cookie= body=");
}

#[test]
fn redirects_not_followed_when_asked() {
    let base = server();
    let client = Client::new(Net::new().expect("a network"));
    let options = Options { follow_redirects: false, ..Options::default() };
    let response =
        client.send(&plan("GET", &format!("{base}/login"), None), &options).expect("an answer");
    assert_eq!(response.status, 302);
}

#[test]
fn endless_redirects_give_up() {
    let base = server();
    let client = Client::new(Net::new().expect("a network"));
    let error = client
        .send(&plan("GET", &format!("{base}/loop"), None), &Options::default())
        .expect_err("given up");
    assert_eq!(error, "The request was redirected too many times.");
}

#[test]
fn headers_are_listed_by_name_one_line_a_name() {
    let base = server();
    let client = Client::new(Net::new().expect("a network"));
    let response = client
        .send(&plan("GET", &format!("{base}/headers"), None), &Options::default())
        .expect("an answer");
    let names: Vec<&str> = response.headers.iter().map(|(name, _)| name.as_str()).collect();
    // Names come as hyper hands them, in lower case; URLSession keeps the server's.
    assert_eq!(names, ["connection", "content-length", "x-a", "x-b"]);
    assert_eq!(response.headers[2].1, "one, two");
}

#[test]
fn an_event_streams_events_come_as_they_come() {
    let base = server();
    let mut client = Client::new(Net::new().expect("a network"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    client.on_event =
        Some(Box::new(move |event| kept.lock().expect("a lock").push(event.data.clone())));
    let response = client
        .send(&plan("GET", &format!("{base}/stream"), None), &Options::default())
        .expect("an answer");
    let events = response.events.expect("events");
    assert_eq!(events.iter().map(|it| it.data.as_str()).collect::<Vec<_>>(), ["one", "two"]);
    assert_eq!(events[0].name.as_deref(), Some("hi"));
    assert_eq!(*seen.lock().expect("a lock"), ["one", "two"]);
}

#[test]
fn one_sends_events_go_to_its_own_listener() {
    use overterm_api_script::client::Telling;
    let base = server();
    let client = Client::new(Net::new().expect("a network"));
    let seen = Arc::new(Mutex::new(Vec::new()));
    let kept = seen.clone();
    let telling = Telling {
        client: &client,
        on_event: Box::new(move |event| kept.lock().expect("a lock").push(event.id)),
    };
    let response = telling
        .send(&plan("GET", &format!("{base}/stream"), None), &Options::default())
        .expect("an answer");
    assert_eq!(response.events.expect("events").len(), 2);
    assert_eq!(*seen.lock().expect("a lock"), [0, 1]);
}

#[test]
fn a_slow_answer_times_out() {
    let base = server();
    let client = Client::new(Net::new().expect("a network"));
    let options = Options { timeout: 0.3, ..Options::default() };
    let error =
        client.send(&plan("GET", &format!("{base}/slow"), None), &options).expect_err("timed out");
    assert_eq!(error, "The request timed out.");
}

#[test]
fn locations_resolved_and_methods_kept_as_browsers_do() {
    assert_eq!(client::resolve("http://h:8/a/b?q", "/c"), "http://h:8/c");
    assert_eq!(client::resolve("http://h:8/a/b?q", "c"), "http://h:8/a/c");
    assert_eq!(client::resolve("https://h/a", "//other/x"), "https://other/x");
    assert_eq!(client::resolve("https://h/a", "http://x/y"), "http://x/y");
    assert_eq!(client::redirected_method(307, "POST"), ("POST".into(), false));
    assert_eq!(client::redirected_method(302, "POST"), ("GET".into(), true));
    assert_eq!(client::redirected_method(303, "PUT"), ("GET".into(), true));
    assert_eq!(client::redirected_method(301, "PUT"), ("PUT".into(), false));
}
