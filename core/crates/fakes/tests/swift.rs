//! The Swift scenarios' fakes, run from a Rust test. They need the Swift
//! program built first: `swift build --product OvertermFakes`, then
//! `cargo test -p overterm-fakes -- --ignored`.

#![cfg(target_os = "macos")]

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;

use overterm_fakes::swift::{self, Kind, SwiftFake};
use overterm_platform::process::{Processes, warden::Guard};
use overterm_platform::{App, Platform};

fn get(socket: &std::path::Path, path: &str) -> String {
    let mut stream = UnixStream::connect(socket).expect("a connection");
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n")
        .expect("asked");
    let mut answer = String::new();
    stream.read_to_string(&mut answer).expect("an answer");
    answer
}

#[test]
#[ignore = "needs `swift build --product OvertermFakes`"]
fn docker_and_kube_answer_and_end() {
    let processes = Processes::new(Guard::Nobody).expect("processes");
    let platform = Platform::isolated(App::PREVIEW).expect("an isolated run");
    let program = swift::program();
    assert!(program.exists(), "build it first: {}", program.display());

    let docker =
        SwiftFake::start(&processes, &platform, &program, Kind::Docker, true).expect("Docker");
    assert!(get(docker.socket(), "/_ping").starts_with("HTTP/1.1 200"));
    assert!(docker.tcp_port().is_some());
    let kube =
        SwiftFake::start(&processes, &platform, &program, Kind::Kube, false).expect("Kubernetes");
    assert!(get(kube.socket(), "/version").starts_with("HTTP/1.1 200"));

    let socket = docker.socket().to_owned();
    drop(docker);
    assert!(UnixStream::connect(&socket).is_err(), "gone with its value");
}
