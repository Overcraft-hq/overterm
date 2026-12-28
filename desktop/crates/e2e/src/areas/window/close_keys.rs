//! Swift's `closeKeys`: Close on a tab asks before it closes it, whatever
//! runs (closing always asks by default), and Cancel keeps it; New Window
//! opens a second window with a tab of its own, which closes again. Ghostty's
//! inspector and reload aren't here (docs/scenarios/160-window.md).

use super::seen;
use crate::{Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("Close asks, Cancel keeps, and New Window opens a window of its own", steps)
}

fn windows(view: &crate::View) -> usize {
    view.roots.iter().filter(|it| it.role == "window").count()
}

fn steps(run: &mut Run<'_>) {
    run.perform("tabs.new");
    let view = run.view();
    let name = seen::selected(&view).map(|it| it.text).unwrap_or_default();
    run.check("a tab", seen::tabs(&view).len() == 2, || view.to_string());
    run.perform("tabs.close");
    let view = run.view();
    let asks = seen::prompt(&view).is_some_and(|it| it.text.contains("Close"));
    run.check(&format!("Close on tab “{name}” asks to close it"), asks, || view.to_string());
    if asks {
        seen::press(run, "prompt.Cancel");
        let view = run.view();
        run.check("Cancel keeps the tab", seen::tabs(&view).len() == 2, || view.to_string());
        run.perform("tabs.close");
        seen::press(run, "prompt.Close Tab");
        let closed = seen::soon(run, |view| seen::tabs(view).len() == 1);
        let said = seen::said(run);
        run.check("Close Tab closes it", closed, || said);
    }

    let before = seen::tabs(&run.view()).len();
    if run.perform("window.new") {
        let opened = seen::soon(run, |view| windows(view) == 2);
        let view = run.view();
        run.check("New Window opens a second window", opened, || view.to_string());
        run.check("with a tab of its own", seen::tabs(&view).len() == 1, || view.to_string());
        let first = view.roots.iter().find(|it| !it.is("front")).cloned().unwrap_or_default();
        let here = first.walk().into_iter().filter(|it| it.role == "tab").count();
        run.check("and no tab here", here == before, || view.to_string());
        run.perform("window.close");
        let view = run.view();
        if seen::prompt(&view).is_some() {
            seen::press(run, "prompt.Close Window");
        }
        let gone = seen::soon(run, |view| windows(view) == 1);
        let said = seen::said(run);
        run.check("closed, it leaves the list", gone, || said);
    }
}
