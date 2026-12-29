//! A database container's two ways in: its own client typed into a tab (`q`),
//! its connection handed to the Database page (`d`) — both from its inspect,
//! read from the tests' engine.

use gpui::TestAppContext;
use overterm_docker::fake::FakeContainer;

use super::{Stage, shop};

fn postgres() -> FakeContainer {
    let mut db = FakeContainer::new("p1", "pg", "postgres:16");
    db.ports = vec![(5432, Some(5433))];
    db.env = vec!["POSTGRES_USER=app".into(), "POSTGRES_PASSWORD=made-up-pw".into()];
    db
}

fn stage(cx: &mut TestAppContext) -> Stage {
    let mut containers = shop();
    containers.push(postgres());
    let mut stage = Stage::with(containers, cx);
    stage.toggle();
    stage.until("listed", |it| it.containers().len() == 5);
    stage
}

#[gpui::test]
fn q_types_the_containers_own_client_signed_in_from_its_env(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.choose("pg");
    let titles: Vec<String> = stage.update(|it, _, cx| {
        let chosen = overterm_resource_list::chosen_names(it);
        it.verbs(&chosen, cx).into_iter().map(|it| it.title).collect()
    });
    assert!(titles.contains(&"Open psql in a Tab".to_owned()), "{titles:?}");
    assert!(titles.contains(&"Open in Database…".to_owned()), "{titles:?}");
    stage.keys("q");
    stage.until("typed", |it| !it.typed().is_empty());
    let line = stage.typed()[0].line.clone();
    assert!(line.contains("docker exec -it pg"), "{line}");
    assert!(line.contains("psql"), "{line}");
    assert!(!line.contains("made-up-pw"), "the password stays in the container: {line}");
    // A container of no database's has neither.
    stage.choose("shop-web-1");
    let titles: Vec<String> = stage.update(|it, _, cx| {
        let chosen = overterm_resource_list::chosen_names(it);
        it.verbs(&chosen, cx).into_iter().map(|it| it.title).collect()
    });
    assert!(!titles.iter().any(|it| it.contains("Database") || it.contains("psql")), "{titles:?}");
}

#[gpui::test]
fn d_hands_the_connection_to_the_database_page(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.choose("pg");
    stage.keys("d");
    stage.until("found", |it| !it.found().is_empty());
    let found = stage.found().remove(0);
    assert_eq!(found.connection.port, Some(5433));
    assert_eq!(found.connection.user, "app");
    assert_eq!(found.password.as_deref(), Some("made-up-pw"));
}

#[gpui::test]
fn d_says_why_a_stopped_one_gives_none(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    stage.fake.engine.set_state("p1", "exited");
    stage.until("stopped", |it| {
        it.cell("pg", crate::rows::Col::Name) == "pg" && {
            let snapshot = it.hub.read_with(&it.cx, |it, _| it.snapshot.clone());
            snapshot.containers.iter().any(|it| it.id == "p1" && it.state == "exited")
        }
    });
    stage.choose("pg");
    stage.keys("d");
    stage.until("refused", |it| it.update(|it, _, _| it.problem.is_some()));
    assert!(stage.found().is_empty());
    let problem = stage.update(|it, _, _| it.problem.clone()).unwrap();
    assert!(problem.contains("pg"), "{problem}");
}

#[gpui::test]
fn a_found_here_row_gives_the_same_connection_or_why_not(cx: &mut TestAppContext) {
    let mut stage = stage(cx);
    let hub = stage.hub.clone();
    let answer = |stage: &mut Stage, id: &'static str| {
        let slot = std::rc::Rc::new(std::cell::RefCell::new(None));
        let kept = slot.clone();
        stage.cx.update(|_, cx| {
            let asked = crate::database_of(&hub, id, cx);
            cx.spawn(async move |_| *kept.borrow_mut() = Some(asked.await)).detach();
        });
        stage.until("answered", |_| slot.borrow().is_some());
        slot.borrow_mut().take().unwrap()
    };
    let guess = answer(&mut stage, "p1").expect("a connection");
    assert_eq!((guess.connection.port, guess.connection.user.as_str()), (Some(5433), "app"));
    let why = answer(&mut stage, "nobody").unwrap_err();
    assert!(why.contains("gone"), "{why}");
}
