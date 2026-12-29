//! Swift's `diffScenario`, its first checks: the changes come beside the
//! terminal by their icon, the keyboard left where it was, as every view at
//! the right comes by its icon, and go by it again
//! (docs/scenarios/163-git-changes.md). What they read of a repository, stage
//! and commit is `overterm-changes`' own tests, over repositories of their own.

use std::time::Duration;

use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("The changes come beside the terminal and go", steps)
}

fn aside(view: &View) -> Option<Node> {
    view.nodes().into_iter().find(|it| it.id == "aside.changes").cloned()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let icon = view.nodes().into_iter().any(|it| it.id == "icon.changes");
    run.check("the changes have their icon", icon, || view.to_string());
    let _ = run.drive().press("icon.changes");
    let shown = run.eventually(Duration::from_secs(5), |drive| aside(&drive.view()).is_some());
    let view = run.view();
    run.check("its icon shows the changes beside the terminal", shown, || view.to_string());
    let focused = aside(&view).is_some_and(|it| it.is("focused"));
    run.check("the keyboard left where it was", !focused, || view.to_string());
    let _ = run.drive().press("icon.changes");
    let gone = run.eventually(Duration::from_secs(5), |drive| aside(&drive.view()).is_none());
    let view = run.view();
    run.check("and again hides them", gone, || view.to_string());
}
