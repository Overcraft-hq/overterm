//! Swift's `tabs`, check 2: the sidebar's file tree follows a `cd` in the tab in
//! front (the rest are unit tests: docs/scenarios/160-window.md). With them, a
//! new tab is selected and starts in the folder of the one in front.

use super::seen;
use crate::{Run, Scenario, System};

pub fn scenario() -> Scenario {
    Scenario::new("the file tree follows a cd, and New Tab starts where you are", steps)
        // A shell that says its folder: bash's integration.
        .only(&[System::Mac, System::Linux])
}

fn folder(view: &crate::View) -> String {
    let panel = seen::all(view, "panel").into_iter().find(|it| it.id == "panel.files");
    let folder = panel.and_then(|it| it.children.into_iter().find(|it| it.role == "folder"));
    folder.map(|it| it.text).unwrap_or_default()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    if !seen::all(&view, "panel").iter().any(|it| it.id == "panel.files") {
        seen::press(run, "icon.files");
    }
    let shows = seen::soon(run, |view| !folder(view).is_empty());
    let said = seen::said(run);
    run.check("the file tree shows the tab's folder", shows, || said);
    run.drive().type_text("mkdir -p shop && cd shop\r");
    let follows = seen::soon(run, |view| folder(view).ends_with("shop"));
    let said = seen::said(run);
    run.check("the file tree follows the cd", follows, || said);

    let before = seen::tabs(&run.view()).len();
    if run.perform("tabs.new") {
        let opened = seen::soon(run, |view| seen::tabs(view).len() == before + 1);
        let view = run.view();
        run.check("New Tab opens a second tab", opened, || view.to_string());
        let last = seen::tabs(&view).last().is_some_and(|it| it.is("selected"));
        run.check("the new tab is selected", last, || view.to_string());
        let there = seen::soon(run, |view| folder(view).ends_with("shop"));
        let said = seen::said(run);
        run.check("the new tab starts in the same folder", there, || said);
    }
}
