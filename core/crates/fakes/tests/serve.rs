//! The shape a fake keeps: where it listens, what it answers, and its end.

use std::io::{BufRead, BufReader, Write};

use overterm_fakes::place::{self, Connection, Place};
use overterm_fakes::serve::{Log, Server};
use overterm_platform::{App, Platform};

/// Says each line back, and logs it.
fn echo(log: &Log<String>) -> impl Fn(Connection) + Send + Sync + 'static {
    let log = log.clone();
    move |connection| {
        let Ok(mut writer) = connection.try_clone() else { return };
        for line in BufReader::new(connection).lines() {
            let Ok(line) = line else { break };
            log.push(line.clone());
            if writeln!(writer, "{line}").is_err() {
                break;
            }
        }
    }
}

fn ask(place: &Place, line: &str) -> String {
    let mut connection = place.connect().expect("a connection");
    writeln!(connection, "{line}").expect("written");
    let mut answer = String::new();
    BufReader::new(connection).read_line(&mut answer).expect("an answer");
    answer.trim_end().to_owned()
}

#[test]
fn on_the_loopback_alone() {
    let log = Log::new();
    let bound = place::on_loopback().expect("bound");
    let Place::Loopback(address) = bound.place().clone() else { panic!("not on the loopback") };
    assert!(address.ip().is_loopback());
    let server = Server::start(bound, echo(&log));
    assert_eq!(ask(server.place(), "ping"), "ping");
    assert_eq!(ask(server.place(), "again"), "again");
    assert_eq!(log.all(), ["ping", "again"]);
}

#[test]
fn dropped_it_answers_no_more() {
    let server = Server::start(place::on_loopback().expect("bound"), echo(&Log::new()));
    let place = server.place().clone();
    drop(server);
    // The port may be the system's again; what is there is not the fake.
    let answered = place.connect().ok().map(|mut connection| {
        let _ = writeln!(connection, "ping");
        let mut answer = String::new();
        let _ = BufReader::new(connection).read_line(&mut answer);
        answer
    });
    assert_ne!(answered.as_deref(), Some("ping\n"));
}

#[cfg(unix)]
#[test]
fn on_a_socket_of_the_tests_own() {
    let platform = Platform::isolated(App::PREVIEW).expect("an isolated run");
    let log = Log::new();
    let bound = place::on_socket(&platform, "echo.sock").expect("bound");
    let path = bound.place().socket().expect("a socket").to_owned();
    assert!(path.starts_with(platform.folders().path(overterm_platform::Folder::Runtime)));
    let server = Server::start(bound, echo(&log));
    assert_eq!(ask(server.place(), "ping"), "ping");
    drop(server);
    assert!(!path.exists(), "its socket goes with it");
}

#[test]
fn a_sockets_name_is_short_and_only_a_name() {
    let platform = Platform::isolated(App::PREVIEW).expect("an isolated run");
    for name in ["", "a/b", "..", &"x".repeat(place::LONGEST_NAME + 1)] {
        assert!(place::socket_path(&platform, name).is_err(), "{name:?}");
    }
    assert!(place::socket_path(&platform, &"x".repeat(place::LONGEST_NAME)).is_ok());
}
