//! Swift's stacks checks (issue-tracker#62, docs/scenarios/190-overgit.md): Branches ▸
//! Stacks shows a stack whose upper branch needs a restack; Restack is asked first, and
//! once said yes to the upper branch stands on the lower one's new tip.

use std::time::Duration;

use super::repository::{Repository, commit_row};
use crate::{Drive, Given, Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("A stack that needs it is restacked from Overgit, asked first", steps)
        .given(given)
}

/// s1 on main, s2 on s1 (as gh-stack says it), then s1 moves on.
fn given(given: &mut Given) -> Result<(), String> {
    let repository = Repository::new(given, &["one"])?;
    repository.git(&["checkout", "--quiet", "-b", "s1"])?;
    repository.commit("on s1")?;
    repository.git(&["checkout", "--quiet", "-b", "s2"])?;
    repository.commit("on s2")?;
    repository.git(&["config", "branch.s2.gh-merge-base", "s1"])?;
    repository.git(&["checkout", "--quiet", "s1"])?;
    repository.commit("more on s1")?;
    repository.git(&["checkout", "--quiet", "main"])?;
    given.keep(repository);
    Ok(())
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.overgit");
    let shown = run.eventually(Duration::from_secs(15), |drive: &mut dyn Drive| {
        let view = drive.view();
        commit_row(&view, "one").is_some()
            && view.find("overgit.stackbranch.s2").is_some_and(|it| it.is("needs-restack"))
    });
    let view = run.view();
    run.check("Stacks shows s2 on s1, needing a restack", shown, || view.to_string());
    let _ = run.drive().press("overgit.stack.0.restack");
    let asked = run.eventually(Duration::from_secs(15), |drive: &mut dyn Drive| {
        drive.view().find("confirmation").is_some_and(|it| it.text.contains("Restack s1's stack?"))
    });
    let view = run.view();
    run.check("Restack is asked first", asked, || view.to_string());
    let listed = view.find("confirmation").is_some_and(|it| it.text.contains("• s2 onto s1"));
    run.check("the question lists each branch it rewrites", listed, || view.to_string());
    let _ = run.drive().press("confirmation.yes");
    let done = run.eventually(Duration::from_secs(20), |drive: &mut dyn Drive| {
        drive.view().find("overgit.said").is_some_and(|it| it.text.starts_with("Restacked 1 branch"))
    });
    let view = run.view();
    run.check("said yes to, s2 is restacked", done, || view.to_string());
    let on = run.fake::<Repository>().map(|it| it.git(&["merge-base", "--is-ancestor", "s1", "s2"]));
    run.check("s2 stands on s1's new tip", on.is_some_and(|it| it.is_ok()), String::new);
}
