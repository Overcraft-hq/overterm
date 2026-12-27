//! The SSH tunnel, against a stand-in ssh of the test's own: it writes down
//! what it was started with and listens on the local end it was given (or
//! fails as ssh would). Never the person's ssh, `~/.ssh` or a real host.
#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use overterm_database::connection::{Connection, Kind};
use overterm_database::tunnel::{self, Ssh, TestOptions, Tunnels};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Platform};

fn tunnelled() -> Connection {
    let mut connection =
        Connection::new("0A1B2C3D-0000-4000-8000-000000000001", "Behind", Kind::Postgres);
    connection.host = "acme-db".into();
    connection.port = Some(5432);
    connection.ssh_enabled = true;
    connection.ssh_host = "acme-bastion".into();
    connection
}

fn private_folder(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path).unwrap();
    std::fs::set_permissions(path, PermissionsExt::from_mode(0o700)).unwrap();
    path.to_owned()
}

#[test]
fn the_arguments_are_swifts() {
    let home = Path::new("/Users/someone");
    let words = tunnel::arguments(&tunnelled(), 61000, true, "none", home, &TestOptions::default());
    assert_eq!(
        words,
        [
            "-N",
            "-T",
            "-o",
            "ExitOnForwardFailure=yes",
            "-o",
            "ServerAliveInterval=30",
            "-o",
            "ServerAliveCountMax=3",
            "-o",
            "ConnectTimeout=15",
            "-o",
            "StrictHostKeyChecking=accept-new",
            "-o",
            "BatchMode=yes",
            "-o",
            "ControlMaster=no",
            "-o",
            "ControlPath=none",
            "-L",
            "127.0.0.1:61000:acme-db:5432",
            "acme-bastion",
        ]
    );

    let mut more = tunnelled();
    more.host = "fe80::1".into();
    more.port = None;
    more.ssh_port = Some(2222);
    more.ssh_key_file = "~/.ssh/bastion".into();
    more.ssh_user = "ops".into();
    let test = TestOptions {
        known_hosts: Some("/scratch/known".into()),
        options: vec!["-F".into(), "/dev/null".into()],
    };
    let words = tunnel::arguments(&more, 1, false, "/t/ot-run-1-a/db-0a1b2c3d", home, &test);
    let tail: Vec<&str> = words[13..].iter().map(String::as_str).collect();
    assert_eq!(
        tail,
        [
            "BatchMode=no",
            "-o",
            "ControlMaster=no",
            "-o",
            "ControlPath=/t/ot-run-1-a/db-0a1b2c3d",
            "-L",
            // No port: the kind's own.
            "127.0.0.1:1:[fe80::1]:5432",
            "-o",
            "UserKnownHostsFile=/scratch/known",
            "-p",
            "2222",
            "-i",
            "/Users/someone/.ssh/bastion",
            "-l",
            "ops",
            "-F",
            "/dev/null",
            "acme-bastion",
        ]
    );
    more.ssh_port = Some(22);
    assert!(!tunnel::arguments(&more, 1, true, "none", home, &test).contains(&"-p".to_owned()));
}

#[test]
fn the_control_path_names_the_run_and_only_in_a_private_folder() {
    let desk = tempfile::tempdir().unwrap();
    let desk = desk.path().canonicalize().unwrap();
    let id = "0A1B2C3D-0000";
    let private = private_folder(&desk.join("p"));
    let path = tunnel::control_path(id, "ot-run-42-abc", Some(&private));
    assert_eq!(path, format!("{}/ot-run-42-abc/db-0a1b2c3d", private.display()));
    assert!(!private.join("ot-run-42-abc").exists(), "nothing makes it");

    assert_eq!(tunnel::control_path(id, "ot-run-42-abc", None), "none");
    let open = desk.join("open");
    std::fs::create_dir(&open).unwrap();
    std::fs::set_permissions(&open, PermissionsExt::from_mode(0o777)).unwrap();
    assert_eq!(tunnel::control_path(id, "r", Some(&open)), "none", "others may write there");
    let link = desk.join("link");
    std::os::unix::fs::symlink(&private, &link).unwrap();
    assert_eq!(tunnel::control_path(id, "r", Some(&link)), "none", "a link never");
    let long = private_folder(&desk.join("d".repeat(90)));
    assert_eq!(tunnel::control_path(id, "r", Some(&long)), "none", "too long for a socket");
    let expanded = private_folder(&desk.join("a%b"));
    assert_eq!(tunnel::control_path(id, "r", Some(&expanded)), "none", "ssh would expand it");
}

#[test]
fn what_ssh_said_last_is_the_failure() {
    let said = "Warning: Permanently added 'h' (ED25519) to the list of known hosts.\r\n\
                ops@h: Permission denied (publickey).\r\n";
    assert_eq!(tunnel::failure(said, "x"), "SSH: ops@h: Permission denied (publickey).");
    assert_eq!(tunnel::failure("Warning: Permanently added 'h'\r\n  \n", "gone"), "SSH: gone");
}

