//! Swift's `layoutsScenario`, its saving and opening (docs/scenarios/189-rest-of-the-window.md):
//! ⌘K's Save Layout… asks a name over the window, an empty one is said, a named one is kept in
//! `layouts.json` in the support folder; ⌘K then lists it, Open Layout opens it in a window of
//! its own as an island called by its name; Delete Layout asks, then forgets it. Where the
//! shell says what it runs, the pane's running command is its startup command, listed on the
//! sheet beside the pane's folder and edited there before it is kept. Relative
//! folders, splits and agents back and forth are `overterm-saved-layouts`' and the app's own
//! tests.

use std::time::Duration;

use overterm_platform::Folder;

use crate::{Run, Scenario};

const SOON: Duration = Duration::from_secs(10);

pub fn scenario() -> Scenario {
    Scenario::new("A layout is saved by name, opened in a window of its own, and deleted", steps)
}

fn palette(run: &mut Run<'_>, typed: &str) -> bool {
    if !run.perform("palette.show") {
        return false;
    }
    run.drive().type_text(typed);
    run.drive().settle(Duration::from_millis(300));
    run.drive().type_text("\r");
    true
}

fn steps(run: &mut Run<'_>) {
    let file = run.drive().platform().folders().path(Folder::Support).join("layouts.json");
    // What the pane runs is kept as its startup command: bash's integration says it.
    let says_commands = cfg!(unix);
    if says_commands {
        run.drive().type_text("mkdir -p lay && cd lay\r");
        let ready = run.eventually(SOON, |drive| {
            drive.view().all("pane").iter().any(|it| it.text.ends_with("lay"))
        });
        let view = run.view();
        run.check("a shell that says what it runs", ready, || view.to_string());
        run.drive().type_text("sleep 120\r");
        run.drive().settle(Duration::from_millis(500));
    }
    palette(run, "Save Layout");
    let asked = run.eventually(SOON, |drive| drive.view().find("layout.name").is_some());
    let view = run.view();
    run.check("Save Layout… asks its name over the window", asked, || view.to_string());
    if says_commands {
        // The sheet lists the pane with its command, which is the person's to change.
        let listed = view.find("layout.command.0.0").is_some_and(|it| it.text.contains("sleep 120"));
        run.check("the sheet lists each pane with its startup command", listed, || {
            view.to_string()
        });
        let _ = run.drive().press("layout.command.0.0");
        let _ = run.drive().key("end");
        run.drive().type_text("0");
        let edited = run.eventually(SOON, |drive| {
            drive.view().find("layout.command.0.0").is_some_and(|it| it.text.contains("sleep 1200"))
        });
        let view = run.view();
        run.check("a pane's startup command is edited on the sheet", edited, || view.to_string());
        let _ = run.drive().press("layout.name");
    }
    // Emptied, it is said; named, it is kept.
    for _ in 0..40 {
        let _ = run.drive().key("backspace");
    }
    run.drive().type_text("\r");
    let said = run.eventually(SOON, |drive| drive.view().find("layout.note").is_some());
    let view = run.view();
    run.check("a layout without a name is said, not kept", said && !file.exists(), || view.to_string());
    run.drive().type_text("Morning\r");
    let kept = run.eventually(SOON, |_| {
        std::fs::read_to_string(&file).is_ok_and(|it| it.contains("\"Morning\""))
    });
    run.check("named, it is kept in layouts.json", kept, || {
        std::fs::read_to_string(&file).unwrap_or_default()
    });
    let view = run.view();
    let gone = view.find("layout.save").is_none();
    run.check("and the question goes", gone, || view.to_string());
    if says_commands {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let command = text.contains("\"command\"") && text.contains("sleep 1200");
        run.check("the startup command is kept as the sheet had it", command, || text.clone());
    }

    palette(run, "Open Layout: Morning");
    let opened = run.eventually(SOON, |drive| {
        drive.view().nodes().iter().any(|it| it.id.starts_with("island.") && it.text == "Morning")
    });
    let view = run.view();
    run.check("Open Layout opens it as an island called by its name", opened, || view.to_string());

    palette(run, "Delete Layout: Morning");
    let asked = run.eventually(SOON, |drive| drive.view().find("question").is_some());
    if asked {
        let _ = run.drive().press("answer.0");
    }
    let forgotten = run.eventually(SOON, |_| {
        std::fs::read_to_string(&file).is_ok_and(|it| !it.contains("\"Morning\""))
    });
    run.check("Delete Layout asks, then forgets it", asked && forgotten, || {
        std::fs::read_to_string(&file).unwrap_or_default()
    });
}
