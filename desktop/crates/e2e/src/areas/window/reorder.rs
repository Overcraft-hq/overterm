//! Swift's `reorder`, checks 2, 20 and 21: the tabs and islands the drags start
//! from. The drags themselves, and that a press never moves the window, are
//! the title bar's own and want a real window (docs/scenarios/160-window.md).

use super::seen;
use crate::{Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("a tab, two islands, and two islands and a loose tab", steps)
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    run.check("a tab", seen::tabs(&view).len() == 1, || view.to_string());
    for _ in 0..4 {
        run.perform("tabs.new");
    }
    let ids: Vec<String> = seen::tabs(&run.view()).into_iter().map(|it| it.id).collect();
    if ids.len() < 5 {
        return run.check("five tabs", false, || ids.join(" "));
    }
    for pair in [[1, 2], [3, 4]] {
        seen::press(run, &ids[pair[0]]);
        seen::press(run, &format!("{}.mark", ids[pair[1]]));
        run.perform("groups.new");
        run.drive().type_text("\r");
    }
    let view = run.view();
    run.check("two islands", seen::islands(&view).len() == 2, || view.to_string());
    let strip = seen::all(&view, "strip").into_iter().next().unwrap_or_default();
    let loose = strip.children.iter().filter(|it| it.role == "tab").count() == 1;
    run.check("two islands and a loose tab", loose, || view.to_string());
}
