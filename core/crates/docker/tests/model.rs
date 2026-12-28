//! The app's Docker (`overterm_docker::model`) against the tests' own engine
//! (`overterm_docker::fake`): on a unix socket where the system has them,
//! else TCP on the loopback; never a person's Docker, never the `docker`
//! CLI — a runtime's status is the test's own answer (Swift's
//! `DockerModelTests`).

use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use overterm_database::connection::{Connection, Kind};
use overterm_database::origin::{Origin, Place};
use overterm_docker::database::address::{EngineConnection, address};
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::ContainerAction;
use overterm_docker::fake::{FakeContainer, FakeEngine, FakeImage};
use overterm_docker::model::{Change, DockerModel, Options, Resource};
use overterm_docker::runtime::{Runtime, Status};
use overterm_net::Net;

/// The engine, and the folder its socket is in while it serves.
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

fn endpoint_at(host: &str) -> Endpoint {
    Endpoint { address: Endpoint::address_of(host), context: None, source: "test".to_owned() }
}

/// Quick retries and poll, so a test waits milliseconds for what the app
/// waits seconds.
fn options(endpoint: Option<Endpoint>) -> Options {
    let mut options =
        Options::new(Net::new().expect("a network"), Arc::new(move || endpoint.clone()));
    options.retries = vec![Duration::from_millis(50)];
    options.poll = Duration::from_millis(100);
    options.burst = Duration::from_millis(20);
    options.patience = Duration::from_secs(5);
    options
}

fn model(fake: &Fake) -> DockerModel {
    DockerModel::new(options(Some(endpoint_at(&fake.engine.host()))))
}

