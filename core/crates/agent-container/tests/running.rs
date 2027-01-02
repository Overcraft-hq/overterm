//! Containers made, woken, stopped, removed and swept on a fake engine.
#![cfg(target_os = "macos")]

mod common;

use std::path::Path;

use common::{Place, place};
use overterm_agent_container::network::Network;
use overterm_agent_container::offer::Docker;
use overterm_agent_container::running::{Around, Ask, Desk};
use overterm_agent_container::store::owner;
use overterm_agent_container::{IMAGE, Record, egress, spec};
use overterm_agents::isolation::System;
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::Engine;
use overterm_docker::fake::{FakeContainer, FakeEngine, FakeImage};
use overterm_net::Net;

const NAME: &str = "overterm-preview-shop-feat-x";

fn fake() -> FakeEngine {
    let fake = FakeEngine::tcp(vec![FakeContainer::new("db", "database", "postgres")]).unwrap();
    fake.set_operating_system("Docker Desktop");
    fake.add_image(FakeImage::new("sha256:1", IMAGE, "arm64"));
    fake
}

fn desk(place: &Place, fake: &FakeEngine) -> Desk {
    let endpoint = Endpoint {
        address: Endpoint::address_of(&fake.host()),
        context: None,
        source: "the test".into(),
    };
    Desk {
        engine: Engine::new(&Net::new().unwrap(), endpoint),
        store: place.store(),
        owner: owner(&place.support()),
        home: place.root.join("home").to_str().unwrap().into(),
        system: System::Mac,
    }
}

fn open(place: &Place, desk: &Desk, network: Network) -> Result<Record, String> {
    let ask = Ask { folder: &place.worktree, network, task: "feat/x", ports: vec![3000] };
    let around = Around { allowed: vec!["api.example.com".into()], bridge: Some(51234) };
    desk.open(&place.git, &ask, &around).map_err(|why| why.to_string())
}

/// Each container's name and state, the person's own among them.
fn there(fake: &FakeEngine) -> Vec<(String, String)> {
    fake.containers().into_iter().map(|it| (it.name, it.state)).collect()
}

fn pairs(all: &[(&str, &str)]) -> Vec<(String, String)> {
    all.iter().map(|(name, state)| ((*name).into(), (*state).into())).collect()
}

#[test]
fn an_open_one_is_made_entered_again_stopped_and_removed() {
    let (place, fake) = (place(), fake());
    let desk = desk(&place, &fake);
    assert_eq!(desk.docker(), Docker::Ready { has_image: true });
    let record = open(&place, &desk, Network::Open).unwrap();
    assert_eq!((record.name.as_str(), &record.egress), (NAME, &None));
    assert_eq!(there(&fake), pairs(&[("database", "running"), (NAME, "running")]));
    let made = fake.container(&record.id).unwrap().made_of;
    assert_eq!(made["Labels"][spec::OWNER], desk.owner);
    assert_eq!(made["WorkingDir"], record.worktree);

    // The same one, by any pane of the worktree.
    assert_eq!(open(&place, &desk, Network::Open).unwrap(), record);
    desk.stop(&record).unwrap();
    assert_eq!(fake.container(&record.id).unwrap().state, "exited");
    assert_eq!(open(&place, &desk, Network::Open).unwrap(), record);
    assert_eq!(fake.container(&record.id).unwrap().state, "running");
    fake.set_state(&record.id, "paused");
    open(&place, &desk, Network::Open).unwrap();
    assert_eq!(fake.container(&record.id).unwrap().state, "running");

    // Git here runs nothing of the repository's while the agent may write it.
    let hooks = || place.run(&place.worktree, &["config", "--get", "core.hooksPath"]);
    assert_eq!(hooks().trim(), "/dev/null");

    desk.remove(&place.worktree).unwrap();
    assert_eq!(there(&fake), pairs(&[("database", "running")]));
    assert_eq!(desk.store.all().unwrap(), []);
    let asked = ["config", "--get", "core.hooksPath"];
    assert!(place.git.run(&place.worktree, &asked, &Default::default()).is_err());
    desk.remove(&place.worktree).unwrap();
}

