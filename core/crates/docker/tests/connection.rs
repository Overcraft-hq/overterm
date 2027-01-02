//! The client against the tests' own engine (`overterm_docker::fake`), over
//! a unix socket where the system has them and over TCP everywhere. Never a
//! person's Docker.

use futures::executor::block_on;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::{ContainerAction, Engine, LogOptions};
use overterm_docker::fake::{FakeContainer, FakeEngine};
use overterm_docker::frames::Stream;
use overterm_docker::stats::Usage;
use overterm_net::{Cancel, Net};

fn containers() -> Vec<FakeContainer> {
    let mut web = FakeContainer::new("aaaa1111", "web", "nginx:1.27");
    web.log = vec![
        (false, "listening on :80".to_owned()),
        (true, "a warning".to_owned()),
        (false, "GET / 200".to_owned()),
    ];
    let mut shell = FakeContainer::new("bbbb2222", "shell", "alpine");
    shell.tty = true;
    shell.log = vec![(false, "$ ls".to_owned()), (false, "bin etc".to_owned())];
    vec![web, shell]
}

fn engine(net: &Net, fake: &FakeEngine) -> Engine {
    let endpoint = Endpoint {
        address: Endpoint::address_of(&fake.host()),
        context: None,
        source: "DOCKER_HOST".to_owned(),
    };
    Engine::new(net, endpoint)
}

fn exercise(fake: &FakeEngine) {
    let net = Net::new().expect("a network");
    let engine = engine(&net, fake);

    // The engine's version is older than the client's: it wins.
    assert_eq!(block_on(engine.ping()).expect("a ping"), "1.44");
    assert_eq!(engine.version_wanting("1.48"), "1.44");
    let info = block_on(engine.info()).expect("info");
    assert_eq!(info.platform().map(|it| it.to_string()).as_deref(), Some("linux/arm64"));

    let listed = block_on(engine.containers(true)).expect("the containers");
    assert_eq!(listed.iter().map(|it| it.name()).collect::<Vec<_>>(), ["web", "shell"]);
    let paths: Vec<String> = fake.requests().iter().map(|it| it.path.clone()).collect();
    assert!(paths.contains(&"/v1.44/containers/json?all=1".to_owned()), "{paths:?}");

    let detail = block_on(engine.container("aaaa1111")).expect("inspect");
    assert_eq!(detail["Config"]["Tty"], false);
    let missing = block_on(engine.container("missing")).expect_err("no such container");
    assert_eq!((missing.status, missing.message.as_str()), (404, "No such container: missing"));

    // A framed log, cut anywhere, comes back whole and on its streams.
    let mut log =
        block_on(engine.logs("aaaa1111", &LogOptions::default(), &Cancel::new())).expect("a log");
    let mut chunks = Vec::new();
    while let Some(next) = log.next_blocking() {
        chunks.extend(next.expect("chunks"));
    }
    let texts: Vec<(bool, String)> =
        chunks.iter().map(|it| (it.stream == Stream::Stderr, it.text.clone())).collect();
    assert_eq!(
        texts,
        [
            (false, "2026-01-01T00:00:00.000000000Z listening on :80\n".to_owned()),
            (true, "2026-01-01T00:00:01.000000000Z a warning\n".to_owned()),
            (false, "2026-01-01T00:00:02.000000000Z GET / 200\n".to_owned()),
        ]
    );
    let lines: Vec<String> = chunks
        .iter()
        .flat_map(|chunk| chunk.lines(true, None, None))
        .map(|line| line.message)
        .collect();
    assert_eq!(lines, ["listening on :80", "a warning", "GET / 200"]);

    // A TTY's plain bytes, joined up to the last newline.
    let options = LogOptions { tty: true, ..LogOptions::default() };
    let mut log = block_on(engine.logs("bbbb2222", &options, &Cancel::new())).expect("a log");
    let mut text = String::new();
    while let Some(next) = log.next_blocking() {
        text.extend(next.expect("chunks").into_iter().map(|it| it.text));
    }
    assert_eq!(
        text,
        "2026-01-01T00:00:00.000000000Z $ ls\n2026-01-01T00:00:01.000000000Z bin etc\n"
    );

    let mut stats = block_on(engine.stats("aaaa1111", &Cancel::new())).expect("stats");
    let mut usages = Vec::new();
    while let Some(sample) = stats.next_blocking() {
        usages.push(Usage::of(&sample.expect("a sample")));
    }
    assert_eq!(usages.iter().map(Usage::cpu_label).collect::<Vec<_>>(), ["20.0%", "30.0%"]);
    assert_eq!(usages[0].memory_label(), "1 MB");

    let mut events = block_on(engine.events(&Cancel::new())).expect("events");
    let mut verbs = Vec::new();
    while let Some(event) = events.next_blocking() {
        verbs.push(event.expect("an event").verb());
    }
    assert_eq!(verbs, ["start", "die"]);

    block_on(engine.perform(ContainerAction::Stop, "aaaa1111")).expect("a stop");
    assert_eq!(fake.container("aaaa1111").map(|it| it.state).as_deref(), Some("exited"));
    assert!(
        fake.requests()
            .iter()
            .any(|it| it.method == "POST" && it.path == "/v1.44/containers/aaaa1111/stop?t=10")
    );

    // A read-only engine refuses a write before it is sent; reads go on.
    let before = fake.requests().len();
    engine.set_write_refusal(Some("This engine is read-only here.".to_owned()));
    let refused = block_on(engine.remove_container("aaaa1111", true, false)).expect_err("refused");
    assert_eq!((refused.status, refused.message.as_str()), (0, "This engine is read-only here."));
    assert_eq!(fake.requests().len(), before);
    assert_eq!(block_on(engine.images()).expect("images")[0].tags(), ["fake:latest"]);
    engine.set_write_refusal(None);
    block_on(engine.remove_container("aaaa1111", true, false)).expect("removed");
    assert!(fake.container("aaaa1111").is_none());

    assert_eq!(block_on(engine.volumes()).expect("volumes")[0].name, "data");
    assert_eq!(block_on(engine.networks()).expect("networks")[0].name, "bridge");
}