fn until(what: &str, done: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done() {
        assert!(Instant::now() < deadline, "never: {what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

fn running(model: &DockerModel) -> bool {
    matches!(model.connection(), EngineConnection::Running(_))
}

fn names(model: &DockerModel) -> Vec<String> {
    model.containers().iter().map(|it| it.name()).collect()
}

fn lists(fake: &Fake) -> usize {
    fake.engine.requests().iter().filter(|it| it.path.contains("/containers/json")).count()
}

fn pings(fake: &Fake) -> usize {
    fake.engine.requests().iter().filter(|it| it.path == "/_ping").count()
}

fn drain(changes: &Receiver<Change>) -> Vec<Change> {
    changes.try_iter().collect()
}

fn helper(id: &str) -> FakeContainer {
    let mut container = FakeContainer::new(id, "overterm-helper", "alpine");
    container.labels.insert("overterm.helper".into(), "1".into());
    container
}

fn test_run(id: &str, name: &str) -> FakeContainer {
    let mut container = FakeContainer::new(id, name, "postgres:16");
    container.labels.insert("org.testcontainers".into(), "true".into());
    container.labels.insert("org.testcontainers.sessionId".into(), "3f2a9b1c-0000".into());
    container
}

#[test]
fn it_connects_lists_groups_and_follows_the_events() {
    let fake = fake(vec![
        FakeContainer::new("w", "web", "nginx"),
        FakeContainer::new("d", "shop-db-1", "postgres:16").service("shop", "db", "/work/shop"),
        helper("h"),
        test_run("t", "pg-test"),
    ]);
    let model = model(&fake);
    let changes = model.subscribe();
    assert_eq!(model.connection(), EngineConnection::Off);
    model.start();
    until("running", || running(&model));
    assert_eq!(model.connection(), EngineConnection::Running("1.44".into()));
    until("listed", || !model.containers().is_empty());
    let shown = model.snapshot();
    assert_eq!(names(&model), ["pg-test", "shop-db-1", "web"], "by name, the helper left out");
    assert_eq!(shown.projects.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["shop"]);
    assert_eq!(shown.loose.iter().map(|it| it.name()).collect::<Vec<_>>(), ["web"]);
    assert_eq!(shown.testcontainers.len(), 1, "the test's run, in no project");
    assert_eq!(shown.runtime, Runtime::Engine);
    assert_eq!(shown.runtime_status, Status::Running);
    assert_eq!(shown.info.and_then(|it| it.operating_system).as_deref(), Some("Fake Engine"));
    assert_eq!(model.projects_in("/work/shop").len(), 1);
    assert_eq!(model.container("shop-db-1").map(|it| it.id), Some("d".into()));
    let said = drain(&changes);
    assert!(said.contains(&Change::Connection) && said.contains(&Change::Containers), "{said:?}");

    until("the events followed", || fake.engine.event_streams() == 1);
    fake.engine.add(FakeContainer::new("n", "new", "redis"));
    until("the new one listed", || names(&model).contains(&"new".to_owned()));
    let said = drain(&changes);
    assert!(
        said.iter().any(|it| matches!(it, Change::Event(event) if event.action == "create")),
        "{said:?}"
    );
    fake.engine.remove("n");
    until("the gone one gone", || !names(&model).contains(&"new".to_owned()));

    // A burst is a list or two, not one an event.
    let before = lists(&fake);
    for _ in 0..10 {
        fake.engine.emit("container", "health_status: healthy", "w");
    }
    std::thread::sleep(Duration::from_millis(300));
    let read = lists(&fake) - before;
    assert!((1..10).contains(&read), "{read} lists for a burst of ten");
    // A volume's or a network's event doesn't read the containers.
    let before = lists(&fake);
    fake.engine.emit("volume", "create", "data");
    fake.engine.emit("network", "create", "n1");
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(lists(&fake), before);
    model.stop();
    assert_eq!(model.connection(), EngineConnection::Off);
    assert!(model.containers().is_empty() && model.snapshot().projects.is_empty());
    until("the stream given up", || fake.engine.event_streams() == 0);
}

#[test]
fn a_look_watches_without_polling_and_ends_with_the_last() {
    let fake = fake(vec![FakeContainer::new("w", "web", "nginx")]);
    let model = model(&fake);
    model.look();
    model.look();
    until("listed for a look", || names(&model) == ["web"]);
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(lists(&fake), 1, "no poll for a look");
    model.end_look();
    assert!(running(&model), "another still looks");
    model.end_look();
    assert_eq!(model.connection(), EngineConnection::Off);
    assert!(!model.is_watching() && model.containers().is_empty());

    // Started by someone else, it isn't the lookers' to end.
    model.start();
    model.look();
    model.end_look();
    assert!(model.is_watching());
    until("running", || running(&model));
    model.stop();

    // A remote engine's ssh isn't opened for a look.
    let remote = DockerModel::new(options(Some(endpoint_at("ssh://dev@build.example"))));
    remote.look();
    assert!(!remote.is_watching());
    remote.end_look();
}

#[test]
fn shown_it_polls_until_the_last_hide() {
    let fake = fake(vec![FakeContainer::new("w", "web", "nginx")]);
    let model = model(&fake);
    model.show();
    model.show();
    assert_eq!(model.viewer_count(), 2);
    until("polled", || lists(&fake) >= 4);
    model.hide();
    let still = lists(&fake);
    until("polled while one shows", || lists(&fake) > still);
    model.hide();
    std::thread::sleep(Duration::from_millis(150));
    let after = lists(&fake);
    std::thread::sleep(Duration::from_millis(350));
    assert_eq!(lists(&fake), after, "no poll once hidden");
    assert!(running(&model), "the watch goes on");
}

#[cfg(unix)]
#[test]
fn an_engine_not_there_is_said_and_retried_until_it_is() {
    let folder = tempfile::tempdir().expect("a folder");
    let path = folder.path().join("docker.sock");
    let model = DockerModel::new(options(Some(endpoint_at(&format!("unix://{}", path.display())))));
    model.start();
    until("down", || matches!(model.connection(), EngineConnection::Down(_)));
    assert_eq!(
        model.connection(),
        EngineConnection::Down(format!(
            "Docker Engine isn't running — no socket at {}.",
            path.display()
        ))
    );
    assert!(model.is_watching(), "retried");
    let engine =
        FakeEngine::unix(&path, vec![FakeContainer::new("w", "web", "nginx")]).expect("a fake");
    engine.hold_events();
    until("connected at a retry", || running(&model));
    until("listed", || names(&model) == ["web"]);

    // It goes away: its socket stays, nothing answers there.
    drop(engine);
    until("down again", || matches!(model.connection(), EngineConnection::Down(_)));
    assert!(model.containers().is_empty(), "an engine gone lists nothing");
    let said = match model.connection() {
        EngineConnection::Down(said) => said,
        other => panic!("{other:?}"),
    };
    assert!(
        said == "Docker Engine stopped answering."
            || said == format!("Docker Engine isn't answering at unix://{}.", path.display()),
        "{said}"
    );
}

#[test]
fn events_that_end_are_an_engine_gone_and_it_is_asked_again() {
    let fake = fake(vec![FakeContainer::new("w", "web", "nginx")]);
    let model = model(&fake);
    model.start();
    until("following", || fake.engine.event_streams() == 1 && running(&model));
    let changes = model.subscribe();
    let before = pings(&fake);
    fake.engine.end_events();
    until("reconnected", || pings(&fake) > before && fake.engine.event_streams() == 1);
    until("running", || running(&model));
    let said = drain(&changes);
    assert!(said.contains(&Change::Connection), "{said:?}");
    until("listed again", || names(&model) == ["web"]);
}

#[test]
fn docker_off_is_off_and_a_replaced_engine_is_used() {
    let fake = fake(vec![FakeContainer::new("w", "web", "nginx")]);
    let model = DockerModel::new(options(None));
    assert_eq!(model.target(), None);
    model.start();
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(model.connection(), EngineConnection::Off);
    assert!(model.engine().is_none());
    // A scenario's own engine in place of the setting's.
    model.use_endpoint(Some(endpoint_at(&fake.engine.host())));
    until("running on the fake", || running(&model));
    assert_eq!(model.endpoint(), Some(endpoint_at(&fake.engine.host())));
    model.use_endpoint(None);
    until("on none", || model.endpoint().is_none());
    assert_eq!(model.connection(), EngineConnection::Off);
}

#[cfg(unix)]
#[test]
fn docker_desktop_resting_is_asked_quietly_never_pinged() {
    let folder = tempfile::tempdir().expect("a folder");
    let run = folder.path().join(".docker/run");
    std::fs::create_dir_all(&run).expect("a folder");
    let path = run.join("docker.sock");
    let engine =
        FakeEngine::unix(&path, vec![FakeContainer::new("w", "web", "nginx")]).expect("a fake");
    engine.hold_events();
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    let status = Arc::new(Mutex::new(Status::Paused));
    let asked = Arc::new(AtomicUsize::new(0));
    let mut options = options(Some(endpoint_at(&format!("unix://{}", path.display()))));
    let (answer, count) = (status.clone(), asked.clone());
    options.runtime_status = Some(Arc::new(move |runtime, _| {
        assert_eq!(runtime, Runtime::DockerDesktop);
        count.fetch_add(1, Ordering::SeqCst);
        *answer.lock().unwrap()
    }));
    let model = DockerModel::new(options);
    model.look();
    until("resting", || {
        model.connection()
            == EngineConnection::Down("Docker Desktop is resting (Resource Saver).".into())
    });
    assert_eq!(model.snapshot().runtime_status, Status::Paused);
    assert!(engine.requests().is_empty(), "never woken by a ping");
    *status.lock().unwrap() = Status::Stopped;
    until("stopped", || {
        model.connection() == EngineConnection::Down("Docker Desktop isn't running.".into())
    });
    // Someone shows Docker: now it is pinged.
    model.show();
    until("running once shown", || running(&model));
    assert_eq!(model.snapshot().runtime, Runtime::DockerDesktop);
    model.hide();
    model.end_look();
}

#[test]
fn an_action_lists_at_once_and_a_read_only_engine_refuses_it() {
    let fake = fake(vec![FakeContainer::new("w", "web", "nginx")]);
    let model = model(&fake);
    model.start();
    until("listed", || names(&model) == ["web"]);
    model.perform(ContainerAction::Stop, "w").expect("stopped");
    assert_eq!(model.container("w").map(|it| it.state).as_deref(), Some("exited"), "at once");
    model.rename("w", "site").ok();
    model.remove("w", true, false).expect("removed");
    assert!(model.containers().is_empty(), "at once");

    let mut refusing = options(Some(endpoint_at(&fake.engine.host())));
    refusing.write_refusal = Arc::new(|_| Some("This engine is read-only here.".to_owned()));
    let read_only = DockerModel::new(refusing);
    fake.engine.add(FakeContainer::new("x", "other", "nginx"));
    read_only.start();
    until("listed", || names(&read_only) == ["other"]);
    let before = fake.engine.requests().iter().filter(|it| it.method != "GET").count();
    let refused = read_only.perform(ContainerAction::Stop, "x").expect_err("refused");
    assert_eq!(refused.message, "This engine is read-only here.");
    let after = fake.engine.requests().iter().filter(|it| it.method != "GET").count();
    assert_eq!(after, before, "never sent");

    let off = DockerModel::new(options(None));
    assert_eq!(
        off.perform(ContainerAction::Stop, "x").expect_err("off").message,
        "Docker isn't running."
    );
}

#[test]
fn a_ping_never_answered_is_given_up() {
    // Takes the connection, says nothing.
    let silent = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
    let port = silent.local_addr().expect("its port").port();
    let mut options = options(Some(endpoint_at(&format!("tcp://127.0.0.1:{port}"))));
    options.patience = Duration::from_millis(300);
    let model = DockerModel::new(options);
    model.start();
    until("given up", || matches!(model.connection(), EngineConnection::Down(_)));
    assert_eq!(
        model.connection(),
        EngineConnection::Down(format!("Docker Engine isn't answering at tcp://127.0.0.1:{port}."))
    );
    model.stop();
}

#[test]
fn a_saved_connections_container_is_found_through_it() {
    let mut db =
        FakeContainer::new("d", "shop-db-1", "postgres:16").service("shop", "db", "/work/shop");
    db.ports = vec![(5432, Some(15432))];
    db.env = vec!["POSTGRES_PASSWORD=secret".into()];
    let fake = fake(vec![db]);
    let model = model(&fake);
    let mut connection =
        Connection::new("1F2E3D4C-0000-4000-8000-000000000001", "shop db", Kind::Postgres);
    connection.host = "localhost".into();
    connection.port = Some(5432);
    let place = Place::Compose {
        project: "shop".into(),
        service: "db".into(),
        folder: "/work/shop".into(),
    };
    connection.origin = Some(Origin::new(place, None));
    let found = block_on(address(&connection, &model, true, None))
        .unwrap_or_else(|it| panic!("{}", it.words));
    assert_eq!(found.port, 15432);
    assert!(!model.is_watching(), "watched for the lookup alone, as Swift's is: ended with it");
}

#[test]
fn the_last_handle_gone_ends_the_watch() {
    let fake = fake(vec![]);
    let model = model(&fake);
    let other = model.clone();
    model.start();
    until("following", || fake.engine.event_streams() == 1);
    drop(model);
    assert!(other.is_watching(), "a clone is the same model");
    drop(other);
    until("given up", || fake.engine.event_streams() == 0);
}

fn reads(fake: &Fake, path: &str) -> usize {
    fake.engine.requests().iter().filter(|it| it.path.contains(path)).count()
}

#[test]
fn images_volumes_and_networks_are_read_while_wanted() {
    let fake = fake(vec![FakeContainer::new("w", "web", "nginx")]);
    let model = model(&fake);
    let changes = model.subscribe();
    model.want(Resource::Images);
    model.want(Resource::Volumes);
    model.want(Resource::Networks);
    assert!(model.is_wanted(Resource::Images));
    until("read", || {
        !model.images().is_empty() && !model.volumes().is_empty() && !model.networks().is_empty()
    });
    let tags = |model: &DockerModel| {
        model.images().iter().map(|it| it.tags().join(",")).collect::<Vec<_>>()
    };
    assert_eq!(tags(&model), ["fake:latest"]);
    let volumes: Vec<String> = model.volumes().iter().map(|it| it.short_name()).collect();
    assert_eq!(volumes, ["cache", "data", "0123456789ab"], "named first, each by name");
    assert_eq!(model.snapshot().disk_usage.and_then(|it| it.layers_size), Some(1000));
    let networks: Vec<String> = model.networks().iter().map(|it| it.name.clone()).collect();
    assert_eq!(networks, ["shop_default", "bridge"], "Docker's own last");
    let said = drain(&changes);
    for resource in [Resource::Images, Resource::Volumes, Resource::Networks] {
        assert!(said.contains(&Change::Resource(resource)), "{said:?}");
    }

    // An image's event reads the images again; untagged ones go last.
    until("following", || fake.engine.event_streams() == 1);
    fake.engine.add_image(FakeImage {
        id: "sha256:9999".into(),
        tags: vec![],
        architecture: "arm64".into(),
        digests: Vec::new(),
    });
    fake.engine.add_image(FakeImage::new("sha256:1111", "alpine:3", "arm64"));
    until("pulled", || model.images().len() == 3);
    assert_eq!(tags(&model), ["alpine:3", "fake:latest", ""]);
    // Wanted no more: its events read nothing.
    model.unwant(Resource::Images);
    assert!(!model.is_wanted(Resource::Images));
    std::thread::sleep(Duration::from_millis(100));
    let before = reads(&fake, "/images/json");
    fake.engine.remove_image("sha256:9999");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(reads(&fake, "/images/json"), before);
    let before = reads(&fake, "/system/df");
    fake.engine.emit("volume", "create", "more");
    until("the volumes read again", || reads(&fake, "/system/df") > before);
    model.stop();
    assert!(model.images().is_empty() && model.volumes().is_empty() && model.networks().is_empty());
    assert_eq!(model.snapshot().disk_usage, None);
}

#[test]
fn a_want_keeps_a_look_watching() {
    let fake = fake(vec![FakeContainer::new("w", "web", "nginx")]);
    let model = model(&fake);
    model.look();
    model.want(Resource::Networks);
    model.end_look();
    assert!(model.is_watching(), "a section still wants its networks");
    until("read", || !model.networks().is_empty());
}

fn amd64(fake: &Fake) -> FakeContainer {
    fake.engine.add_image(FakeImage::new("sha256:amd", "legacy:1", "amd64"));
    let mut container = FakeContainer::new("old", "legacy", "legacy:1");
    container.image_id = "sha256:amd".into();
    container
}

#[test]
fn a_platform_is_read_for_what_shows_it_once_till_an_image_event() {
    let fake = fake(vec![FakeContainer::new("w", "web", "nginx")]);
    let container = amd64(&fake);
    fake.engine.add(container);
    let model = model(&fake);
    model.start();
    until("listed", || model.containers().len() == 2);
    until("the engine's platform", || model.engine_platform().is_some());
    assert_eq!(model.engine_platform().map(|it| it.to_string()).as_deref(), Some("linux/arm64"));
    let legacy = model.container("legacy").expect("listed");
    let web = model.container("web").expect("listed");
    assert_eq!(model.platform_key_of(&legacy), "sha256:amd#0");
    model.want_platform_of(&legacy);
    model.want_platform_of(&web);
    until("read", || model.platform_of(&legacy).is_some() && model.platform_of(&web).is_some());
    assert_eq!(model.platform_of(&legacy).map(|it| it.to_string()).as_deref(), Some("linux/amd64"));
    assert_eq!(
        model.emulation_of(&legacy).map(|it| it.title()).as_deref(),
        Some("Emulated: linux/amd64 on a linux/arm64 engine")
    );
    assert_eq!(model.emulation_of(&web), None, "native");
    assert_eq!(
        model.emulation_of_image(Some("sha256:amd")).map(|it| it.image.to_string()).as_deref(),
        Some("linux/amd64")
    );
    until("kept to what its image said", || {
        model.snapshot().container_platforms.contains_key("old")
    });
    assert_eq!(model.platform_key_of(&legacy), "old", "settled");
    let inspected = reads(&fake, "/images/sha256:amd/json");
    assert_eq!(inspected, 1);
    model.want_platform(Some("sha256:amd"));
    model.want_platform(Some("sha256:0000"));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(reads(&fake, "/images/sha256:amd/json"), 1, "asked once till an image event");

    // An image event: what shows asks again once the burst settles.
    until("following", || fake.engine.event_streams() == 1);
    fake.engine.emit("image", "tag", "sha256:0000");
    until("a new epoch", || model.snapshot().platform_epoch == 1);
    assert_eq!(model.platform_key(Some("sha256:0000")), "sha256:0000#1");
    model.want_platform(Some("sha256:0000"));
    until("read again", || reads(&fake, "/images/sha256:0000/json") == 2);
    model.stop();
    assert!(
        model.snapshot().platforms.is_empty() && model.snapshot().container_platforms.is_empty()
    );
}

#[test]
fn an_agent_waits_for_the_platforms_it_asks_about() {
    let fake = fake(vec![]);
    let container = amd64(&fake);
    fake.engine.add(container);
    let model = model(&fake);
    assert!(model.read_platforms(&["sha256:amd".into()]).is_empty(), "nothing before a connection");
    model.start();
    until("the engine's platform", || model.engine_platform().is_some());
    let found = model.read_platforms(&["sha256:amd".into(), "sha256:gone".into(), String::new()]);
    assert_eq!(
        found.iter().map(|(id, it)| format!("{id} {it}")).collect::<Vec<_>>(),
        ["sha256:amd linux/amd64"],
        "a miss left out"
    );
    let before = reads(&fake, "/images/");
    assert_eq!(model.read_platforms(&["sha256:gone".into()]).len(), 0);
    assert_eq!(reads(&fake, "/images/"), before, "a miss isn't asked again till an image event");
    until("listed", || model.containers().len() == 1);
    let containers = model.containers();
    model.read_platforms_for(&containers);
    until("pinned", || model.snapshot().container_platforms.contains_key("old"));
}
