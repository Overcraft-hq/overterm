//! Docker's engine, started where an isolated run reaches it.

use std::io::{Read, Write};

use overterm_fakes::docker::{self, FakeContainer};
use overterm_platform::{App, Folder, Platform};

#[test]
fn the_engine_serves_an_isolated_run_where_it_says() {
    let platform = Platform::isolated(App::PREVIEW).expect("isolated");
    let engine = docker::engine(&platform, vec![FakeContainer::new("c1", "web", "nginx:1")])
        .expect("an engine");
    let host = engine.host();
    if cfg!(unix) {
        let runtime = platform.folders().path(Folder::Runtime);
        assert_eq!(host, format!("unix://{}", runtime.join(docker::SOCKET).display()));
    } else {
        assert!(host.starts_with("tcp://127.0.0.1:"), "{host}");
    }
    let mut connection = connect(&host);
    connection
        .write_all(b"GET /_ping HTTP/1.1\r\nHost: docker\r\nConnection: close\r\n\r\n")
        .expect("asked");
    let mut answer = String::new();
    let _ = connection.read_to_string(&mut answer);
    assert!(answer.starts_with("HTTP/1.1 200"), "{answer}");
    assert_eq!(engine.requests()[0].path, "/_ping");
}

#[cfg(unix)]
fn connect(host: &str) -> std::os::unix::net::UnixStream {
    std::os::unix::net::UnixStream::connect(host.trim_start_matches("unix://")).expect("there")
}

#[cfg(not(unix))]
fn connect(host: &str) -> std::net::TcpStream {
    std::net::TcpStream::connect(host.trim_start_matches("tcp://")).expect("there")
}
