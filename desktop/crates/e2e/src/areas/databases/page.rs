//! Swift's `databaseScenario`, its first checks: the page comes by its icon in
//! the rail (as by ⌥⌘B, whose key the window binds), over the tabs with the
//! keyboard on it, and goes by its icon again
//! (docs/scenarios/173-databases.md). What it does against a database is
//! `overterm-database-page`'s own tests, over SQLite files of their own, until a
//! scenario can start a server.

use std::time::Duration;

use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("The Databases page comes and goes by its icon", steps)
}

fn page(view: &View) -> Option<Node> {
    view.nodes().into_iter().find(|it| it.id == "page.database").cloned()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let icon = view.nodes().into_iter().any(|it| it.id == "icon.database");
    run.check("Databases is in the rail", icon, || view.to_string());
    let _ = run.drive().press("icon.database");
    let shown = run.eventually(Duration::from_secs(5), |drive| page(&drive.view()).is_some());
    let view = run.view();
    run.check("its icon shows the Databases page", shown, || view.to_string());
    let focused = page(&view).is_some_and(|it| it.is("focused"));
    run.check("with the keyboard on it", focused, || view.to_string());
    let _ = run.drive().press("icon.database");
    let gone = run.eventually(Duration::from_secs(5), |drive| page(&drive.view()).is_none());
    let view = run.view();
    run.check("and again hides it", gone, || view.to_string());
}
