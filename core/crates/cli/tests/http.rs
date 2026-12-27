//! The command over HTTP to a bridge of the test's own: the pane's path, its
//! token in the Authorization header and nowhere else, the message's body.

use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::TcpListener;
use std::sync::mpsc;

use overterm_cli::http::Http;
use overterm_net::Net;
use serde_json::Value;

/// Answers one request with `answer`, and hands over what it was asked.
fn bridge(answer: &'static str) -> (u16, mpsc::Receiver<(String, Vec<String>, Value)>) {
    let listener = TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = listener.local_addr().expect("its address").port();
    let (told, heard) = mpsc::channel();
    std::thread::spawn(move || {
        let (stream, _) = listener.accept().expect("a connection");
        let mut reader = BufReader::new(stream.try_clone().expect("a copy"));
        let mut line = String::new();
        reader.read_line(&mut line).expect("its first line");
        let target = line.split(' ').nth(1).unwrap_or("").to_owned();
        let mut headers = Vec::new();
        let mut length = 0;
        loop {
            let mut header = String::new();
            reader.read_line(&mut header).expect("a header");
            let header = header.trim_end().to_owned();
            if header.is_empty() {
                break;
            }
            if let Some(value) = header.to_lowercase().strip_prefix("content-length:") {
                length = value.trim().parse().expect("a length");
            }
            headers.push(header);
        }
        let mut body = vec![0; length];
        reader.read_exact(&mut body).expect("the body");
        let _ = told.send((target, headers, serde_json::from_slice(&body).unwrap_or(Value::Null)));
        let mut stream = stream;
        let _ = write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
            answer.len()
        );
    });
    (port, heard)
}

#[test]
fn a_call_reaches_the_panes_bridge_with_its_token() {
    let (port, heard) = bridge(
        r#"{"jsonrpc":"2.0","id":1,"result":{"content":[{"type":"text","text":"Plan.md"}]}}"#,
    );
    let environment = |name: &str| match name {
        "OVERTERM_MCP_URL" => Some(format!("http://127.0.0.1:{port}/mcp/tab-7")),
        "OVERTERM_MCP_TOKEN" => Some("made-up-token".to_owned()),
        _ => None,
    };
    let words: Vec<String> =
        ["call", "notes_search", r#"query:="plan""#].iter().map(|it| (*it).to_owned()).collect();
    let outcome =
        overterm_cli::run(&words, &environment, &Http(Net::new().expect("the network")), &Vec::new);
    assert_eq!((outcome.out.as_str(), outcome.code), ("Plan.md\n", 0), "{outcome:?}");
    let (target, headers, body) = heard.recv().expect("asked");
    assert_eq!(target, "/mcp/tab-7");
    assert!(
        headers.iter().any(|it| it == "authorization: Bearer made-up-token"
            || it == "Authorization: Bearer made-up-token"),
        "{headers:?}"
    );
    assert!(
        headers.iter().any(|it| it.to_lowercase() == format!("host: 127.0.0.1:{port}")),
        "{headers:?}"
    );
    assert_eq!(body["method"], "tools/call");
    assert_eq!(body["params"]["arguments"]["query"], "plan");
    assert_eq!(body["params"]["_meta"]["overterm/caller"], "cli");
}

#[test]
fn nobody_at_the_address_says_so() {
    let port =
        TcpListener::bind("127.0.0.1:0").expect("a port").local_addr().expect("its address").port();
    let environment = |name: &str| match name {
        "OVERTERM_MCP_URL" => Some(format!("http://127.0.0.1:{port}/mcp/x")),
        "OVERTERM_MCP_TOKEN" => Some("t0ken".to_owned()),
        _ => None,
    };
    let outcome = overterm_cli::run(
        &["tools".to_owned()],
        &environment,
        &Http(Net::new().expect("the network")),
        &Vec::new,
    );
    assert_eq!(outcome.code, 3);
    assert!(
        outcome.err.contains(&format!("isn't answering at 127.0.0.1:{port}")),
        "{}",
        outcome.err
    );
}
