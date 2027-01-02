//! Swift's `reviewScenario`, its layout checks (docs/scenarios/163-git-changes.md): a
//! change under review is side by side, Unified lays it in one column, a line a row, and the
//! review that comes next is laid out as this one was left.

use std::time::Duration;

use crate::areas::overgit::repository::Repository;
use crate::{Drive, Given, Run, Scenario, View};

const SOON: Duration = Duration::from_secs(15);

pub fn scenario() -> Scenario {
    Scenario::new("A review is laid out Unified, and the next one is too", steps).given(given)
}

/// The home a repository with `prices.txt`, two of its lines changed and not committed.
fn given(given: &mut Given) -> Result<(), String> {
    let repository = Repository::new(given, &[])?;
    let lines: String = (1..=20).map(|it| format!("line {it}\n")).collect();
    repository.write("prices.txt", &lines)?;
    repository.commit_all("Start")?;
    let changed = lines.replace("line 3\n", "LINE 3\n").replace("line 15\n", "LINE 15\n");
    repository.write("prices.txt", &changed)?;
    given.keep(repository);
    Ok(())
}

fn layout(view: &View) -> String {
    view.find("review.layout").map(|it| it.states.join(" ")).unwrap_or_default()
}

fn rows(view: &View) -> usize {
    view.find("review.diff").and_then(|it| it.text.parse().ok()).unwrap_or(0)
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.review");
    let shown = run.eventually(SOON, |drive: &mut dyn Drive| rows(&drive.view()) > 0);
    let view = run.view();
    run.check("the review shows the change, side by side", shown && layout(&view) == "split", || {
        view.to_string()
    });
    let split = rows(&view);
    let _ = run.drive().press("review.layout.unified");
    let unified = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        layout(&view) == "unified" && rows(&view) > split
    });
    let view = run.view();
    run.check("Unified lays it in one column, a line a row", unified, || view.to_string());
    let _ = run.drive().press("icon.review");
    let _ = run.eventually(SOON, |drive: &mut dyn Drive| drive.view().find("page.review").is_none());
    let _ = run.drive().press("icon.review");
    let again = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("page.review").is_some() && layout(&view) == "unified"
    });
    let view = run.view();
    run.check("the next review is laid out as this one was left", again, || view.to_string());
}
