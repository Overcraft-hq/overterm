//! A saved connection's container asked of the tests' own engine
//! (`overterm_docker::fake`) — on a unix socket where the system has them,
//! else TCP on the loopback; never a person's Docker. Nothing answers at the
//! address found: the address is what is checked (Swift's
//! `DatabaseOriginDockerTests`).

use std::future::Future;
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use futures::executor::block_on;
use overterm_database::connection::{Connection, Kind};
use overterm_database::origin::{Origin, OriginAddress, Place};
use overterm_docker::database::address::{
    Docker, EngineConnection, Refused, address, address_within, settled,
};
use overterm_docker::database::refusal::Step;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::Engine;
use overterm_docker::fake::{FakeContainer, FakeEngine};
use overterm_net::Net;

/// The engine, and the folder its socket is in while it serves.
struct Fake {
    engine: FakeEngine,
    _folder: Option<tempfile::TempDir>,
}

#[cfg(unix)]
fn fake() -> Fake {
    let folder = tempfile::tempdir().expect("a folder");
    let engine = FakeEngine::unix(&folder.path().join("docker.sock"), Vec::new()).expect("a fake");
    Fake { engine, _folder: Some(folder) }
}

#[cfg(not(unix))]
fn fake() -> Fake {
    Fake { engine: FakeEngine::tcp(Vec::new()).expect("a fake"), _folder: None }
}

/// The app's Docker as `DockerModel` behaves for the lookup: off until
/// started, connecting while a ping is out, then running or down.
struct TestDocker {
    endpoint: Endpoint,
    engine: Engine,
    connection: Arc<Mutex<EngineConnection>>,
    watching: AtomicBool,
    looks: AtomicI32,
}

impl TestDocker {
    fn new(fake: &FakeEngine) -> TestDocker {
        let net = Net::new().expect("a network");
        let endpoint = Endpoint {
            address: Endpoint::address_of(&fake.host()),
            context: None,
            source: "test".to_owned(),
        };
        TestDocker {
            engine: Engine::new(&net, endpoint.clone()),
            endpoint,
            connection: Arc::new(Mutex::new(EngineConnection::Off)),
            watching: AtomicBool::new(false),
            looks: AtomicI32::new(0),
        }
    }

    fn connect(&self) {
        *self.connection.lock().unwrap() = EngineConnection::Connecting;
        let (engine, connection) = (self.engine.clone(), self.connection.clone());
        thread::spawn(move || {
            let now = match block_on(engine.ping()) {
                Ok(version) => EngineConnection::Running(version),
                Err(_) => EngineConnection::Down("Docker didn't answer.".to_owned()),
            };
            *connection.lock().unwrap() = now;
        });
    }
}

impl Docker for TestDocker {
    fn target(&self) -> Option<Endpoint> {
        Some(self.endpoint.clone())
    }

    fn is_watching(&self) -> bool {
        self.watching.load(Ordering::SeqCst)
    }

    fn connection(&self) -> EngineConnection {
        self.connection.lock().unwrap().clone()
    }

    fn engine(&self) -> Option<Engine> {
        matches!(self.connection(), EngineConnection::Running(_)).then(|| self.engine.clone())
    }

    fn start(&self) {
        self.watching.store(true, Ordering::SeqCst);
        self.connect();
    }

    fn reconnect(&self) {
        self.connect();
    }

    fn look(&self) {
        self.looks.fetch_add(1, Ordering::SeqCst);
    }

    fn end_look(&self) {
        self.looks.fetch_sub(1, Ordering::SeqCst);
    }

    fn pause(&self, duration: Duration) -> impl Future<Output = ()> {
        thread::sleep(duration);
        std::future::ready(())
    }
}

fn shop() -> Place {
    Place::Compose { project: "shop".into(), service: "db".into(), folder: "/work/shop".into() }
}

