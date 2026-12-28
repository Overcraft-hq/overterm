//! Overterm's own helpers (`overterm_docker::helpers`, Swift's
//! `DockerHelpers`): which a run before this left, as Swift answers
//! (`Tests/Answers/docker/helpers-left-behind`), and their making, removal
//! and sweep against the tests' own engine (`overterm_docker::fake`) — never
//! a person's Docker.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use overterm_answers::load;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::Engine;
use overterm_docker::fake::{FakeContainer, FakeEngine};
use overterm_docker::helpers::{self, Helpers, left_behind};
use overterm_docker::model::{DockerModel, Options};
use overterm_docker::models::ContainerSummary;
use overterm_net::Net;
use serde_json::json;

#[test]
fn which_were_left_behind_as_swift_says() {
    load("docker", "helpers-left-behind").check(|input| {
        let list: Vec<ContainerSummary> =
            serde_json::from_value(input["helpers"].clone()).expect("a list");
        json!(left_behind(&list, "this-run", input["now"].as_i64().expect("now")))
    });
}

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

fn endpoint(fake: &Fake) -> Endpoint {
    Endpoint {
        address: Endpoint::address_of(&fake.engine.host()),
        context: None,
        source: "test".to_owned(),
    }
}

fn engine(fake: &Fake) -> Engine {
    let engine = Engine::new(&Net::new().expect("a network"), endpoint(fake));
    block_on(engine.ping()).expect("the fake answers");
    engine
}

fn deletes(fake: &Fake, id: &str) -> usize {
    fake.engine
        .requests()
        .iter()
        .filter(|it| it.method == "DELETE" && it.path.contains(&format!("/containers/{id}")))
        .count()
}

fn helper(id: &str, run: &str, state: &str, created: i64, volume: &str) -> FakeContainer {
    let mut container = FakeContainer::new(id, &format!("overterm-helper-{id}"), "alpine");
    container.labels.insert(helpers::LABEL.into(), "1".into());
    container.labels.insert(helpers::RUN_LABEL.into(), run.into());
    container.state = state.into();
    container.created = created;
    container.mounts = vec![volume.into()];
    container
}

#[test]
fn a_helper_is_made_labelled_and_removed_once_however_many_ask() {
    let fake = fake(Vec::new());
    let engine = engine(&fake);
    let helpers = Helpers::with_run("r1".into());
    let id = helpers.make(&engine, "data", "alpine").expect("made");
    let made = fake.engine.container(&id).expect("on the engine");
    assert_eq!(made.state, "created");
    assert_eq!(made.labels.get("overterm.helper").map(String::as_str), Some("1"));
    assert_eq!(made.labels.get("overterm.run").map(String::as_str), Some("r1"));
    assert_eq!(made.labels.get("overterm.volume").map(String::as_str), Some("data"));
    assert_eq!(made.mounts, ["data"]);
    assert!(made.name.starts_with("overterm-helper-"), "{}", made.name);
    assert_eq!(helpers.ids(&engine), std::slice::from_ref(&id));

    fake.engine.slow_removals(Duration::from_millis(200));
    let (first, second) = (helpers.clone(), helpers.clone());
    let (a, b) = (engine.clone(), engine.clone());
    let (one, two) = (id.clone(), id.clone());
    let waiting = [
        std::thread::spawn(move || first.remove(&one, &a)),
        std::thread::spawn(move || second.remove(&two, &b)),
    ];
    for it in waiting {
        it.join().expect("removed");
    }
    assert!(fake.engine.container(&id).is_none(), "gone when remove returns");
    assert_eq!(deletes(&fake, &id), 1, "one removal for both");
    assert_eq!(helpers.count(), 0);
    let delete =
        fake.engine.requests().into_iter().find(|it| it.method == "DELETE").expect("a delete");
    assert!(delete.path.contains("force=1") && delete.path.contains("v=1"), "{}", delete.path);
}

#[test]
fn a_helper_for_a_volume_gone_is_never_made() {
    let fake = fake(Vec::new());
    let engine = engine(&fake);
    let helpers = Helpers::with_run("r".into());
    let error = helpers.make(&engine, "pruned", "alpine").expect_err("refused");
    assert_eq!(error.message, "The volume pruned is gone.");
    assert!(!fake.engine.requests().iter().any(|it| it.path.contains("/containers/create")));
    assert_eq!(helpers.count(), 0);
}

