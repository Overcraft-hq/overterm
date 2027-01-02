//! The page with 500 containers (Swift's `dockerPerf` had 160;
//! docs/scenarios/169-docker.md): all listed, in projects of ten, within a
//! few seconds; a press choosing one; the keyboard moving down the list; an
//! engine's event reaching its row — each timed, and said.

use std::time::{Duration, Instant};

use overterm_fakes::docker::{FakeContainer, FakeEngine};

use super::engine::{engine, sent, shown, text};
use crate::{Drive, Given, Run, Scenario};

/// How many.
const MANY: usize = 500;

pub fn scenario() -> Scenario {
    Scenario::new("The Docker page keeps up with 500 containers", steps).given(given)
}

fn containers() -> Vec<FakeContainer> {
    (0..MANY)
        .map(|at| {
            let (project, service) = (format!("p{:02}", at / 10), format!("s{}", at % 10));
            let name = format!("{project}-{service}-1");
            let mut container = FakeContainer::new(&format!("c{at:03}"), &name, "nginx:1.27")
                .service(&project, &service, &format!("/work/{project}"));
            if at % 7 == 0 {
                container.state = "exited".into();
            }
            container
        })
        .collect()
}

fn given(given: &mut Given) -> Result<(), String> {
    engine(given, containers())
}

fn containers_listed(drive: &mut dyn Drive) -> usize {
    let view = drive.view();
    view.all("row").iter().filter(|it| it.id.starts_with("docker.container.")).count()
}

fn steps(run: &mut Run<'_>) {
    let Some(engine) = run.fake::<FakeEngine>() else {
        return run.check("its engine is there", false, String::new);
    };
    let began = Instant::now();
    let answered = shown(run);
    run.check("the page says the engine answers", answered, String::new);
    let listed = run.eventually(Duration::from_secs(20), |drive| containers_listed(drive) == MANY);
    let took = began.elapsed();
    run.note(&format!("{MANY} containers listed in {} ms", took.as_millis()));
    let count = containers_listed(run.drive());
    run.check(&format!("all {MANY} are listed"), listed, || format!("{count} listed"));
    run.check("within 10 s", took < Duration::from_secs(10), || format!("{took:?}"));
    let view = run.view();
    let projects = view.all("row").iter().filter(|it| it.id.starts_with("docker.group.")).count();
    run.check("in their 50 projects", projects >= 50, || format!("{projects} groups"));

    // A view read whole, as every check reads it: what a scenario pays.
    let began = Instant::now();
    for _ in 0..10 {
        let _ = run.view();
    }
    let read = began.elapsed() / 10;
    run.note(&format!("the window read as text in {} ms", read.as_millis()));
    run.check("the window is read in under 250 ms", read < Duration::from_millis(250), || {
        format!("{read:?}")
    });

    let began = Instant::now();
    let _ = run.drive().press("docker.container.c250");
    let chosen = run.eventually(Duration::from_secs(5), |drive| {
        drive.view().find("docker.container.c250").is_some_and(|it| it.is("selected"))
    });
    run.note(&format!("a press chose a row in {} ms", began.elapsed().as_millis()));
    run.check("a press chooses one of them", chosen, String::new);

    let began = Instant::now();
    for _ in 0..20 {
        let _ = run.drive().key("down");
    }
    let moved = run.eventually(Duration::from_secs(5), |drive| {
        let view = drive.view();
        let chosen: Vec<_> = view.all("row").into_iter().filter(|it| it.is("selected")).collect();
        chosen.len() == 1 && chosen[0].id != "docker.container.c250"
    });
    let took = began.elapsed();
    run.note(&format!("20 steps down the list in {} ms", took.as_millis()));
    let view = run.view().to_string();
    run.check("the keyboard moves down the list", moved, || view);
    // In a real window each step is also waited for until the window stays the
    // same, some 60 ms of the driver's own.
    run.check("20 steps in under 5 s", took < Duration::from_secs(5), || format!("{took:?}"));

    // ⌘-click adds a row to what is chosen.
    let _ = run.drive().press("docker.container.c250");
    let _ = run.drive().press("docker.container.c251.add");
    let view = run.view();
    let both = ["c250", "c251"].iter().all(|id| {
        view.find(&format!("docker.container.{id}")).is_some_and(|it| it.is("selected"))
    });
    run.check("⌘-click adds one", both, || view.to_string());

    // A project's chevron folds it, and the list follows.
    let _ = run.drive().press("docker.group.project:p01.fold");
    let folded = run.eventually(Duration::from_secs(5), |drive| {
        drive.view().find("docker.container.c010").is_none()
    });
    let count = containers_listed(run.drive());
    run.check("a project's chevron folds it", folded, || format!("{count} listed"));
    run.check("and the list follows", count == MANY - 10, || format!("{count} listed"));
    let _ = run.drive().press("docker.group.project:p01.fold");

    // The right-click menu: the chosen rows' verbs.
    let _ = run.drive().press("docker.container.c250.menu");
    let view = run.view();
    let menu = view.find("menu").is_some_and(|it| !it.children.is_empty());
    run.check("the list has a right-click menu", menu, || view.to_string());
    let _ = run.drive().key("escape");

    // An engine's event: the container is stopped behind the page's back.
    engine.set_state("c003", "exited");
    engine.emit("container", "die", "c003");
    let began = Instant::now();
    let followed = run.eventually(Duration::from_secs(10), |drive| {
        text(&drive.view(), "docker.container.c003").is_some_and(|it| it.contains("stopped"))
    });
    run.note(&format!("an event reached its row in {} ms", began.elapsed().as_millis()));
    run.check("an engine's event reaches its row", followed, || {
        format!("asked for c003: {}", sent(engine, "GET", "c003"))
    });
}
