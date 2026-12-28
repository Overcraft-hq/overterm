//! The first thing every run asks: a window opens, reads as text, and does a
//! command. A scenario's shape, for the areas to copy.

use std::time::Duration;

use crate::{Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("a window opens, reads as text, and New Tab adds a tab", steps)
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let tabs = view.all("tab").len();
    run.check("the window reads as text", !view.roots.is_empty(), || view.to_string());
    run.check("it has a tab", tabs >= 1, || view.to_string());

    if run.perform("tabs.new") {
        let added = run.eventually(Duration::from_secs(5), |drive| {
            drive.view().all("tab").len() == tabs + 1
        });
        let now = run.view();
        run.check("New Tab adds one", added, || now.to_string());
        let selected = now.all("tab").last().is_some_and(|tab| tab.is("selected"));
        run.check("and selects it", selected, || now.to_string());
    }
}
