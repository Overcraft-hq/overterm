//! Swift's `paneCommandsChecks` and the blocks scenario's window part
//! (docs/scenarios/189-rest-of-the-window.md): what a shell said it ran is listed by
//! Commands Run in This Pane…, newest first, a failure marked and listed alone by Failures
//! only; Return types one again and the list goes; Copy the Last Command's Output and Run
//! the Last Command Again can be done. What a command's output is and what is said of it
//! are `overterm-blocks-view`'s own tests.

use std::time::Duration;

use crate::{Run, Scenario, System, View};

const SOON: Duration = Duration::from_secs(10);

pub fn scenario() -> Scenario {
    Scenario::new("Commands Run in This Pane lists what the shell ran", steps)
        // A shell that says what it runs: bash's integration.
        .only(&[System::Mac, System::Linux])
}

fn rows(view: &View) -> Vec<String> {
    let rows = view.nodes().into_iter().filter(|it| it.id.starts_with("commands.row."));
    rows.map(|it| it.text.clone()).collect()
}

fn steps(run: &mut Run<'_>) {
    // The shell says its folder once its integration is in: what it runs is said from then.
    run.drive().type_text("mkdir -p blk && cd blk\r");
    let ready = run.eventually(SOON, |drive| {
        drive.view().all("pane").iter().any(|it| it.text.ends_with("blk"))
    });
    let view = run.view();
    run.check("a shell that says what it runs", ready, || view.to_string());
    run.drive().type_text("echo blockone\r");
    run.drive().type_text("false\r");
    run.drive().type_text("echo blockthree\r");
    // The list is what was run when it opened: opened again until the third has ended.
    let mut listed = false;
    for _ in 0..40 {
        if !run.perform("terminal.commands") {
            break;
        }
        if rows(&run.view()).first().is_some_and(|it| it.starts_with("echo blockthree") && !it.ends_with("running")) {
            listed = true;
            break;
        }
        run.perform("terminal.commands");
        run.drive().settle(Duration::from_millis(250));
    }
    let view = run.view();
    run.check("the list has the pane's commands", listed, || view.to_string());
    let rows_now = rows(&view);
    let newest = rows_now.first().is_some_and(|it| it.starts_with("echo blockthree"));
    run.check("newest first", newest, || view.to_string());
    let failed = view.nodes().into_iter().any(|it| it.id.starts_with("commands.row.") && it.is("failed") && it.text.starts_with("false"));
    run.check("the failure is marked", failed, || view.to_string());
    run.drive().type_text("\t");
    let view = run.view();
    let alone = rows(&view).len() == 1 && rows(&view)[0].starts_with("false");
    run.check("failures only: the one that failed", alone, || view.to_string());
    run.drive().type_text("\t\r");
    let view = run.view();
    run.check("Return closes the list", view.find("commands").is_none(), || view.to_string());
    let copied = run.perform("terminal.copyOutput");
    run.check("Copy the Last Command's Output can be done", copied, String::new);
    let typed = run.perform("terminal.rerun");
    run.check("Run the Last Command Again can be done", typed, String::new);
}