fn saved(name: &str, port: i64, from: Option<Place>, kind: Kind) -> Connection {
    let mut connection = Connection::new("1F2E3D4C-0000-4000-8000-000000000001", name, kind);
    connection.host = "localhost".into();
    connection.port = Some(port);
    connection.origin = from.map(|place| Origin::new(place, None));
    connection
}

fn db(id: &str, project: &str, port: Option<u16>, image: &str, inside: u16) -> FakeContainer {
    let mut container = FakeContainer::new(id, &format!("{project}-db-1"), image).service(
        project,
        "db",
        &format!("/work/{project}"),
    );
    container.ports = vec![(inside, port)];
    container.env = vec!["POSTGRES_PASSWORD=secret".into()];
    container
}

fn postgres(id: &str, project: &str, port: Option<u16>) -> FakeContainer {
    db(id, project, port, "postgres:16", 5432)
}

fn port(docker: &TestDocker, connection: &Connection, by_person: bool) -> i64 {
    let found = block_on(address(connection, docker, by_person, None));
    assert_eq!(docker.looks.load(Ordering::SeqCst), 0, "every look ended");
    let found = found.unwrap_or_else(|refused| panic!("refused: {}", refused.words));
    found.port
}

fn refused(docker: &TestDocker, connection: &Connection) -> Refused {
    let found = block_on(address(connection, docker, true, None));
    assert_eq!(docker.looks.load(Ordering::SeqCst), 0, "every look ended");
    found.expect_err("refused")
}

#[test]
fn the_port_now_not_the_one_saved_and_never_another_projects_on_it() {
    let fake = fake();
    let docker = TestDocker::new(&fake.engine);
    let connection = saved("shop db", 5432, Some(shop()), Kind::Postgres);
    fake.engine.add(postgres("first", "shop", Some(5432)));
    assert_eq!(port(&docker, &connection, true), 5432);
    fake.engine.remove("first");
    fake.engine.add(postgres("blog", "blog", Some(5432)));
    let gone = refused(&docker, &connection);
    assert!(gone.words.contains("shop has no db container now"), "{}", gone.words);
    fake.engine.add(postgres("second", "shop", Some(15432)));
    assert_eq!(port(&docker, &connection, true), 15432);
    assert_eq!(port(&docker, &connection, false), 15432, "looking it up starts nothing: anyone's");
    let mine = saved("mine", 5432, None, Kind::Postgres);
    assert_eq!(
        block_on(address(&mine, &docker, true, None)),
        Ok(OriginAddress { host: "localhost".into(), port: 5432 }),
        "one without an origin goes where it says"
    );
}

#[test]
fn one_stopped_or_unpublished_says_so_with_what_can_be_done() {
    let fake = fake();
    let docker = TestDocker::new(&fake.engine);
    let mut stopped = postgres("stopped", "shop", None);
    stopped.state = "exited".into();
    fake.engine.add(stopped);
    fake.engine.add(postgres("blog", "blog", Some(5432)));
    let connection = saved("shop db", 5432, Some(shop()), Kind::Postgres);
    let refusal = refused(&docker, &connection);
    assert!(refusal.words.contains("isn't running"), "{}", refusal.words);
    assert_eq!(refusal.steps, [Step::Start]);
    fake.engine.remove("stopped");
    fake.engine.add(postgres("unpublished", "shop", None));
    let refusal = refused(&docker, &connection);
    assert!(refusal.words.contains("5432"), "{}", refusal.words);
    assert!(
        refusal.steps.iter().all(|step| matches!(step, Step::CopyPorts(_))),
        "no client: {:?}",
        refusal.steps
    );
    let posted = fake.engine.requests().into_iter().filter(|it| it.method != "GET").count();
    assert_eq!(posted, 0, "nothing is started by itself");
}