#[cfg(unix)]
#[test]
fn over_a_unix_socket() {
    let folder = tempfile::tempdir().expect("a folder");
    let fake =
        FakeEngine::unix(&folder.path().join("d.sock"), containers()).expect("the fake engine");
    exercise(&fake);
}

#[test]
fn over_tcp() {
    let fake = FakeEngine::tcp(containers()).expect("the fake engine");
    exercise(&fake);
}

#[test]
fn a_newer_engine_is_spoken_to_in_the_clients_version() {
    let fake = FakeEngine::tcp(containers()).expect("the fake engine");
    fake.set_api_version("1.51");
    let net = Net::new().expect("a network");
    let engine = engine(&net, &fake);
    assert_eq!(block_on(engine.ping()).expect("a ping"), "1.47");
    assert_eq!(engine.version_wanting("1.48"), "1.48");
    block_on(engine.containers(false)).expect("the containers");
    assert!(fake.requests().iter().any(|it| it.path == "/v1.48/containers/json"));
}

#[test]
fn an_engine_that_isnt_there_says_so() {
    let net = Net::new().expect("a network");
    let folder = tempfile::tempdir().expect("a folder");
    let host = if cfg!(unix) {
        format!("unix://{}", folder.path().join("none.sock").display())
    } else {
        "tcp://127.0.0.1:1".to_owned()
    };
    let engine = Engine::new(
        &net,
        Endpoint { address: Endpoint::address_of(&host), context: None, source: "test".to_owned() },
    );
    let error = block_on(engine.ping()).expect_err("nothing there");
    assert_eq!(error.status, 0);
    let ssh = Engine::new(
        &net,
        Endpoint {
            address: Endpoint::address_of("ssh://ci@build.example"),
            context: None,
            source: "test".to_owned(),
        },
    );
    assert!(block_on(ssh.ping()).is_err());
}

/// Docker's default on Windows is reached as a named pipe; elsewhere there
/// are none, and the ping says so rather than that it isn't supported.
#[cfg(not(windows))]
#[test]
fn a_named_pipe_engine_is_windows_alone() {
    let endpoint = Endpoint {
        address: Endpoint::address_of("npipe:////./pipe/docker_engine"),
        context: None,
        source: "test".to_owned(),
    };
    let net = Net::new().unwrap();
    let error = block_on(Engine::new(&net, endpoint).ping()).expect_err("no pipe here");
    assert!(
        error.message.contains(r"\\.\pipe\docker_engine is a Windows named pipe"),
        "{}",
        error.message
    );
}