#[test]
fn a_files_helper_runs_as_root_without_a_network_and_removes_itself() {
    let fake = fake(Vec::new());
    let engine = engine(&fake);
    engine.set_write_refusal(Some("read-only".into()));
    let helpers = Helpers::with_run("r".into());
    let extra = BTreeMap::from([
        ("overterm.run".to_owned(), "someone-else".to_owned()),
        ("test".to_owned(), "1".to_owned()),
    ]);
    let id = helpers
        .make_files(&engine, "cache", "busybox", 30, &extra)
        .expect("made on a read-only engine");
    assert_eq!(fake.engine.container(&id).map(|it| it.state), Some("running".into()));
    let create = fake
        .engine
        .requests()
        .into_iter()
        .find(|it| it.path.contains("/containers/create"))
        .expect("a create");
    let body: serde_json::Value = serde_json::from_slice(&create.body).expect("JSON");
    assert_eq!(body["Entrypoint"], json!(["sh", "-c", "exec sleep 30"]));
    assert_eq!(body["User"], "0:0");
    assert_eq!(body["WorkingDir"], "/volume");
    assert_eq!(
        body["HostConfig"],
        json!({"Binds": ["cache:/volume"], "AutoRemove": true, "NetworkMode": "none"})
    );
    assert_eq!(body["Labels"]["overterm.run"], "r", "its own labels win");
    assert_eq!(body["Labels"]["test"], "1");
    assert!(helpers.remove_all(Duration::from_secs(5)));
    assert!(fake.engine.container(&id).is_none());
}

#[test]
fn a_removal_already_on_its_way_is_waited_for() {
    let fake = fake(Vec::new());
    let engine = engine(&fake);
    let helpers = Helpers::with_patience("r".into(), Duration::from_secs(5));
    let id = helpers.make(&engine, "data", "alpine").expect("made");
    fake.engine.conflict_removal(&id);
    helpers.remove(&id, &engine);
    assert!(fake.engine.container(&id).is_none(), "waited for till the engine no longer has it");
    assert!(
        fake.engine
            .requests()
            .iter()
            .any(|it| it.method == "GET" && it.path.ends_with(&format!("/containers/{id}/json")))
    );
}

#[test]
fn a_volume_s_helpers_go_before_it_this_run_s_and_those_listed() {
    let fake = fake(vec![
        helper("old", "before", "exited", 1, "data"),
        helper("other", "before", "exited", 1, "cache"),
        FakeContainer::new("mine", "web", "nginx"),
    ]);
    let engine = engine(&fake);
    let helpers = Helpers::with_run("r".into());
    let made = helpers.make(&engine, "data", "alpine").expect("made");
    helpers.remove_mounting("data", Some(&engine));
    assert!(fake.engine.container(&made).is_none());
    assert!(fake.engine.container("old").is_none(), "an earlier run's, by its mount");
    assert!(fake.engine.container("other").is_some(), "another volume's stays");
    assert!(fake.engine.container("mine").is_some(), "never one that isn't Overterm's");
}

#[test]
fn quitting_removes_what_is_left_waiting_at_most_so_long() {
    let fake = fake(Vec::new());
    let engine = engine(&fake);
    let helpers = Helpers::with_run("r".into());
    let a = helpers.make(&engine, "data", "alpine").expect("made");
    let b = helpers.make(&engine, "cache", "alpine").expect("made");
    fake.engine.slow_removals(Duration::from_millis(600));
    let began = Instant::now();
    assert!(!helpers.remove_all(Duration::from_millis(100)), "not in time");
    assert!(began.elapsed() < Duration::from_millis(500));
    assert!(helpers.remove_all(Duration::from_secs(5)), "the same removals waited for");
    assert!(fake.engine.container(&a).is_none() && fake.engine.container(&b).is_none());
    assert_eq!(deletes(&fake, &a), 1);
    assert!(helpers.remove_all(Duration::ZERO), "nothing left");
}

#[test]
fn the_model_sweeps_what_an_earlier_run_left_once_an_engine_connects() {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |it| i64::try_from(it.as_secs()).unwrap_or(0));
    let fake = fake(vec![
        helper("stale", "before", "exited", now - 3600, "data"),
        helper("young", "before", "created", now - 60, "data"),
        helper("busy", "before", "running", now - 3600, "data"),
        helper("ours", "r", "created", now - 3600, "data"),
        FakeContainer::new("web", "web", "nginx"),
    ]);
    let found = endpoint(&fake);
    let mut options =
        Options::new(Net::new().expect("a network"), Arc::new(move || Some(found.clone())));
    options.retries = vec![Duration::from_millis(50)];
    options.burst = Duration::from_millis(20);
    options.helpers = Some(Helpers::with_run("r".into()));
    let model = DockerModel::new(options);
    model.start();
    let deadline = Instant::now() + Duration::from_secs(10);
    while fake.engine.container("stale").is_some() {
        assert!(Instant::now() < deadline, "never swept");
        std::thread::sleep(Duration::from_millis(10));
    }
    model.reload();
    std::thread::sleep(Duration::from_millis(100));
    for kept in ["young", "busy", "ours", "web"] {
        assert!(fake.engine.container(kept).is_some(), "{kept} kept");
    }
    assert_eq!(deletes(&fake, "stale"), 1, "swept once an engine");
    assert_eq!(model.containers().iter().map(|it| it.name()).collect::<Vec<_>>(), ["web"]);
}
