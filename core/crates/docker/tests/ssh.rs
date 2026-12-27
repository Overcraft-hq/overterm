//! A remote engine over ssh, against a stand-in ssh of the test's own: it
//! writes down what it is asked, answers the socket query and `-G`, and
//! "forwards" by linking the local end to the tests' fake engine. Never the
//! person's ssh, `~/.ssh` or a real host.
#![cfg(unix)]

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use overterm_answers::{load, text};
use overterm_docker::endpoint::{Endpoint, SshTarget};
use overterm_docker::engine::Engine;
use overterm_docker::fake::{FakeContainer, FakeEngine};
use overterm_docker::ssh::{self, Forwards, Ssh};
use overterm_net::Net;
use overterm_platform::process::Processes;
use overterm_platform::process::warden::Guard;
use overterm_platform::{App, Platform};
use serde_json::json;

#[test]
fn arguments_and_what_is_read_of_ssh_answer_as_swift_does() {
    load("docker", "ssh-arguments").check(|input| {
        let target = SshTarget::parse(text(input, "url")).expect("a target");
        json!({
            "forward": ssh::arguments(&target, text(input, "local"), text(input, "remote"), &[]),
            "socketQuery": ssh::socket_query(&target, &[]),
        })
    });
    let sockets = load("docker", "ssh-remote-socket");
    sockets.check(|input| json!(ssh::remote_socket_from_output(text(input, "output"))));
    sockets.survives("output", 64, ssh::remote_socket_from_output);
    let names = load("docker", "ssh-host-name");
    names.check(|input| json!(ssh::host_name_from_config(text(input, "config"))));
    names.survives("config", 64, ssh::host_name_from_config);
}

#[test]
fn what_ssh_said_last_its_notices_left_out() {
    let said = "Warning: Permanently added 'h' (ED25519) to the list of known hosts.\r\n\
                ci@h: Permission denied (publickey).\r\n";
    assert_eq!(ssh::said(said, "x"), "ci@h: Permission denied (publickey).");
    assert_eq!(ssh::said("Warning: Permanently added 'h'\r\n  \n", "fallback"), "fallback");
    let target = SshTarget::parse("ssh://ci@build.example").unwrap();
    assert_eq!(ssh::key(&target).len(), 8);
    assert_eq!(ssh::key(&target), ssh::key(&target.clone()), "the same each run");
}

/// The stand-in: hosts named `unreachable.*` refuse the key, `ends.*` can't
/// bind, any other forwards to `engine`.
fn stand_in(folder: &Path, engine: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let asked = folder.join("asked");
    let script = format!(
        r#"#!/bin/sh
printf '%s\n' "$*" >> '{asked}'
case "$*" in
  *unreachable.example*) printf 'ssh: connect to host unreachable.example port 22: Connection refused\r\n' >&2; exit 255;;
esac
case " $* " in
  *" -G "*) echo "user ci"; echo "hostname build.internal"; exit 0;;
  *"docker context inspect"*) echo "unix:///remote/docker.sock"; exit 0;;
esac
case "$*" in
  *ends.example*) echo "bind: Address already in use" >&2; exit 1;;
esac
while [ $# -gt 0 ]; do
  if [ "$1" = "-L" ]; then forward="$2"; fi
  shift
done
/bin/ln -s '{engine}' "${{forward%%:*}}"
echo "channel 2: open failed: connect failed: Permission denied" >&2
exec /bin/sleep 1000
"#,
        asked = asked.display(),
        engine = engine.display(),
    );
    let path = folder.join("ssh");
    std::fs::write(&path, script).unwrap();
    std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
    path
}

fn asked(folder: &Path) -> Vec<String> {
    std::fs::read_to_string(folder.join("asked"))
        .unwrap_or_default()
        .lines()
        .map(str::to_owned)
        .collect()
}

fn eventually(what: &str, done: impl Fn() -> bool) {
    let until = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < until, "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn endpoint(host: &str) -> Endpoint {
    Endpoint { address: Endpoint::address_of(host), context: None, source: "test".to_owned() }
}