/// Hosts named `refusing` fail as ssh does; any other listens on the `-L`
/// port, having written its arguments and what askpass prints.
fn stand_in(folder: &Path) -> PathBuf {
    let script = format!(
        r#"#!/bin/sh
printf '%s\n' "$*" > '{asked}'
if [ -n "$SSH_ASKPASS" ]; then "$SSH_ASKPASS" > '{secret}'; fi
case "$*" in
  *refusing*) printf "Warning: Permanently added 'refusing'\r\nops@refusing: Permission denied (publickey).\r\n" >&2; exit 255;;
esac
while [ $# -gt 0 ]; do
  if [ "$1" = "-L" ]; then forward="$2"; fi
  shift
done
port="${{forward#127.0.0.1:}}"; port="${{port%%:*}}"
exec /usr/bin/perl -MIO::Socket::INET -e '$s = IO::Socket::INET->new(LocalAddr => "127.0.0.1", LocalPort => $ARGV[0], Listen => 5, ReuseAddr => 1) or die "bind: $!"; while (1) {{ my $c = $s->accept; }}' "$port"
"#,
        asked = folder.join("asked").display(),
        secret = folder.join("secret").display(),
    );
    let path = folder.join("ssh");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
    path
}

fn eventually(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_tunnel_opens_once_its_local_end_answers_and_closes_with_its_ssh() {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let desk = tempfile::tempdir().unwrap();
    let desk = desk.path().canonicalize().unwrap();
    let scripts = private_folder(&desk.join("scripts"));
    let ssh =
        Ssh::new(platform.environment(), &desk, &scripts, Some(scripts.clone()), "ot-run-1-a")
            .program(stand_in(&desk))
            .test_options(TestOptions {
                known_hosts: None,
                options: vec!["-F".into(), "/dev/null".into()],
            });
    let tunnels = Tunnels::default();

    let opened = ssh.open(&processes, &tunnelled(), Some("hunter2"), &Cancel::new()).unwrap();
    let port = opened.local_port();
    let kept = tunnels.keep(opened);
    std::net::TcpStream::connect(("127.0.0.1", port)).expect("the local end takes connections");
    let asked = std::fs::read_to_string(desk.join("asked")).unwrap();
    assert!(asked.contains(&format!("-L 127.0.0.1:{port}:acme-db:5432")), "{asked}");
    assert!(asked.contains("BatchMode=no"), "a secret: ssh may ask, askpass answers");
    assert!(asked.contains(&format!("ControlPath={}/ot-run-1-a/db-0a1b2c3d", scripts.display())));
    assert!(asked.ends_with("-F /dev/null acme-bastion\n"), "{asked}");
    assert_eq!(std::fs::read_to_string(desk.join("secret")).unwrap(), "hunter2\n");
    let script = std::fs::read_to_string(scripts.join("ssh-askpass.sh")).unwrap();
    assert!(!script.contains("hunter2"), "the secret is never written");

    let listed = tunnels.listed();
    assert_eq!(listed.len(), 1);
    assert_eq!((listed[0].port, listed[0].name.as_str()), (port, "Behind"));
    assert_eq!(listed[0].connection, "0A1B2C3D-0000-4000-8000-000000000001");
    assert_eq!(listed[0].pid, kept.tunnel().pid());

    drop(kept);
    assert!(tunnels.listed().is_empty());
    eventually("its ssh ends with it", || {
        std::net::TcpStream::connect(("127.0.0.1", port)).is_err()
    });

    let (local, name) = tunnel::through(&tunnelled(), port);
    assert_eq!(
        (local.host.as_str(), local.port, name.as_str()),
        ("127.0.0.1", Some(i64::from(port)), "acme-db")
    );
}

#[test]
fn a_tunnel_ssh_refuses_says_why_and_without_a_secret_asks_nothing() {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let desk = tempfile::tempdir().unwrap();
    let desk = desk.path().canonicalize().unwrap();
    let ssh =
        Ssh::new(platform.environment(), &desk, &desk, None, "ot-run-1-a").program(stand_in(&desk));
    let mut refusing = tunnelled();
    refusing.ssh_host = "refusing".into();
    let error = ssh.open(&processes, &refusing, None, &Cancel::new()).unwrap_err();
    assert_eq!(error.to_string(), "SSH: ops@refusing: Permission denied (publickey).");
    let asked = std::fs::read_to_string(desk.join("asked")).unwrap();
    assert!(asked.contains("BatchMode=yes") && asked.contains("ControlPath=none"), "{asked}");
    assert!(!desk.join("secret").exists(), "no askpass without a secret");
}
