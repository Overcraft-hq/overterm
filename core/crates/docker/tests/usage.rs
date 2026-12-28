//! The list's CPU and memory against the tests' own engine (Swift's
//! `DockerUsageTests`): each running container read once a round, a few at a
//! time, set against its read before — and nothing read while nobody wants
//! it. Never a person's Docker.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use overterm_docker::endpoint::Endpoint;
use overterm_docker::fake::{FakeContainer, FakeEngine, StatsAnswer};
use overterm_docker::model::{DockerModel, Options};
use overterm_docker::usage::{self, Timing, UsageMonitor};
use overterm_net::Net;

struct Fake {
    engine: FakeEngine,
    _folder: Option<tempfile::TempDir>,
}

#[cfg(unix)]
fn fake(containers: Vec<FakeContainer>) -> Fake {
    let folder = tempfile::tempdir().expect("a folder");
    let engine = FakeEngine::unix(&folder.path().join("docker.sock"), containers).expect("a fake");
    engine.hold_events();
    Fake { engine, _folder: Some(folder) }
}

#[cfg(not(unix))]
fn fake(containers: Vec<FakeContainer>) -> Fake {
    let engine = FakeEngine::tcp(containers).expect("a fake");
    engine.hold_events();
    Fake { engine, _folder: None }
}

fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn exited(id: &str) -> FakeContainer {
    let mut container = FakeContainer::new(id, id, "alpine");
    container.state = "exited".into();
    container
}

/// web and db running, old stopped; listed.
fn shop() -> (Fake, DockerModel, UsageMonitor) {
    let fake = fake(vec![
        FakeContainer::new("web", "web", "nginx"),
        FakeContainer::new("db", "db", "postgres:16"),
        exited("old"),
    ]);
    fake.engine.set_usage("web", 12.5, 96 << 20);
    fake.engine.set_usage("db", 40.0, 32 << 20);
    let host = fake.engine.host();
    let endpoint =
        Endpoint { address: Endpoint::address_of(&host), context: None, source: "test".into() };
    let mut options = Options::new(Net::new().unwrap(), Arc::new(move || Some(endpoint.clone())));
    options.retries = vec![Duration::from_millis(50)];
    options.burst = Duration::from_millis(20);
    let model = DockerModel::new(options);
    model.start();
    until("listed", || model.containers().len() == 3);
    let timing = Timing {
        interval: Duration::from_millis(100),
        first: Duration::from_millis(50),
        timeout: Duration::from_secs(5),
    };
    let monitor = UsageMonitor::with(model.clone(), timing);
    (fake, model, monitor)
}

fn stats_asked(fake: &Fake) -> Vec<String> {
    fake.engine
        .requests()
        .into_iter()
        .map(|it| it.path)
        .filter(|it| it.contains("/stats"))
        .collect()
}

fn cpu(monitor: &UsageMonitor, id: &str) -> f64 {
    monitor.usage(id).map_or(-1.0, |it| it.cpu_percent)
}

fn near(a: f64, b: f64) -> bool {
    (a - b).abs() < 0.01
}

#[test]
fn reads_are_capped_at_the_limit() {
    let (now, most) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (theirs, their_most) = (now.clone(), most.clone());
    let ids: Vec<String> = (0..12).map(|it| format!("c{it}")).collect();
    let read = usage::read(
        &ids,
        4,
        Duration::from_secs(5),
        || true,
        move |id, _| {
            let flying = theirs.fetch_add(1, Ordering::SeqCst) + 1;
            their_most.fetch_max(flying, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(30));
            theirs.fetch_sub(1, Ordering::SeqCst);
            (id != "c7").then(|| id[1..].parse::<usize>().unwrap())
        },
    );
    assert_eq!(read.len(), 11, "one came back with nothing");
    assert_eq!(read.get("c7"), None);
    assert_eq!(read.get("c11"), Some(&11));
    let most = most.load(Ordering::SeqCst);
    assert!(most <= 4, "{most} at once");
    assert!(most > 1, "read side by side");
}

#[test]
fn a_read_too_slow_is_given_up_on() {
    let started = Instant::now();
    let cancelled = Arc::new(Mutex::new(false));
    let seen = cancelled.clone();
    let ids = ["slow".to_owned(), "quick".to_owned()];
    let read = usage::read(
        &ids,
        4,
        Duration::from_millis(100),
        || true,
        move |id, cancel| {
            if id != "slow" {
                return Some(2);
            }
            let deadline = Instant::now() + Duration::from_secs(30);
            while !cancel.is_cancelled() && Instant::now() < deadline {
                std::thread::sleep(Duration::from_millis(5));
            }
            *seen.lock().unwrap() = cancel.is_cancelled();
            Some(1)
        },
    );
    assert_eq!(read.into_iter().collect::<Vec<_>>(), [("quick".to_owned(), 2)]);
    assert!(started.elapsed() < Duration::from_secs(5), "given up at its deadline, not waited for");
    until("cancelled", || *cancelled.lock().unwrap());
}

