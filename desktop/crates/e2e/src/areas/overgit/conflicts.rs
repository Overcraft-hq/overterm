//! Swift's `gitConflictsScenario` and `conflictEditorChecks` (GIT-U5, GIT-G9,
//! docs/scenarios/190-overgit.md): a merge stopped on three conflicts — two files both changed,
//! one deleted here. The changes' Conflicts group counts them "0 of 3 resolved", each row says
//! what the sides did, and each file is listed once, as in conflict. Ask an Agent hands the
//! files and the merge to an agent, the continue left to the person. Theirs is taken for one;
//! another is opened in the editor under "1 conflict left", Three Panes lays ours and theirs
//! beside it, Accept Theirs takes their lines through the editor's own command, and Mark
//! Resolved — offered once git holds the file unmerged and no conflict is left — saves it and
//! stages it. The one deleted here stays deleted by Keep main's Deletion, and Continue commits
//! the merge, the group gone.

use std::time::Duration;

use super::repository::Repository;
use crate::{Drive, Given, Run, Scenario, View};

const SOON: Duration = Duration::from_secs(15);

pub fn scenario() -> Scenario {
    Scenario::new("A merge's conflicts are resolved, each its own way, and continued", steps)
        .given(given)
}

/// `main` and `feature/cart` each changed `app.swift` and `cart.swift`; `feature/cart` changed
/// `old.swift`, which `main` deleted: the merge stops on the three.
fn given(given: &mut Given) -> Result<(), String> {
    let repository = Repository::new(given, &[])?;
    repository.write("app.swift", "let a = 1\nlet b = 1\n")?;
    repository.write("cart.swift", "let total = 0\n")?;
    repository.write("old.swift", "let old = 1\n")?;
    repository.commit_all("Start")?;
    repository.git(&["checkout", "--quiet", "-b", "feature/cart"])?;
    repository.write("app.swift", "let a = 1\nlet b = 2\n")?;
    repository.write("cart.swift", "let total = 2\n")?;
    repository.write("old.swift", "let old = 2\n")?;
    repository.commit_all("Theirs")?;
    repository.git(&["checkout", "--quiet", "main"])?;
    repository.write("app.swift", "let a = 1\nlet b = 3\n")?;
    repository.write("cart.swift", "let total = 3\n")?;
    repository.git(&["rm", "--quiet", "old.swift"])?;
    repository.commit_all("Ours")?;
    let stopped = repository.git(&["merge", "--quiet", "--no-edit", "feature/cart"]);
    if stopped.is_ok() {
        return Err("the merge went through: no conflict to resolve".into());
    }
    given.keep(repository);
    Ok(())
}

