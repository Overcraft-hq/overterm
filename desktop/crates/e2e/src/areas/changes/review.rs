//! Swift's `reviewScenario`, its first checks: Review Branch (⇧⌘R, or its icon
//! at the rail's foot, which a scenario presses: `perform` does the window's own
//! commands) brings the review over the tabs with the keyboard on it, and again
//! puts it away
//! (docs/scenarios/163-git-changes.md). Its files, keys, lines and a pull
//! request's threads are `overterm-review`'s own tests, over repositories of
//! their own and a gh that is a stand-in.

use std::time::Duration;

use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("Review Branch brings the review over the tabs", steps)
}

fn page(view: &View) -> Option<Node> {
    view.nodes().into_iter().find(|it| it.id == "page.review").cloned()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let icon = view.nodes().into_iter().any(|it| it.id == "icon.review");
    run.check("Review Branch has its icon", icon, || view.to_string());
    let _ = run.drive().press("icon.review");
    let shown = run.eventually(Duration::from_secs(5), |drive| page(&drive.view()).is_some());
    let view = run.view();
    run.check("Review Branch opens the review", shown, || view.to_string());
    let focused = page(&view).is_some_and(|it| it.is("focused"));
    run.check("the page has the keyboard", focused, || view.to_string());
    let _ = run.drive().press("icon.review");
    let gone = run.eventually(Duration::from_secs(5), |drive| page(&drive.view()).is_none());
    let view = run.view();
    run.check("again, it goes", gone, || view.to_string());
}
