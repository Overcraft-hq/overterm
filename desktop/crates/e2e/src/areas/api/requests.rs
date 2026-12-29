//! Swift's `apiScenario` and `apiMockChecks`, their first kept checks
//! (docs/scenarios/176-api.md): the checkout's collection in Bruno's order,
//! an environment picked, a request opened and sent to the echo server the
//! scenario starts — its assertion passing —, a 404 its assertion fails,
//! then the collection's mock started from its menu, listening on 127.0.0.1
//! only, and stopped.

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::FakeEcho;

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario, System};

pub fn scenario() -> Scenario {
    Scenario::new(
        "The API client sends the checkout's requests to the echo server, and mocks the collection",
        steps,
    )
    .only(&[System::Mac, System::Linux])
    .given(given)
}

struct Shop {
    path: PathBuf,
    echo: FakeEcho,
}

fn given(given: &mut Given) -> Result<(), String> {
    let echo = FakeEcho::start().map_err(|error| format!("the echo server: {error}"))?;
    let path = shop(given.root(), &echo.url()).map_err(|error| format!("the checkout: {error}"))?;
    given.keep(Shop { path, echo });
    Ok(())
}

fn steps(run: &mut Run<'_>) {
    let Some(shop) = run.fake::<Shop>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout's collection", read, || view.to_string());
    let rows: Vec<String> =
        view.nodes().into_iter().filter(|it| it.id.starts_with("api.row.")).map(|it| it.id.clone()).collect();
    let order = ["api.row.api", "api.row.api/users", "api.row.api/users/list.bru", "api.row.api/users/missing.bru"];
    run.check("its tree is in Bruno's order", rows == order, || format!("{rows:?}"));

    let _ = run.drive().press("api.environment.Local");
    let _ = run.drive().press("api.row.api/users/list.bru");
    let open = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.request") == "List users"
    });
    let view = run.view();
    run.check("the request opens", open, || view.to_string());
    let _ = run.drive().press("api.send");
    let answered = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.status") == "200 OK"
    });
    let view = run.view();
    run.check("Send gets an answer", answered, || view.to_string());
    let went = shop.echo.asked().iter().any(|it| it.method == "GET" && it.path == "/users");
    run.check("it went to the environment's server", went, || format!("{:?}", shop.echo.asked()));
    let passed = text(&view, "api.tests");
    run.check("its assertion passes", passed == "1/1 passed", || passed.clone());

    let _ = run.drive().press("api.row.api/users/missing.bru");
    let _ = run.drive().press("api.send");
    let missing = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.status") == "404 Not Found"
    });
    let view = run.view();
    run.check("the second request is answered 404", missing, || view.to_string());
    let failed = text(&view, "api.tests");
    run.check("and its assertion fails", failed == "0/1 passed", || failed.clone());

    // The collection's mock, from its menu.
    let _ = run.drive().press("api.menu.api");
    let _ = run.drive().press("menu.Start Mock Server");
    let listening = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.mock").starts_with("Mock on 127.0.0.1:")
    });
    let view = run.view();
    run.check("Start Mock Server: it listens on 127.0.0.1", listening, || view.to_string());
    let summary = text(&view, "api.mock.summary");
    run.check(
        "the strip says what it answers from",
        summary.starts_with("0 of 2 requests answer, from 0 examples"),
        || summary.clone(),
    );
    let _ = run.drive().press("api.mock.stop");
    let stopped = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        drive.view().find("api.mock").is_none()
    });
    let view = run.view();
    run.check("Stop Mock Server stops it", stopped, || view.to_string());
}
