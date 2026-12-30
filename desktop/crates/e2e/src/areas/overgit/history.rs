//! Swift's `overgitGitChecks`, their history edits (GIT-G13, docs/scenarios/190-overgit.md):
//! a commit of the branch opened in Overgit offers Reword, Squash, Fix Up and Drop; Drop is
//! asked over the window first, and once said yes to the commit leaves the branch.

use std::time::Duration;

use super::repository::{Repository, commit_row};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("A commit opened in Overgit is dropped from the branch, asked first", steps)
        .given(given)
}

fn given(given: &mut Given) -> Result<(), String> {
    let repository = Repository::new(given, &["one", "two", "three"])?;
    given.keep(repository);
    Ok(())
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.overgit");
    let listed = run.eventually(Duration::from_secs(15), |drive: &mut dyn Drive| {
        commit_row(&drive.view(), "three").is_some()
    });
    let view = run.view();
    run.check("Overgit lists the tab's commits", listed, || view.to_string());
    let Some(two) = commit_row(&view, "two") else { return };
    let _ = run.drive().press(&two.id);
    let offered = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("overgit.edit.drop").is_some()
    });
    let view = run.view();
    run.check("the commit opened offers Drop", offered, || view.to_string());
    let all = ["reword", "squash", "fixup"].iter().all(|it| view.find(&format!("overgit.edit.{it}")).is_some());
    run.check("and Reword, Squash into Parent, Fix Up", all, || view.to_string());
    let _ = run.drive().press("overgit.edit.drop");
    let asked = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("confirmation").is_some_and(|it| it.text.contains("from main?"))
    });
    let view = run.view();
    run.check("Drop is asked first, the branch named", asked, || view.to_string());
    let made_again = view.find("confirmation").is_some_and(|it| it.text.contains("2 commits are made again"));
    run.check("the question counts the commits made again", made_again, || view.to_string());
    let _ = run.drive().press("confirmation.yes");
    let dropped = run.eventually(Duration::from_secs(15), |drive: &mut dyn Drive| {
        let view = drive.view();
        commit_row(&view, "two").is_none() && commit_row(&view, "three").is_some()
    });
    let view = run.view();
    run.check("said yes to, the commit leaves the branch", dropped, || view.to_string());
    let log = run.fake::<Repository>().map(|it| it.git(&["log", "--format=%s"]));
    let log = log.and_then(Result::ok).unwrap_or_default();
    run.check("git says so", log == "three\none\n", || log.clone());
}
