//! Swift's `dockerPanelProjectChecks` and `composeServicesChecks`, on the page
//! (docs/scenarios/169-docker.md): a compose project's detail — its services'
//! logs merged while its Logs tab shows, its Services with their verbs, Show
//! Its Logs narrowing the log to one service, its Graph's nodes and edges, the
//! project's events — a death, a Kill's signal —; Down naming its volumes
//! staying, Down and Remove Volumes naming them going and typing `down -v`.

use std::time::Duration;

use overterm_fakes::docker::{FakeContainer, FakeEngine};

use super::engine::{emitted, emitted_with, engine, shop, shown, text};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new(
        "A compose project's detail merges its services' logs and lists its services",
        steps,
    )
    .given(given)
}

fn containers() -> Vec<FakeContainer> {
    let mut all = shop();
    all[0].log = vec![(false, "listening on :80".into()), (true, "error: no favicon".into())];
    all[1].log = vec![(false, "database system is ready".into())];
    all[0].labels.insert("com.docker.compose.depends_on".into(), "db:service_started:false".into());
    all
}

fn given(given: &mut Given) -> Result<(), String> {
    engine(given, containers())
}

/// The lines the log says it has.
fn lines(drive: &mut dyn Drive) -> usize {
    let said = text(&drive.view(), "docker.logs").unwrap_or_default();
    said.split(' ').next().and_then(|it| it.parse().ok()).unwrap_or(0)
}

fn steps(run: &mut Run<'_>) {
    let Some(engine) = run.fake::<FakeEngine>() else {
        return run.check("its engine is there", false, String::new);
    };
    let answered = shown(run);
    run.check("the page says the engine answers", answered, String::new);
    let listed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("docker.group.project:shop").is_some()
    });
    let view = run.view();
    run.check("the project is listed", listed, || view.to_string());

    let _ = run.drive().press("docker.group.project:shop");
    let _ = run.drive().key("enter");
    let view = run.view();
    let opened = text(&view, "docker.detail").as_deref() == Some("docker.group.project:shop");
    run.check("↩ on its row opens its detail", opened, || view.to_string());
    let on_logs = view.find("docker.tab.logs").is_some_and(|it| it.is("selected"));
    run.check("on its Logs tab", on_logs, || view.to_string());
    let merged = run.eventually(Duration::from_secs(10), |drive| lines(drive) >= 3);
    let view = run.view();
    run.check("its running services' lines come, merged", merged, || view.to_string());

    let _ = run.drive().press("docker.tab.services");
    let view = run.view();
    let services = ["web", "db", "worker"]
        .iter()
        .all(|it| view.find(&format!("docker.service.{it}")).is_some());
    run.check("Services lists each service", services, || view.to_string());
    let verbs = ["rebuild", "restart", "logs", "follow", "pull", "one-off"]
        .iter()
        .all(|it| view.find(&format!("docker.service.web.{it}")).is_some());
    run.check("each with its verbs", verbs, || view.to_string());

    let _ = run.drive().press("docker.tab.graph");
    let view = run.view();
    let graph = text(&view, "docker.graph").unwrap_or_default();
    run.check("Graph draws an edge each dependency", graph == "web → db", || {
        view.to_string()
    });
    let nodes = ["web", "db", "worker"]
        .iter()
        .all(|it| view.find(&format!("docker.graph.{it}")).is_some());
    run.check("and a node each service, with its state", nodes, || view.to_string());
    let ports = text(&view, "docker.graph.web").is_some_and(|it| it.contains("8080→80"));
    run.check("a node says what it publishes", ports, || view.to_string());
    let _ = run.drive().press("docker.graph.db");
    let view = run.view();
    let opened = text(&view, "docker.detail").as_deref() == Some("docker.container.d1");
    run.check("a node pressed opens its service's container", opened, || view.to_string());
    let _ = run.drive().press("docker.group.project:shop");
    let _ = run.drive().key("enter");
    let _ = run.drive().press("docker.tab.services");

    let _ = run.drive().press("docker.service.db.logs");
    let narrowed = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("docker.tab.logs").is_some_and(|it| it.is("selected"))
            && text(&view, "docker.logs").is_some_and(|it| it.ends_with(", db"))
    });
    let view = run.view();
    run.check("Show Its Logs narrows the log to the service", narrowed, || view.to_string());

    let _ = run.drive().press("docker.tab.events");
    engine.set_state("d1", "exited");
    let died = emitted(run, engine, ("die", "d1"), Duration::from_secs(10), |view| {
        text(view, "docker.events").is_some_and(|it| it.contains("Died"))
    });
    let view = run.view();
    run.check("its Events tab keeps what the engine said of it", died, || view.to_string());
    let signal = [("signal", "9")];
    let killed = emitted_with(run, engine, ("kill", "w1", &signal), Duration::from_secs(10), |view| {
        text(view, "docker.events").is_some_and(|it| it.contains("Sent a signal — 9"))
    });
    let view = run.view();
    run.check("and a Kill's signal, of any of its containers", killed, || view.to_string());

    down(run, engine);
}

/// Down names the project's volumes staying, with their sizes; Down and
/// Remove Volumes names them going and types `down -v` into a new tab,
/// not run — each asked first.
fn down(run: &mut Run<'_>, engine: &FakeEngine) {
    let soon = Duration::from_secs(10);
    engine.add_compose_volume("shop_pgdata", "shop", 12_000_000);
    let _ = run.drive().key("escape");
    // Volumes read once, as the Volumes section reads them.
    run.drive().type_text("3");
    let read = run.eventually(soon, |drive: &mut dyn Drive| {
        drive.view().all("row").iter().any(|it| it.text.starts_with("shop_pgdata"))
    });
    let view = run.view();
    run.check("the project's volume is listed with the others", read, || view.to_string());
    run.drive().type_text("1");

    let asked = |run: &mut Run<'_>, item: &str, words: &str| {
        let _ = run.drive().press("docker.group.project:shop.menu");
        let _ = run.drive().press(&format!("menu.{item}"));
        run.eventually(soon, |drive: &mut dyn Drive| {
            text(&drive.view(), "confirmation").is_some_and(|it| it.contains(words))
        })
    };
    let staying = asked(run, "Down…", "Its volumes stay: shop_pgdata (12 MB)");
    let view = run.view();
    run.check("Down names the volumes that stay, with their size", staying, || view.to_string());
    let _ = run.drive().press("confirmation.no");
    let tabs = |view: &crate::View| view.all("tab").len();
    let before = tabs(&run.view());

    let going = asked(run, "Down and Remove Volumes…", "remove its volumes");
    let view = run.view();
    let words = text(&view, "confirmation").unwrap_or_default();
    let named = words.contains("shop_pgdata (12 MB)") && words.contains("their data");
    run.check("Down and Remove Volumes asks first, naming them going", going && named, || {
        view.to_string()
    });
    let _ = run.drive().press("confirmation.yes");
    let typed = run.eventually(soon, |drive: &mut dyn Drive| {
        tabs(&drive.view()) > before
            && drive.screen().is_some_and(|it| unwrapped(&it).ends_with("down-v"))
    });
    let screen = run.drive().screen().unwrap_or_default();
    run.check("then types down -v into a new tab, not run", typed, || screen.clone());
}

/// The screen's text without its spaces and line ends: a long prompt wraps
/// the line typed at it, where a row ends is no space of its own.
fn unwrapped(screen: &str) -> String {
    screen.chars().filter(|it| !it.is_whitespace()).collect()
}