#[test]
fn a_held_one_has_its_egress_before_it() {
    let (place, fake) = (place(), fake());
    let desk = desk(&place, &fake);
    let record = open(&place, &desk, Network::Allowed).unwrap();
    let front = format!("{NAME}-egress");
    let all = [("database", "running"), (front.as_str(), "running"), (NAME, "running")];
    assert_eq!(there(&fake), pairs(&all));
    let networks = fake.networks();
    assert_eq!(networks.len(), 1);
    assert_eq!(networks[0]["Internal"], true);
    let made = fake.container(&record.id).unwrap().made_of;
    assert_eq!(made["HostConfig"]["NetworkMode"], format!("{NAME}-net"));
    let joined = fake.requests().into_iter().find(|it| it.path.ends_with("/connect")).unwrap();
    assert!(String::from_utf8(joined.body).unwrap().contains(record.egress.as_ref().unwrap()));
    // It starts first: the agent's has no other way.
    let starts: Vec<String> =
        fake.requests().into_iter().map(|it| it.path).filter(|it| it.ends_with("/start")).collect();
    assert!(starts[0].contains(record.egress.as_ref().unwrap()), "{starts:?}");

    let settings = desk.store.egress(NAME).unwrap().join("config.json");
    let read = || std::fs::read_to_string(&settings).unwrap();
    assert!(read().contains("api.example.com") && read().contains("51234"));
    desk.tell_all(&Around { allowed: vec!["b.org".into()], bridge: Some(5) }).unwrap();
    assert!(read().contains("b.org") && !read().contains("api.example.com"));

    // Not as if it were another.
    let why = open(&place, &desk, Network::Open).unwrap_err();
    assert!(why.contains("allowed hosts only"), "{why}");

    // Somebody took the egress away: both are made anew.
    fake.remove(record.egress.as_ref().unwrap());
    let again = open(&place, &desk, Network::Allowed).unwrap();
    assert_ne!(again.id, record.id);
    assert_eq!(there(&fake), pairs(&all));
    desk.remove(&place.worktree).unwrap();
    assert_eq!(there(&fake), pairs(&[("database", "running")]));
    assert_eq!(fake.networks().len(), 0);
}

#[test]
fn what_fails_half_way_leaves_nothing() {
    let (place, fake) = (place(), fake());
    let desk = desk(&place, &fake);
    for ending in ["feat-x", "feat-x-egress"] {
        fake.fail_next(ending);
        assert!(open(&place, &desk, Network::Internet).is_err(), "{ending}");
        assert_eq!(there(&fake), pairs(&[("database", "running")]));
        assert_eq!(fake.networks().len(), 0);
        assert_eq!(desk.store.all().unwrap(), []);
        assert!(!desk.store.folder().join(NAME).exists());
    }
}

#[test]
fn no_engine_but_docker_desktop_and_no_image_by_itself() {
    let (place, fake) = (place(), fake());
    let desk = desk(&place, &fake);
    fake.set_operating_system("OrbStack");
    assert!(matches!(desk.docker(), Docker::Refused(_)));
    assert!(open(&place, &desk, Network::Open).unwrap_err().contains("Docker Desktop"));
    fake.set_operating_system("Docker Desktop");
    fake.remove_image("sha256:1");
    assert_eq!(desk.docker(), Docker::Ready { has_image: false });
    assert!(open(&place, &desk, Network::Open).unwrap_err().contains("isn’t built"));
    let asked = fake.requests();
    assert!(asked.iter().all(|it| it.method == "GET"), "{asked:?}");
    let elsewhere = Desk { system: System::Linux, ..self::desk(&place, &fake) };
    assert!(matches!(elsewhere.docker(), Docker::Refused(_)));
    assert!(open(&place, &elsewhere, Network::Open).is_err());
    drop(fake);
    assert_eq!(desk.docker(), Docker::Silent);
}