#[test]
fn a_paused_one_is_unpaused_by_the_person_then_waited_for() {
    let fake = fake();
    let docker = TestDocker::new(&fake.engine);
    let mut paused = postgres("paused", "shop", Some(5432));
    paused.state = "paused".into();
    fake.engine.add(paused);
    let connection = saved("shop db", 5432, Some(shop()), Kind::Postgres);
    let refusal = refused(&docker, &connection);
    assert_eq!(refusal.words, "shop-db-1 is paused, so its database doesn't answer.");
    assert_eq!(refusal.steps, [Step::Unpause]);
    fake.engine.set_state("paused", "running");
    block_on(settled(&docker, "paused"));
    assert_eq!(docker.looks.load(Ordering::SeqCst), 0);
    assert_eq!(port(&docker, &connection, true), 5432);
}

#[test]
fn each_worktrees_stack_is_its_own() {
    let fake = fake();
    let docker = TestDocker::new(&fake.engine);
    fake.engine.add(postgres("main", "shop", Some(5432)));
    fake.engine.add(postgres("fix", "shop-fix", Some(15432)));
    let fix = Place::Compose {
        project: "shop-fix".into(),
        service: "db".into(),
        folder: "/work/shop-fix".into(),
    };
    assert_eq!(port(&docker, &saved("fix", 5432, Some(fix), Kind::Postgres), true), 15432);
    assert_eq!(port(&docker, &saved("main", 15432, Some(shop()), Kind::Postgres), true), 5432);
}

#[test]
fn another_database_in_it_now_is_said_and_mariadb_answers_as_mysql() {
    let fake = fake();
    let docker = TestDocker::new(&fake.engine);
    fake.engine.add(db("cache", "shop", Some(6379), "redis:7", 6379));
    let refusal = refused(&docker, &saved("shop db", 5432, Some(shop()), Kind::Postgres));
    assert_eq!(refusal.words, "shop-db-1 runs Redis now, not PostgreSQL.");
    fake.engine.remove("cache");
    fake.engine.add(db("maria", "shop", Some(13306), "mariadb:11", 3306));
    assert_eq!(port(&docker, &saved("shop db", 3306, Some(shop()), Kind::Mysql), true), 13306);
}

#[test]
fn a_container_by_its_name() {
    let fake = fake();
    let docker = TestDocker::new(&fake.engine);
    let mut pg = FakeContainer::new("pg", "pg", "postgres:16");
    pg.ports = vec![(5432, Some(25432))];
    fake.engine.add(pg);
    let named = Some(Place::Container { name: "pg".into() });
    assert_eq!(port(&docker, &saved("pg", 5432, named.clone(), Kind::Postgres), true), 25432);
    fake.engine.remove("pg");
    let gone = refused(&docker, &saved("pg", 5432, named, Kind::Postgres));
    assert_eq!(
        gone.words,
        "The container pg is gone from Docker, so its database can't be reached: make it again under that name, or edit the connection."
    );
}

#[test]
fn docker_not_answering_is_said() {
    let fake = fake();
    let docker = TestDocker::new(&fake.engine);
    drop(fake);
    let down = refused(&docker, &saved("shop db", 5432, Some(shop()), Kind::Postgres));
    assert_eq!(
        down.words,
        "Docker didn't answer. shop db is a container there: start Docker, then connect again."
    );
}

#[test]
fn an_agent_starts_no_engine_and_is_told_it_didnt_answer() {
    let fake = fake();
    let docker = TestDocker::new(&fake.engine);
    fake.engine.add(postgres("main", "shop", Some(5432)));
    let connection = saved("shop db", 5432, Some(shop()), Kind::Postgres);
    let found =
        block_on(address_within(&connection, &docker, false, None, Duration::from_millis(200)));
    assert_eq!(
        found.expect_err("refused").words,
        "Docker didn't answer, so shop db can't be found: start it, then connect again."
    );
    assert!(!docker.is_watching());
    assert!(fake.engine.requests().is_empty(), "{:?}", fake.engine.requests());
}
