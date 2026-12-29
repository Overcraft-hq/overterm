//! Swift's `pullRequestScenario`, its first checks: the pull request comes
//! into the one slot at the right by its icon, the keyboard left where it
//! was, and goes by it again (docs/scenarios/190-overgit.md). What it reads of `gh` and posts is
//! `overterm-pullrequests`' own tests, over a stand-in `gh`.

use std::time::Duration;

use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("The pull request comes into the slot at the right, and goes", steps)
}

fn aside(view: &View) -> Option<Node> {
    view.nodes().into_iter().find(|it| it.id == "aside.pullrequest").cloned()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let icon = view.nodes().into_iter().any(|it| it.id == "icon.pullrequest");
    run.check("the pull request has its icon", icon, || view.to_string());
    let _ = run.drive().press("icon.pullrequest");
    let shown = run.eventually(Duration::from_secs(5), |drive| aside(&drive.view()).is_some());
    let view = run.view();
    run.check("its icon shows it at the right", shown, || view.to_string());
    let focused = aside(&view).is_some_and(|it| it.is("focused"));
    run.check("the keyboard left where it was", !focused, || view.to_string());
    let _ = run.drive().press("icon.pullrequest");
    let gone = run.eventually(Duration::from_secs(5), |drive| aside(&drive.view()).is_none());
    let view = run.view();
    run.check("and again puts it away", gone, || view.to_string());
}