#[test]
fn a_container_that_is_not_ours_is_not_entered() {
    let (place, fake) = (place(), fake());
    let desk = desk(&place, &fake);
    let mut record = open(&place, &desk, Network::Open).unwrap();
    // The records lead to another's.
    record.id = "db".into();
    desk.store.add(record).unwrap();
    assert!(open(&place, &desk, Network::Open).unwrap_err().contains("isn’t Overterm’s"));
    assert_eq!(there(&fake)[0], ("database".into(), "running".into()));
}

#[test]
fn the_sweep_takes_what_this_app_made_and_nobody_wants() {
    let (place, fake) = (place(), fake());
    let desk = desk(&place, &fake);
    let none = |_: &str| false;
    // It never made one: the engine isn't even asked.
    assert_eq!(desk.sweep(none).unwrap(), Vec::<String>::new());
    assert!(fake.requests().is_empty());

    let record = open(&place, &desk, Network::Internet).unwrap();
    let labelled = |id: &str, name: &str, labels: &[(&str, &str)]| {
        let mut it = FakeContainer::new(id, name, IMAGE);
        it.labels = labels.iter().map(|(k, v)| ((*k).into(), (*v).into())).collect();
        fake.add(it);
    };
    let me = desk.owner.clone();
    labelled("c1", "overterm-preview-crashed", &[(spec::LABEL, "1"), (spec::OWNER, &me)]);
    labelled("c2", "overterm-preview-of-another", &[(spec::LABEL, "1"), (spec::OWNER, "x")]);
    labelled(
        "c3",
        "overterm-shop-x",
        &[("overterm.agent-container", "1"), ("overterm.owner", &me)],
    );
    labelled(
        "c4",
        "overterm-preview-crashed-egress",
        &[(egress::LABEL, "overterm-preview-crashed"), (spec::OWNER, &me)],
    );
    let swept = desk.sweep(none).unwrap();
    assert_eq!(swept, ["overterm-preview-crashed", "overterm-preview-crashed-egress"]);
    assert!(fake.container(&record.id).is_some());
    assert_eq!(fake.networks().len(), 1);

    assert_eq!(desk.sweep(|it| Path::new(it) == place.worktree).unwrap(), [NAME]);
    let left = [
        ("database", "running"),
        ("overterm-preview-of-another", "running"),
        ("overterm-shop-x", "running"),
    ];
    assert_eq!(there(&fake), pairs(&left));
    assert_eq!(fake.networks().len(), 0);
    // Nor is a volume ever removed: a login is in it.
    assert!(
        !fake.requests().iter().any(|it| it.method == "DELETE" && it.path.contains("/volumes/"))
    );
}

#[test]
fn one_that_nobody_is_in_rests() {
    let (place, fake) = (place(), fake());
    let desk = desk(&place, &fake);
    assert!(desk.rest(|_| false).unwrap().is_empty() && fake.requests().is_empty());
    let record = open(&place, &desk, Network::Internet).unwrap();
    assert!(desk.rest(|it| it.worktree == record.worktree).unwrap().is_empty());
    assert_eq!(fake.container(&record.id).unwrap().state, "running");
    assert_eq!(desk.rest(|_| false).unwrap(), [NAME]);
    for id in [&record.id, record.egress.as_ref().unwrap()] {
        assert_eq!(fake.container(id).unwrap().state, "exited");
    }
    assert_eq!(fake.container("db").unwrap().state, "running");
    assert!(desk.rest(|_| false).unwrap().is_empty(), "it rests already");
}

#[test]
fn records_that_cannot_be_read_sweep_nothing() {
    let (place, fake) = (place(), fake());
    let desk = desk(&place, &fake);
    open(&place, &desk, Network::Open).unwrap();
    std::fs::write(desk.store.folder().join("containers.json"), "{").unwrap();
    assert!(desk.sweep(|_| true).is_err());
    assert_eq!(there(&fake).len(), 2);
}
