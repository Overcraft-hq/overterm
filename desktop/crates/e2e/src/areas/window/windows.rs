//! Swift's `windows` and its moves: New Window's tab in no island, every
//! window in the app's list, a tab moved to a new window running there, an
//! island moved with all its tabs, and a window left empty closing.

use super::seen;
use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("windows open, take tabs and islands, and close when left empty", steps)
}

fn windows(view: &View) -> Vec<&Node> {
    view.roots.iter().filter(|it| it.role == "window").collect()
}

fn tabs_of(window: &Node) -> Vec<String> {
    window.walk().into_iter().filter(|it| it.role == "tab").map(|it| it.id.clone()).collect()
}

fn steps(run: &mut Run<'_>) {
    let only = run.drive().perform("tabs.moveToNewWindow");
    run.check("a window's only tab can't move to a new one", only.is_err(), || format!("{only:?}"));
    run.perform("tabs.new");
    let view = run.view();
    let moving = seen::selected(&view).map(|it| it.id).unwrap_or_default();
    if run.perform("tabs.moveToNewWindow") {
        let two = seen::soon(run, |view| windows(view).len() == 2);
        let view = run.view();
        run.check("Move Tab to New Window opens one", two, || view.to_string());
        let there = tabs_of(&seen::front(&view)) == [moving.clone()];
        run.check("the tab in it", there, || view.to_string());
        let left = windows(&view).iter().filter(|it| !it.is("front")).all(|it| {
            let tabs = tabs_of(it);
            tabs.len() == 1 && !tabs.contains(&moving)
        });
        run.check("and the window it left keeps the rest", left, || view.to_string());
        let pane = seen::panes(&view).len() == 1;
        run.check("its pane came with it", pane, || view.to_string());
    }

    run.perform("tabs.new");
    run.perform("groups.new");
    let view = run.view();
    let island = seen::islands(&view).into_iter().next();
    run.check("an island made", island.is_some(), || view.to_string());
    if let Some(island) = island {
        run.drive().type_text("\r");
        let members: Vec<String> =
            island.children.iter().filter(|it| it.role == "tab").map(|it| it.id.clone()).collect();
        if run.perform("groups.moveToNewWindow") {
            let three = seen::soon(run, |view| windows(view).len() == 3);
            let view = run.view();
            run.check("Move Group to New Window opens one", three, || view.to_string());
            let taken = seen::islands(&view).len() == 1 && tabs_of(&seen::front(&view)) == members;
            run.check("Move Group to New Window takes the island", taken, || view.to_string());
            let nowhere = windows(&view)
                .iter()
                .filter(|it| !it.is("front"))
                .all(|it| tabs_of(it).iter().all(|tab| !members.contains(tab)));
            run.check("and leaves it nowhere else", nowhere, || view.to_string());
        }
    }

    let before = windows(&run.view()).len();
    if run.perform("window.new") {
        let more = seen::soon(run, |view| windows(view).len() == before + 1);
        let view = run.view();
        run.check("New Window opens another window", more, || view.to_string());
        let loose = seen::tabs(&view).len() == 1 && seen::islands(&view).is_empty();
        run.check("with one tab, in no island", loose, || view.to_string());
        run.perform("window.close");
        if seen::prompt(&run.view()).is_some() {
            seen::press(run, "prompt.Close Window");
        }
        let gone = seen::soon(run, |view| windows(view).len() == before);
        let said = seen::said(run);
        run.check("a closed window leaves the list", gone, || said);
    }
}
