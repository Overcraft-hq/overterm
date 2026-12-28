//! Swift's `browserScenario`, its first checks: the browser comes beside the
//! terminal by its icon in the rail, the keyboard left where it was, as every
//! view at the right comes by its icon, and goes by it again
//! (docs/scenarios/179-browser.md).
//! What it does with pages is `overterm-browser-column`'s own tests and the
//! page itself `overterm-webview`'s, until a scenario has a real window.

use std::time::Duration;

use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("The browser comes beside the terminal and goes", steps)
}

fn aside(view: &View) -> Option<Node> {
    view.nodes().into_iter().find(|it| it.id == "aside.browser").cloned()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let icon = view.nodes().into_iter().any(|it| it.id == "icon.browser");
    run.check("the browser is in the rail", icon, || view.to_string());
    let _ = run.drive().press("icon.browser");
    let shown = run.eventually(Duration::from_secs(5), |drive| aside(&drive.view()).is_some());
    let view = run.view();
    run.check("its icon shows the browser beside the terminal", shown, || view.to_string());
    let focused = aside(&view).is_some_and(|it| it.is("focused"));
    run.check("the keyboard left where it was", !focused, || view.to_string());
    let _ = run.drive().press("icon.browser");
    let gone = run.eventually(Duration::from_secs(5), |drive| aside(&drive.view()).is_none());
    let view = run.view();
    run.check("and again hides it", gone, || view.to_string());

}
