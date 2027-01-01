//! Swift's `dockerScenario`, against the fake engine the scenario starts for
//! the app (docs/scenarios/169-docker.md): nothing asked while the page is
//! hidden, the engine's line, a compose project and a loose container listed,
//! a press choosing a row and another choosing another, `s` stopping the
//! chosen container through the engine, Images listing the engine's.

use std::time::Duration;

use overterm_fakes::docker::{self, FakeContainer, FakeEngine};

use crate::{Drive, Given, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new(
        "The Docker page lists the fake engine's containers, picks one and stops it there",
        steps,
    )
    .given(given)
}

/// A shop's compose project — web and db running, worker exited — and a
/// container of no project.
pub fn shop() -> Vec<FakeContainer> {
    let mut web =
        FakeContainer::new("w1", "shop-web-1", "nginx:1.27").service("shop", "web", "/work/shop");
    web.ports = vec![(80, Some(8080))];
    let db =
        FakeContainer::new("d1", "shop-db-1", "postgres:16").service("shop", "db", "/work/shop");
    let mut worker = FakeContainer::new("k1", "shop-worker-1", "alpine:3")
        .service("shop", "worker", "/work/shop");
    worker.state = "exited".into();
    let cache = FakeContainer::new("r1", "cache", "redis:7");
    vec![web, db, worker, cache]
}

/// The engine, where the app is told it is.
pub fn engine(given: &mut Given, containers: Vec<FakeContainer>) -> Result<(), String> {
    let engine = docker::engine(given.platform(), containers)
        .map_err(|error| format!("the fake engine: {error}"))?;
    given.hand("OVERTERM_DOCKER_HOST", engine.host())?;
    given.keep(engine);
    Ok(())
}

fn given(given: &mut Given) -> Result<(), String> {
    engine(given, shop())
}

/// The text of the node with this id.
pub fn text(view: &View, id: &str) -> Option<String> {
    view.find(id).map(|it| it.text.clone())
}

/// Whether the engine was sent this, `path` in part.
pub fn sent(engine: &FakeEngine, method: &str, path: &str) -> bool {
    engine.requests().iter().any(|it| it.method == method && it.path.contains(path))
}

/// `action` of container `id` said by the engine until `seen` says it came: once the app holds
/// its event stream open, and again every two seconds while it hasn't come, since a line sent
/// while the app follows the stream again is sent to nobody. Whether it came within `most`.
pub fn emitted(
    run: &mut Run<'_>,
    engine: &FakeEngine,
    (action, id): (&str, &str),
    most: Duration,
    seen: impl Fn(&View) -> bool,
) -> bool {
    emitted_with(run, engine, (action, id, &[]), most, seen)
}

/// [`emitted`], the event with attributes of its own: a kill's `signal`.
pub fn emitted_with(
    run: &mut Run<'_>,
    engine: &FakeEngine,
    (action, id, attributes): (&str, &str, &[(&str, &str)]),
    most: Duration,
    seen: impl Fn(&View) -> bool,
) -> bool {
    let mut said: Option<std::time::Instant> = None;
    run.eventually(most, |drive: &mut dyn Drive| {
        if seen(&drive.view()) {
            return true;
        }
        let due = said.is_none_or(|it| it.elapsed() > Duration::from_secs(2));
        if due && engine.event_streams() > 0 {
            engine.emit_with("container", action, id, attributes);
            said = Some(std::time::Instant::now());
        }
        false
    })
}

/// The page, its engine answering.
pub fn shown(run: &mut Run<'_>) -> bool {
    let _ = run.drive().press("icon.docker");
    run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "docker.engine").is_some_and(|it| it.contains("API 1.44"))
    })
}

fn steps(run: &mut Run<'_>) {
    let Some(engine) = run.fake::<FakeEngine>() else {
        return run.check("its engine is there", false, String::new);
    };
    run.drive().settle(Duration::from_millis(300));
    let early = engine.requests().len();
    run.check("nothing is asked of the engine while the page is hidden", early == 0, || {
        format!("{early} requests")
    });

    let answered = shown(run);
    let view = run.view();
    run.check("the page says the engine answers", answered, || view.to_string());
    let listed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        ["w1", "d1", "k1", "r1"].iter().all(|id| view.find(&format!("docker.container.{id}")).is_some())
    });
    let view = run.view();
    run.check("its four containers are listed", listed, || view.to_string());
    let project = view.all("row").iter().any(|it| it.id.starts_with("docker.group.") && it.text.starts_with("shop"));
    run.check("under their compose project", project, || view.to_string());
    let worker = text(&view, "docker.container.k1").unwrap_or_default();
    run.check("the exited one says so", worker.contains("stopped"), || worker.clone());

    let _ = run.drive().press("docker.container.r1");
    let view = run.view();
    let chosen = view.find("docker.container.r1").is_some_and(|it| it.is("selected"));
    run.check("a press chooses a row", chosen, || view.to_string());
    let _ = run.drive().press("docker.container.w1");
    let view = run.view();
    let moved = view.find("docker.container.w1").is_some_and(|it| it.is("selected"))
        && view.find("docker.container.r1").is_some_and(|it| !it.is("selected"));
    run.check("another press chooses another instead", moved, || view.to_string());

    let _ = run.drive().press("docker.container.r1");
    run.drive().type_text("s");
    let stopped = run.eventually(Duration::from_secs(10), |_| sent(engine, "POST", "/containers/r1/stop"));
    run.check("s stops the chosen container through the engine", stopped, || {
        format!("{:?}", engine.requests().iter().map(|it| &it.path).collect::<Vec<_>>())
    });
    let shows = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "docker.container.r1").is_some_and(|it| it.contains("stopped"))
    });
    let view = run.view();
    run.check("and its row follows", shows, || view.to_string());

    let _ = run.drive().press("docker.section.images");
    let images = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().all("row").iter().any(|it| it.text.starts_with("fake:latest"))
    });
    let view = run.view();
    run.check("Images lists the engine's", images, || view.to_string());
}
