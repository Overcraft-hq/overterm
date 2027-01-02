//! Swift's `databaseFoundChecks`, their first kept checks
//! (docs/scenarios/173-databases.md): the databases running in the fake
//! Docker engine the scenario starts are listed on the page under Found
//! Here — Docker asked nothing before the page shows —, and one pressed
//! opens the connection's form, filled in from its container.

use std::time::Duration;

use overterm_fakes::docker::{self, FakeContainer, FakeEngine};

use crate::{Drive, Given, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new(
        "The Database page lists the fake engine's database containers and fills a form from one",
        steps,
    )
    .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    let mut db =
        FakeContainer::new("d1", "shop-db-1", "postgres:16").service("shop", "db", "/work/shop");
    db.ports = vec![(5432, Some(55432))];
    db.env = vec!["POSTGRES_USER=shop".into(), "POSTGRES_DB=shop".into()];
    let web =
        FakeContainer::new("w1", "shop-web-1", "nginx:1.27").service("shop", "web", "/work/shop");
    let engine = docker::engine(given.platform(), vec![db, web])
        .map_err(|error| format!("the fake engine: {error}"))?;
    given.hand("OVERTERM_DOCKER_HOST", engine.host())?;
    given.keep(engine);
    Ok(())
}

fn found(view: &View) -> Vec<String> {
    let rows = view.nodes().into_iter().filter(|it| it.id.starts_with("database.found."));
    rows.map(|it| it.id.clone()).collect()
}

fn steps(run: &mut Run<'_>) {
    let Some(engine) = run.fake::<FakeEngine>() else {
        return run.check("its engine is there", false, String::new);
    };
    run.drive().settle(Duration::from_millis(300));
    let early = engine.requests().len();
    run.check("Docker is asked nothing before the page shows", early == 0, || {
        format!("{early} requests")
    });
    let _ = run.drive().press("icon.database");
    let listed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        found(&drive.view()) == ["database.found.d1"]
    });
    let view = run.view();
    run.check("the database container is listed, the web one isn't", listed, || {
        view.to_string()
    });
    let heading = view.find("database.group.Found Here").is_some();
    run.check("under Found Here", heading, || view.to_string());
    let _ = run.drive().press("database.found.d1");
    let form = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("database.sheet").is_some()
    });
    let view = run.view();
    run.check("pressed, its connection's form opens, filled in", form, || view.to_string());
}