#[test]
fn it_reads_running_containers_while_wanted() {
    let (fake, _model, monitor) = shop();
    monitor.want();
    until("web's and db's use", || {
        near(cpu(&monitor, "web"), 12.5) && near(cpu(&monitor, "db"), 40.0)
    });
    assert_eq!(monitor.usage("web").unwrap().memory_bytes, 96 << 20);
    assert_eq!(monitor.usage("old"), None);
    let asked = stats_asked(&fake);
    assert!(
        !asked.iter().any(|it| it.contains("/containers/old/stats")),
        "a stopped one isn't asked"
    );
    assert!(!asked.is_empty());
    assert!(asked.iter().all(|it| it.contains("stats?one-shot=true&stream=false")), "{asked:?}");
    fake.engine.set_usage("web", 75.0, 10 << 20);
    until("and follows it", || near(cpu(&monitor, "web"), 75.0));
    monitor.unwant();
}

#[test]
fn a_stopped_container_drops_out() {
    let (fake, model, monitor) = shop();
    monitor.want();
    until("read", || monitor.usage("web").is_some());
    fake.engine.set_state("web", "exited");
    until("gone when it stops", || monitor.usage("web").is_none());
    fake.engine.set_state("web", "running");
    until("listed again", || model.container("web").is_some_and(|it| it.state == "running"));
    until("back when it starts", || monitor.usage("web").is_some());
    monitor.unwant();
}

/// A container whose stats never answer (its shim stopped): the round still
/// ends, the others are read, and its own number goes.
#[test]
fn a_read_that_hangs_fails_at_its_deadline() {
    let (fake, model, _) = shop();
    let timing = Timing {
        interval: Duration::from_millis(100),
        first: Duration::from_millis(50),
        timeout: Duration::from_millis(300),
    };
    let monitor = UsageMonitor::with(model, timing);
    monitor.want();
    until("read", || monitor.usage("web").is_some() && monitor.usage("db").is_some());
    fake.engine.set_stats_answer("web", StatsAnswer::Never);
    fake.engine.set_usage("db", 75.0, 10 << 20);
    // A round's values land only when it ends: db's new ones say it did.
    until("the others still read, and its last number goes", || {
        near(cpu(&monitor, "db"), 75.0) && monitor.usage("web").is_none()
    });
    fake.engine.set_stats_answer("web", StatsAnswer::Read);
    until("back once it answers", || monitor.usage("web").is_some());
    monitor.unwant();
}

/// Round by round: a failed read keeps what it showed one round, then a dash
/// — and never hurries the next round, as a first read does.
#[test]
fn failed_reads_show_a_dash_and_dont_hurry_the_rounds() {
    let (fake, model, monitor) = shop();
    assert!(monitor.round(), "read for the first time: the next round comes sooner");
    assert!(!monitor.round());
    assert!(monitor.usage("web").is_some());
    fake.engine.set_stats_answer("web", StatsAnswer::Failing);
    assert!(!monitor.round());
    assert!(monitor.usage("web").is_some(), "its last value outlives one failed round");
    assert!(!monitor.round());
    assert!(monitor.usage("web").is_none(), "not two: a dash, not an old number as if current");
    assert!(monitor.usage("db").is_some());

    fake.engine.add(FakeContainer::new("new", "new", "alpine"));
    until("listed", || model.container("new").is_some());
    assert!(monitor.round(), "its first read");
    fake.engine.set_stats_answer("new", StatsAnswer::Failing);
    assert!(!monitor.round(), "its second failed: no round a second after another for it");
    assert!(monitor.usage("new").is_none());

    fake.engine.set_stats_answer("web", StatsAnswer::Read);
    fake.engine.set_stats_answer("new", StatsAnswer::Read);
    monitor.round();
    assert!(monitor.usage("web").is_some(), "set against its read before the failures");
    assert!(monitor.usage("new").is_some());
}

#[test]
fn unwanted_it_stops() {
    let (fake, _model, monitor) = shop();
    let changes = monitor.subscribe();
    monitor.want();
    monitor.want();
    until("read", || monitor.usage("web").is_some());
    assert!(changes.try_iter().count() > 0, "its changes said");
    monitor.unwant();
    assert!(monitor.is_polling(), "another still wants it");
    monitor.unwant();
    assert!(!monitor.is_polling());
    assert!(monitor.by_container().is_empty(), "its values go at once");
    // Those on their way land; then nothing more is asked.
    std::thread::sleep(Duration::from_millis(150));
    let asked = stats_asked(&fake).len();
    std::thread::sleep(Duration::from_millis(400));
    assert_eq!(stats_asked(&fake).len(), asked);
    assert!(monitor.by_container().is_empty(), "and nothing came back");
}

#[test]
fn an_engine_gone_empties_it() {
    let (_fake, model, monitor) = shop();
    monitor.want();
    until("read", || monitor.usage("web").is_some());
    model.stop();
    assert!(
        monitor.by_container().is_empty(),
        "a stopped engine's use isn't shown as if it were there"
    );
    model.start();
    until("back with it, still wanted", || monitor.usage("web").is_some());
    monitor.unwant();
}
