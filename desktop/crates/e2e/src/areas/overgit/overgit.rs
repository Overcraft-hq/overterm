//! Swift's `overgitScenario`, its first checks: Overgit comes into the sidebar
//! by its icon, about the tab in front, and goes by it again
//! (docs/scenarios/190-overgit.md). What it reads of a repository, section by
//! section, and what it has git do are `overterm-overgit`'s own tests, over
//! repositories of their own.

use std::time::Duration;

use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("Overgit comes into the sidebar about the tab in front, and goes", steps)
}

fn panel(view: &View) -> Option<Node> {
    view.nodes().into_iter().find(|it| it.id == "panel.overgit").cloned()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let icon = view.nodes().into_iter().any(|it| it.id == "icon.overgit");
    run.check("Overgit has its icon", icon, || view.to_string());
    let _ = run.drive().press("icon.overgit");
    let shown = run.eventually(Duration::from_secs(5), |drive| panel(&drive.view()).is_some());
    let view = run.view();
    run.check("its icon shows Overgit in the sidebar", shown, || view.to_string());
    // Once the shell has said where it is: in a real window it starts after the window.
    let about = run.eventually(Duration::from_secs(10), |drive| {
        panel(&drive.view()).is_some_and(|it| it.children.iter().any(|it| it.role == "folder"))
    });
    let view = run.view();
    run.check("it is told the tab's folder", about, || view.to_string());
    let _ = run.drive().press("icon.overgit");
    let gone = run.eventually(Duration::from_secs(5), |drive| panel(&drive.view()).is_none());
    let view = run.view();
    run.check("and again puts it away", gone, || view.to_string());
}
