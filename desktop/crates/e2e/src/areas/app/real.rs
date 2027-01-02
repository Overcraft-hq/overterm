//! The app in a real window, started as a person starts it (`open`): its
//! window comes on a screen, its shell starts and says where it is, New Tab
//! adds a tab, Settings opens its page, and a tab moved to a new window opens
//! a second real window in front. What the test window can't say: that the
//! system gave the app its windows, and that a real shell runs in them.

use std::time::Duration;

use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("the app in a real window: a shell, a tab, Settings, a second window", steps)
        .window()
}

fn windows(view: &View) -> Vec<&Node> {
    view.roots.iter().filter(|it| it.role == "window").collect()
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    let front = windows(&view).first().is_some_and(|it| it.is("front"));
    run.check("a real window comes, in front", front, || view.to_string());
    let tabs = view.all("tab").len();
    run.check("with a tab", tabs == 1, || view.to_string());
    let says = run.eventually(Duration::from_secs(20), |drive| {
        drive.view().all("pane").iter().any(|it| !it.text.trim().is_empty())
    });
    let view = run.view();
    run.check("its shell starts and says where it is", says, || view.to_string());

    if run.perform("tabs.new") {
        let added = run.eventually(Duration::from_secs(10), |drive| {
            drive.view().all("tab").len() == tabs + 1
        });
        let view = run.view();
        run.check("New Tab adds one", added, || view.to_string());
    }

    let pressed = run.drive().press("icon.settings");
    let shown = pressed.is_ok()
        && run.eventually(Duration::from_secs(10), |drive| {
            drive.view().find("page.settings").is_some()
        });
    let view = run.view();
    run.check("Settings opens its page by its icon", shown, || format!("{pressed:?}\n{view}"));

    if run.perform("tabs.moveToNewWindow") {
        let two = run.eventually(Duration::from_secs(10), |drive| windows(&drive.view()).len() == 2);
        let view = run.view();
        run.check("a tab moved to a new window opens a second", two, || view.to_string());
        let moved = windows(&view)
            .first()
            .is_some_and(|it| it.walk().iter().filter(|it| it.role == "tab").count() == 1);
        run.check("in front, with the tab", moved, || view.to_string());
    }
}
