//! Swift's `apiScenario`, its first checks: the API client comes by its icon in
//! the rail (as by ⌥⌘R, whose key the window binds), over the tabs with the
//! keyboard on it, and goes by its icon again (docs/scenarios/176-api.md). What
//! it does to a collection is `overterm-api-page`'s own tests, over collections
//! in folders of their own, until a scenario can serve one.

use std::time::Duration;

use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("The API client comes and goes by its icon", steps)
}

fn page(view: &View) -> Option<Node> {
    view.nodes().into_iter().find(|it| it.id == "page.api").cloned()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let icon = view.nodes().into_iter().any(|it| it.id == "icon.api");
    run.check("the API client is in the rail", icon, || view.to_string());
    let _ = run.drive().press("icon.api");
    let shown = run.eventually(Duration::from_secs(5), |drive| page(&drive.view()).is_some());
    let view = run.view();
    run.check("its icon shows the API client", shown, || view.to_string());
    let focused = page(&view).is_some_and(|it| it.is("focused"));
    run.check("with the keyboard on it", focused, || view.to_string());
    let _ = run.drive().press("icon.api");
    let gone = run.eventually(Duration::from_secs(5), |drive| page(&drive.view()).is_none());
    let view = run.view();
    run.check("and again hides it", gone, || view.to_string());
}