fn text_of(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

/// The group's words: the operation and how many are resolved.
fn counted(view: &View) -> String {
    text_of(view, "changes.conflicts")
}

/// Until the group says `words`.
fn until_counted(run: &mut Run<'_>, words: &str) -> bool {
    run.eventually(SOON, |drive: &mut dyn Drive| counted(&drive.view()).contains(words))
}

/// The confirmation that came, said yes to: whether it asked about `asks`.
fn confirmed(run: &mut Run<'_>, asks: &str) -> bool {
    let asked = run.eventually(SOON, |drive: &mut dyn Drive| {
        text_of(&drive.view(), "confirmation").contains(asks)
    });
    asked && run.drive().press("confirmation.yes").is_ok()
}

fn steps(run: &mut Run<'_>) {
    let Some(repository) = run.fake::<Repository>() else { return };
    let _ = run.drive().press("icon.changes");
    let listed = until_counted(run, "0 of 3 resolved");
    let view = run.view();
    run.check("Changes counts them: 0 of 3 resolved", listed, || view.to_string());
    let merging = counted(&view).starts_with("Merging");
    run.check("…of a merge", merging, || counted(&view));
    let app = text_of(&view, "changes.conflict.app.swift.detail");
    let old = text_of(&view, "changes.conflict.old.swift.detail");
    let said = app == "both changed · 1 conflict" && old == "deleted here";
    run.check("each says what the sides did, and how many conflicts", said, || {
        format!("{app:?} {old:?}")
    });
    // Conflicts alone: each once in the list, as in conflict — never staged beside it.
    let once = ["app.swift", "cart.swift", "old.swift"].iter().all(|file| {
        let id = format!("changes.file.{file}");
        let rows: Vec<_> = view.nodes().into_iter().filter(|it| it.id == id).collect();
        rows.len() == 1 && rows[0].is("conflicted")
    });
    run.check("a conflicted file is under Conflicts alone, not Staged too", once, || {
        view.to_string()
    });
    let held = view.find("changes.conflicts.continue").is_some_and(|it| it.is("disabled"));
    run.check("Continue waits while any is left", held, || view.to_string());

    // Ask an Agent: the brief names every file, and leaves the continue to the person.
    let _ = run.drive().press("changes.conflicts.ask");
    let asked =
        run.eventually(SOON, |drive: &mut dyn Drive| drive.view().find("ask.prompt").is_some());
    let brief = text_of(&run.view(), "ask.prompt");
    let names = asked
        && brief.contains("- cart.swift (both changed · 1 conflict)")
        && brief.contains("- old.swift (deleted here)")
        && brief.contains("git merge --continue");
    run.check("Ask to Resolve's brief names the files and the merge", names, || brief.clone());
    let _ = run.drive().key("escape");
    let closed = run.eventually(SOON, |drive: &mut dyn Drive| drive.view().find("sheet").is_none());
    let view = run.view();
    run.check("…and nothing is sent unless the person sends it", closed, || view.to_string());

    // Theirs taken for one.
    let _ = run.drive().press("changes.conflict.cart.swift.theirs");
    let taken = confirmed(run, "cart.swift") && until_counted(run, "1 of 3 resolved");
    let view = run.view();
    run.check("Take Theirs: their version, resolved", taken, || counted(&view));
    let cart = repository.read("cart.swift");
    run.check("the file is theirs", cart == "let total = 2\n", || cart.clone());

    // One resolved in the editor: three panes, Accept Theirs, Mark Resolved.
    let _ = run.drive().press("changes.conflict.app.swift.open");
    let opened = run.eventually(SOON, |drive: &mut dyn Drive| {
        text_of(&drive.view(), "conflicts") == "1 conflict left"
    });
    let view = run.view();
    run.check("Open puts it in the editor, 1 conflict left", opened, || view.to_string());
    let _ = run.drive().press("conflicts.panes");
    let sides = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        text_of(&view, "conflicts.ours").contains("let b = 3")
            && text_of(&view, "conflicts.theirs").contains("let b = 2")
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
    let _ = run.drive().press("conflicts.resolve");
    let staged = until_counted(run, "2 of 3 resolved");
    let view = run.view();
    run.check("Mark Resolved saves it and git stages it", staged, || counted(&view));
    let file = repository.read("app.swift");
    run.check("with their line", file == "let a = 1\nlet b = 2\n", || file.clone());
    let resolved = ["app.swift", "cart.swift"]
        .iter()
        .all(|it| view.find(&format!("changes.resolved.{it}")).is_some());
    run.check("the resolved are listed as resolved", resolved, || view.to_string());

    // The one deleted here stays deleted: ours has no version.
    let keep = text_of(&view, "changes.conflict.old.swift.ours");
    let offered = keep == "Keep main’s Deletion…";
    run.check("the one deleted here offers Keep main's Deletion", offered, || keep.clone());
    let _ = run.drive().press("changes.conflict.old.swift.ours");
    let kept = confirmed(run, "old.swift") && until_counted(run, "3 of 3 resolved");
    let view = run.view();
    run.check("Keep main's Deletion removes it", kept, || counted(&view));
    let tracked = repository.git(&["ls-files", "--", "old.swift"]).unwrap_or_default();
    let gone = tracked.trim().is_empty() && repository.read("old.swift").is_empty();
    run.check("and the file is gone", gone, || tracked.clone());

    // Continue: the merge committed, the group gone.
    let open = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("changes.conflicts.continue").is_some_and(|it| !it.is("disabled"))
    });
    let _ = run.drive().press("changes.conflicts.continue");
    let ended = open
        && run.eventually(SOON, |drive: &mut dyn Drive| {
            drive.view().find("changes.conflicts").is_none()
        });
    let view = run.view();
    run.check("Continue commits the merge, and the group is gone", ended, || view.to_string());
    let parents = repository.git(&["rev-list", "--parents", "-n", "1", "HEAD"]);
    let parents = parents.unwrap_or_default();
    let merged = parents.split_whitespace().count() == 3;
    run.check("HEAD is the merge commit", merged, || parents.clone());
}