#[test]
fn a_remote_engine_is_reached_through_its_forward_opened_again_when_it_goes() {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().canonicalize().unwrap();
    let fake = FakeEngine::unix(
        &folder.join("engine.sock"),
        vec![FakeContainer::new("aaaa", "web", "nginx")],
    )
    .unwrap();
    let program = stand_in(&folder, &folder.join("engine.sock"));
    let ssh = Ssh::new(platform.environment(), &folder, &folder, |key| {
        format!("ot-docker-1-a-{key}.sock")
    })
    .program(program)
    .options(vec!["-F".to_owned(), "/dev/null".to_owned()]);
    let forwards = Arc::new(Forwards::new(processes.clone(), ssh));
    let net = Net::new().unwrap();

    let engine = Engine::reaching(&net, endpoint("ssh://ci@build.example:2222"), &forwards);
    assert_eq!(block_on(engine.ping()).expect("a ping over the forward"), "1.44");
    let names: Vec<String> =
        block_on(engine.containers(true)).unwrap().iter().map(|it| it.name()).collect();
    assert_eq!(names, ["web"]);
    assert!(fake.requests().iter().any(|it| it.path == "/v1.44/containers/json?all=1"));

    let target = SshTarget::parse("ssh://ci@build.example:2222").unwrap();
    let local = forwards.ssh().local_socket(&target);
    let lines = asked(&folder);
    assert_eq!(lines.len(), 2, "the socket query, then one forward for every request: {lines:?}");
    assert!(lines[0].starts_with("-T -o BatchMode=yes"), "{}", lines[0]);
    assert!(
        lines[0].contains("-F /dev/null -l ci -p 2222 -- build.example docker context inspect")
    );
    assert!(lines[1].starts_with("-N -T -o BatchMode=yes"), "{}", lines[1]);
    assert!(
        lines[1].ends_with(&format!(
            "-L {}:/remote/docker.sock -l ci -p 2222 -- build.example",
            local.display()
        )),
        "{}",
        lines[1]
    );
    eventually("the host's refusal heard", || {
        forwards.refusal(&target).as_deref() == Some("connect failed: Permission denied")
    });

    // Its ssh gone (the computer slept), the next request opens another.
    let first = forwards.forward(&target).unwrap();
    first.service().close();
    eventually("its ssh ended", || !first.is_open());
    assert!(forwards.refusal(&target).is_none(), "nothing open says nothing");
    assert_eq!(block_on(engine.ping()).expect("a ping over the new forward"), "1.44");
    let forwards_opened = asked(&folder).iter().filter(|it| it.starts_with("-N ")).count();
    assert_eq!(forwards_opened, 2);

    assert_eq!(forwards.host_name(&target).as_deref(), Some("build.internal"));
    assert!(asked(&folder).last().unwrap().starts_with("-G -F /dev/null -l ci -p 2222 --"));

    forwards.close_all();
    eventually("the local end removed", || std::fs::symlink_metadata(&local).is_err());
    assert!(forwards.refusal(&target).is_none());
}

#[test]
fn a_socket_named_in_the_target_is_not_asked_for() {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().canonicalize().unwrap();
    let _fake = FakeEngine::unix(&folder.join("engine.sock"), Vec::new()).unwrap();
    let program = stand_in(&folder, &folder.join("engine.sock"));
    let ssh = Ssh::new(platform.environment(), &folder, &folder, |key| format!("d-{key}.sock"))
        .program(program);
    let forwards = Arc::new(Forwards::new(processes, ssh));
    let engine =
        Engine::reaching(&Net::new().unwrap(), endpoint("ssh://h/run/own.sock"), &forwards);
    assert_eq!(block_on(engine.ping()).unwrap(), "1.44");
    let lines = asked(&folder);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains(":/run/own.sock -- h"), "{}", lines[0]);
    forwards.close_all();
}

#[test]
fn what_ssh_says_when_it_fails_is_the_engines_error() {
    let platform = Platform::isolated(App::OVERTERM).unwrap();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let folder = tempfile::tempdir().unwrap();
    let folder = folder.path().canonicalize().unwrap();
    let program = stand_in(&folder, &folder.join("none.sock"));
    let ssh = Ssh::new(platform.environment(), &folder, &folder, |key| format!("d-{key}.sock"))
        .program(program);
    let forwards = Arc::new(Forwards::new(processes, ssh));
    let net = Net::new().unwrap();

    let refused = Engine::reaching(&net, endpoint("ssh://ci@unreachable.example"), &forwards);
    let error = block_on(refused.ping()).expect_err("ssh can't get in");
    assert_eq!(
        (error.status, error.message.as_str()),
        (0, "SSH: ssh: connect to host unreachable.example port 22: Connection refused")
    );
    assert_eq!(asked(&folder).len(), 1, "no forward tried after the query failed");

    let ends = Engine::reaching(&net, endpoint("ssh://ends.example"), &forwards);
    let error = block_on(ends.ping()).expect_err("the forward ends");
    assert_eq!(error.message, "SSH: bind: Address already in use");

    // Without forwards, an ssh host is no address.
    let plain = Engine::new(&net, endpoint("ssh://h"));
    let error = block_on(plain.ping()).expect_err("unreached");
    assert_eq!(error.message, "ssh://h isn't an address Overterm reaches yet.");
}
