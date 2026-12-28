//! A WebSocket against a server of the test's own on 127.0.0.1: the
//! handshake, messages both ways, a ping answered, a close, a refusal.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use overterm_api::response::Options;
use overterm_api::websocket::WebSocketPlan;
use overterm_api_script::websocket::{self, Decoder, Event, Message};
use overterm_net::Net;

/// A server frame: unmasked.
fn server_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = vec![0x80 | opcode, payload.len() as u8];
    out.extend_from_slice(payload);
    out
}

fn serve(mut stream: TcpStream, refuse: bool, seen: mpsc::Sender<String>) {
    let mut reader = BufReader::new(stream.try_clone().expect("a stream"));
    let mut key = String::new();
    let mut protocol = None;
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
            break;
        }
        if let Some((name, value)) = line.split_once(':') {
            if name.eq_ignore_ascii_case("sec-websocket-key") {
                key = value.trim().to_owned();
            }
            if name.eq_ignore_ascii_case("sec-websocket-protocol") {
                protocol = value.trim().split(',').next().map(|it| it.trim().to_owned());
            }
        }
    }
    if refuse {
        let _ = stream
            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    }
    let mut answer = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n",
        websocket::accept(&key)
    );
    if let Some(protocol) = protocol {
        answer.push_str(&format!("Sec-WebSocket-Protocol: {protocol}\r\n"));
    }
    answer.push_str("\r\n");
    stream.write_all(answer.as_bytes()).expect("written");
    stream.write_all(&server_frame(0x1, b"welcome")).expect("written");
    stream.write_all(&server_frame(0x9, b"are you there")).expect("written");
    stream.write_all(&server_frame(0x2, &[0xff, 0x00])).expect("written");
    let mut decoder = Decoder::default();
    let mut buffer = [0; 4096];
    loop {
        let Ok(count) = reader.read(&mut buffer) else { return };
        if count == 0 {
            return;
        }
        decoder.feed(&buffer[..count]);
        while let Ok(Some(message)) = decoder.next_message() {
            match message {
                Message::Text(text) => {
                    let _ = seen.send(format!("text {text}"));
                    let reply = format!("echo: {text}");
                    let _ = stream.write_all(&server_frame(0x1, reply.as_bytes()));
                    if text == "bye" {
                        let mut close = 4000u16.to_be_bytes().to_vec();
                        close.extend_from_slice(b"done");
                        let _ = stream.write_all(&server_frame(0x8, &close));
                    }
                }
                Message::Pong => {
                    let _ = seen.send("pong".into());
                }
                Message::Close(code, _) => {
                    let _ = seen.send(format!("close {code}"));
                    return;
                }
                _ => {}
            }
        }
    }
}

fn server(refuse: bool) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("an address").port();
    let (seen, heard) = mpsc::channel();
    thread::spawn(move || {
        if let Some(Ok(stream)) = listener.incoming().next() {
            serve(stream, refuse, seen);
        }
    });
    (format!("ws://127.0.0.1:{port}/chat"), heard)
}

fn plan(url: &str) -> WebSocketPlan {
    WebSocketPlan {
        url: url.into(),
        headers: vec![
            ("Sec-WebSocket-Protocol".into(), "chat, superchat".into()),
            ("X-Client".into(), "Ada".into()),
        ],
        messages: Vec::new(),
        keep_alive: None,
    }
}

fn next(events: &mpsc::Receiver<Event>) -> Event {
    events.recv_timeout(Duration::from_secs(5)).expect("an event")
}

#[test]
fn messages_go_both_ways_and_the_server_closes() {
    let (url, heard) = server(false);
    let (tell, events) = mpsc::channel();
    let socket = websocket::connect(
        &Net::new().expect("a network"),
        &plan(&url),
        &Options::default(),
        "Overterm/dev",
        move |event| {
            let _ = tell.send(event);
        },
    )
    .expect("opened");
    match next(&events) {
        Event::Opened { subprotocol, status, .. } => {
            assert_eq!(subprotocol.as_deref(), Some("chat"));
            assert_eq!(status, 101);
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(next(&events), Event::Received { text: "welcome".into(), bytes: None });
    assert_eq!(
        next(&events),
        Event::Received { text: String::new(), bytes: Some(2) },
        "binary, not UTF-8"
    );
    assert_eq!(
        heard.recv_timeout(Duration::from_secs(5)).expect("a pong"),
        "pong",
        "the server's ping answered"
    );
    socket.send("hello").expect("sent");
    assert_eq!(heard.recv_timeout(Duration::from_secs(5)).expect("seen"), "text hello");
    assert_eq!(next(&events), Event::Received { text: "echo: hello".into(), bytes: None });
    socket.send("bye").expect("sent");
    assert_eq!(next(&events), Event::Received { text: "echo: bye".into(), bytes: None });
    assert_eq!(next(&events), Event::Closed { code: 4000, reason: "done".into() });
    assert!(socket.send("after").is_err(), "nothing goes once it closed");
}

#[test]
fn closing_says_so_once() {
    let (url, heard) = server(false);
    let (tell, events) = mpsc::channel();
    let socket = websocket::connect(
        &Net::new().expect("a network"),
        &plan(&url),
        &Options::default(),
        "Overterm/dev",
        move |event| {
            let _ = tell.send(event);
        },
    )
    .expect("opened");
    assert!(matches!(next(&events), Event::Opened { .. }));
    socket.close();
    let mut closed = 0;
    while let Ok(event) = events.recv_timeout(Duration::from_millis(500)) {
        if matches!(event, Event::Closed { .. }) {
            closed += 1;
        }
    }
    assert_eq!(closed, 1);
    let mut said = Vec::new();
    while let Ok(line) = heard.recv_timeout(Duration::from_millis(500)) {
        said.push(line);
    }
    assert!(said.contains(&"close 1000".to_owned()), "{said:?}");
}

#[test]
fn a_refused_handshake_says_how() {
    let (url, _) = server(true);
    let error = websocket::connect(
        &Net::new().expect("a network"),
        &plan(&url),
        &Options::default(),
        "Overterm/dev",
        |_| {},
    )
    .err()
    .expect("refused");
    assert_eq!(error, "The server answered the handshake 403 Forbidden.");
}

#[test]
fn frames_read_back_and_fragments_put_together() {
    let mut decoder = Decoder::default();
    let first = websocket::frame(0x1, b"hel", [1, 2, 3, 4]);
    let mut fragment = first.clone();
    fragment[0] &= 0x7F;
    decoder.feed(&fragment);
    assert_eq!(decoder.next_message(), Ok(None));
    let mut rest = websocket::frame(0x0, b"lo", [9, 9, 9, 9]);
    decoder.feed(&rest[..3]);
    assert_eq!(decoder.next_message(), Ok(None), "half a frame waits");
    decoder.feed(&rest.split_off(3));
    assert_eq!(decoder.next_message(), Ok(Some(Message::Text("hello".into()))));
    assert_eq!(
        websocket::accept("dGhlIHNhbXBsZSBub25jZQ=="),
        "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=",
        "RFC 6455's own example"
    );
}
