//! Swift's `spotlightScenario`, its window's part (docs/scenarios/189-rest-of-the-window.md):
//! Search Terminal & Files… lays the search over the window with the keyboard in its field;
//! it finds the query in the terminal and in a file of the checkout, ⇥ goes to Files and
//! only files, the command again puts it away, and Return on the terminal's row ends it there;
//! ⇧↩ keeps the file results open at the right, and a line there opens its file.
//! What it finds and says, the switches and the other panes are `overterm-search-view`'s own
//! tests.

use std::time::Duration;

use crate::{Run, Scenario, System, View};

const SOON: Duration = Duration::from_secs(10);

pub fn scenario() -> Scenario {
    Scenario::new("Search Terminal & Files finds the terminal and the checkout", steps)
        // A shell that says its folder: bash's integration.
        .only(&[System::Mac, System::Linux])
}

fn has(view: &View, id: &str) -> bool {
    view.find(id).is_some()
}

fn steps(run: &mut Run<'_>) {
    run.drive().type_text(
        "mkdir -p shop && cd shop && git init -q && printf 'one\\nthe spotneedle line\\n' > notes.txt && echo spotneedle\r",
    );
    let there = run.eventually(SOON, |drive| {
        drive.view().all("pane").iter().any(|it| it.text.ends_with("shop"))
    });
    let view = run.view();
    run.check("a tab in a checkout", there, || view.to_string());
    if !run.perform("search.files") {
        return;
    }
    let view = run.view();
    run.check("Search Terminal & Files lays it over the window", has(&view, "spotlight"), || {
        view.to_string()
    });
    let focused = view.find("spotlight.field").is_some_and(|it| it.is("focused"));
    run.check("with the keyboard in its field", focused, || view.to_string());
    run.drive().type_text("spotneedle");
    let found = run.eventually(SOON, |drive| {
        let view = drive.view();
        has(&view, "spotlight.row.terminal") && has(&view, "spotlight.row.c:notes.txt:2")
    });
    let view = run.view();
    run.check("it finds the query in the terminal and in a file", found, || view.to_string());
    let all = view.find("spotlight.scope.all").is_some_and(|it| it.is("selected"));
    run.check("it opens on All", all, || view.to_string());
    run.drive().type_text("\t");
    let view = run.view();
    let files = view.find("spotlight.scope.files").is_some_and(|it| it.is("selected"));
    run.check("⇥: Files", files, || view.to_string());
    let only = !has(&view, "spotlight.row.terminal") && has(&view, "spotlight.row.c:notes.txt:2");
    run.check("and only files", only, || view.to_string());
    if run.perform("search.files") {
        let view = run.view();
        run.check("again, it goes", !has(&view, "spotlight"), || view.to_string());
    }
    if !run.perform("search.files") {
        return;
    }
    run.drive().type_text("spotneedle");
    let counted = run.eventually(SOON, |drive| {
        let view = drive.view();
        view.find("spotlight.row.terminal").is_some_and(|it| it.is("selected"))
    });
    let view = run.view();
    run.check("the terminal's row comes first", counted, || view.to_string());
    run.drive().type_text("\r");
    let view = run.view();
    run.check("Return on it ends the search there", !has(&view, "spotlight"), || {
        view.to_string()
    });

    // Open Results in a Tab: the file contents kept at the right, a line opened from there.
    if !run.perform("search.files") {
        return;
    }
    run.drive().type_text("spotneedle");
    let _ = run.eventually(SOON, |drive| has(&drive.view(), "spotlight.row.c:notes.txt:2"));
    let _ = run.drive().key("shift-enter");
    let kept = run.eventually(SOON, |drive| has(&drive.view(), "searchResults.line.notes.txt:2"));
    let view = run.view();
    run.check("⇧↩ keeps the file results open at the right", kept && !has(&view, "spotlight"), || {
        view.to_string()
    });
    let summary = view.find("searchResults.summary").is_some_and(|it| it.text == "1 line in 1 file");
    run.check("and says what it found", summary, || view.to_string());
    let _ = run.drive().press("searchResults.line.notes.txt:2");
    let opened = run.eventually(SOON, |drive| {
        drive.view().all("pane").iter().any(|it| it.is("file") && it.text.contains("notes.txt"))
    });
    let view = run.view();
    let stays = has(&view, "searchResults.line.notes.txt:2");
    run.check("a line opens its file, and the list stays", opened && stays, || view.to_string());
}
