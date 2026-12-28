//! Swift's `dockerScenario`, its first checks: the page comes by its icon in
//! the rail (as by ⌥⌘P, whose key the window binds), over the tabs with the
//! keyboard on it, and goes by it again (docs/scenarios/169-docker.md). An
//! isolated run reaches no Docker; what the page lists against the fake
//! engine is `overterm-docker-page`'s own tests until a scenario can start
//! one.

use std::time::Duration;

use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("The Docker page comes and goes by its key, and reaches no Docker here", steps)
}

fn page(view: &View) -> Option<Node> {
    view.nodes().into_iter().find(|it| it.id == "page.docker").cloned()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let icon = view.nodes().into_iter().any(|it| it.id == "icon.docker");
    run.check("Docker is in the rail", icon, || view.to_string());
    let _ = run.drive().press("icon.docker");
    let shown = run.eventually(Duration::from_secs(5), |drive| page(&drive.view()).is_some());
    let view = run.view();
    run.check("its icon shows the Docker page", shown, || view.to_string());
    let focused = page(&view).is_some_and(|it| it.is("focused"));
    run.check("with the keyboard on it", focused, || view.to_string());
    let _ = run.drive().press("icon.docker");
    let gone = run.eventually(Duration::from_secs(5), |drive| page(&drive.view()).is_none());
    let view = run.view();
    run.check("and again hides it", gone, || view.to_string());
}
