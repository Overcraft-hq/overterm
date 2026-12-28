//! Swift's `session`, checks 9–11: what changes is written to `session.json`
//! as it changes, the panes too, and also while another tab keeps printing.
//! What comes back from the file, and that a run killed while writing leaves
//! it whole, are the app's and the layout's tests (docs/scenarios/160-window.md).

use std::time::Duration;

use overterm_platform::Folder;
use serde_json::Value;

use super::seen;
use crate::{Run, Scenario, System};

pub fn scenario() -> Scenario {
    Scenario::new("a change is in session.json soon, also while a tab keeps printing", steps)
        // A shell to print with.
        .only(&[System::Mac, System::Linux])
}

/// The session as the file has it now; none while there is none.
fn session(run: &mut Run<'_>) -> Value {
    let file = run.drive().platform().folders().path(Folder::Support).join("session.json");
    let text = std::fs::read_to_string(file).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

fn saved(run: &mut Run<'_>, holds: impl Fn(&Value) -> bool) -> bool {
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    loop {
        if holds(&session(run)) {
            return true;
        }
        if std::time::Instant::now() > deadline {
            return false;
        }
        run.drive().settle(Duration::from_millis(50));
    }
}

fn steps(run: &mut Run<'_>) {
    run.perform("splits.right");
    let split = |it: &Value| it["tabs"][0]["panes"]["split"].is_object();
    let written = saved(run, split);
    let file = session(run);
    run.check("a change is autosaved", written, || file.to_string());
    let panes = file["tabs"][0]["panes"]["split"]["axis"] == "horizontal";
    run.check("with the panes", panes, || file.to_string());

    // A tab that never stops printing, and a change in another.
    run.perform("tabs.new");
    run.drive().type_text("while :; do echo printing; sleep 0.05; done\r");
    run.drive().settle(Duration::from_millis(300));
    let first = seen::tabs(&run.view()).first().map(|it| it.id.clone()).unwrap_or_default();
    seen::press(run, &first);
    run.perform("tabs.pin");
    let pinned = saved(run, |it| it["tabs"][0]["isPinned"] == true);
    let file = session(run);
    run.check("a change is saved while another tab keeps changing", pinned, || file.to_string());
}
