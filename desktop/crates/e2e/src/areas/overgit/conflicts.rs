//! Swift's `conflictEditorChecks` (GIT-G9, docs/scenarios/190-overgit.md): a merge that stopped
//! lists its file in the changes' Conflicts group; Open puts it in the editor under "1 conflict
//! left", Three Panes lays ours and theirs beside it, Accept Theirs takes their lines through the
//! editor's own command, and Mark Resolved — offered once git holds the file unmerged and no
//! conflict is left — saves it and stages it.

use std::time::Duration;

use super::repository::Repository;
use crate::{Drive, Given, Run, Scenario, View};

const SOON: Duration = Duration::from_secs(15);

pub fn scenario() -> Scenario {
    Scenario::new("A merge's conflict is resolved in three panes and marked resolved", steps)
        .given(given)
}

/// `main` and `theirs` each changed the price's line: the merge stops on it.
fn given(given: &mut Given) -> Result<(), String> {
    let repository = Repository::new(given, &["one"])?;
    repository.write("prices.txt", "price = 1\n")?;
    repository.commit_all("the price")?;
    repository.git(&["checkout", "--quiet", "-b", "theirs"])?;
    repository.write("prices.txt", "price = 2\n")?;
    repository.commit_all("theirs")?;
    repository.git(&["checkout", "--quiet", "main"])?;
    repository.write("prices.txt", "price = 3\n")?;
    repository.commit_all("ours")?;
    let stopped = repository.git(&["merge", "--quiet", "--no-edit", "theirs"]);
    if stopped.is_ok() {
        return Err("the merge went through: no conflict to resolve".into());
    }
    given.keep(repository);
    Ok(())
}

fn text_of(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.changes");
    let listed = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("changes.conflict.prices.txt").is_some()
    });
    let view = run.view();
    run.check("the changes list the file in conflict", listed, || view.to_string());
    let counted = text_of(&view, "changes.conflicts").contains("0 of 1");
    run.check("and count it unresolved", counted, || view.to_string());
    let _ = run.drive().press("changes.conflict.prices.txt.open");
    let opened = run.eventually(SOON, |drive: &mut dyn Drive| {
        text_of(&drive.view(), "conflicts") == "1 conflict left"
    });
    let view = run.view();
    run.check("Open puts it in the editor, 1 conflict left", opened, || view.to_string());
    let _ = run.drive().press("conflicts.panes");
    let sides = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        text_of(&view, "conflicts.ours").contains("price = 3")
            && text_of(&view, "conflicts.theirs").contains("price = 2")
    });
    let view = run.view();
    run.check("Three Panes lays ours and theirs beside it", sides, || view.to_string());
    let held = view.find("conflicts.resolve").is_none();
    run.check("no Mark Resolved while a conflict is left", held, || view.to_string());
    let _ = run.drive().press("conflicts.theirs.accept");
    let offered = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("conflicts.resolve").is_some()
    });
    let view = run.view();
    run.check("Accept Theirs leaves none, and Mark Resolved is offered", offered, || {
        view.to_string()
    });
    let Some(repository) = run.fake::<Repository>() else { return };
    let _ = run.drive().press("conflicts.resolve");
    let staged = run.eventually(SOON, |_: &mut dyn Drive| {
        let unmerged = repository.git(&["diff", "--name-only", "--diff-filter=U"]);
        unmerged.is_ok_and(|it| it.trim().is_empty())
    });
    let status = repository.git(&["status", "--short"]).unwrap_or_default();
    run.check("Mark Resolved saves it and git stages it", staged, || status.clone());
    let file = repository.read("prices.txt");
    run.check("with their line", file == "price = 2\n", || file.clone());
}
