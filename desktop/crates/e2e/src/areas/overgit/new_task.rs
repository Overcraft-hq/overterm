//! New Task from a pull request (GIT-G2, docs/scenarios/190-overgit.md): Overgit's Pull
//! Requests lists the repository's, a row opens it in the pane at the right, and its New Task…
//! opens New Task's sheet filled with its branch and what the agent is told. Over a stand-in
//! gh the run was handed (`OVERTERM_GH`): it answers from files and reaches nobody. A shell
//! script: Unix's alone.

use std::path::{Path, PathBuf};
use std::time::Duration;

use super::repository::Repository;
use crate::{Drive, Given, Run, Scenario, System, View};

const SOON: Duration = Duration::from_secs(15);

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
echo "$*" >> "$here/asked"
case "$*" in
  "pr list"*) cat "$here/list.json" ;;
  "pr view 7 --json"*) cat "$here/detail.json" ;;
  "pr view"*) echo 'no pull requests found for branch "main"' >&2; exit 1 ;;
  "api repos/{owner}/{repo}/pulls/7/comments"*) printf '[]' ;;
  *) echo "unknown: $*" >&2; exit 1 ;;
esac
"#;

const LIST: &str = r#"[{"number":7,"title":"Faster prices","headRefName":"feature","headRefOid":"abc","isCrossRepository":false,"baseRefName":"main","state":"OPEN","isDraft":false,"url":"https://github.com/acme/shop/pull/7","statusCheckRollup":[]}]"#;

const DETAIL: &str = r#"{"number":7,"title":"Faster prices","headRefName":"feature","headRefOid":"abc","isCrossRepository":false,"baseRefName":"main","state":"OPEN","isDraft":false,"url":"https://github.com/acme/shop/pull/7","statusCheckRollup":[],"body":"","author":{"login":"ayla"},"additions":1,"deletions":0,"changedFiles":1,"comments":[],"reviews":[]}"#;

pub fn scenario() -> Scenario {
    Scenario::new("A pull request opens New Task on its branch", steps)
        .given(given)
        .only(&[System::Mac, System::Linux])
}

/// The stand-in's folder: what it was asked is written there.
struct StandIn(PathBuf);

fn given(given: &mut Given) -> Result<(), String> {
    let repository = Repository::new(given, &["one"])?;
    repository.git(&["checkout", "--quiet", "-b", "feature"])?;
    repository.commit("faster prices")?;
    repository.git(&["checkout", "--quiet", "main"])?;
    let folder = given.root().join("gh-stand-in");
    let made = |error: std::io::Error| format!("the stand-in: {error}");
    std::fs::create_dir_all(&folder).map_err(made)?;
    std::fs::write(folder.join("list.json"), LIST).map_err(made)?;
    std::fs::write(folder.join("detail.json"), DETAIL).map_err(made)?;
    let program = folder.join("gh");
    std::fs::write(&program, SCRIPT).map_err(made)?;
    executable(&program).map_err(made)?;
    given.hand("OVERTERM_GH", program.into_os_string())?;
    given.keep(repository);
    given.keep(StandIn(folder));
    Ok(())
}

#[cfg(unix)]
fn executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn executable(_: &Path) -> std::io::Result<()> {
    Ok(())
}

fn text_of(view: &View, id: &str) -> Option<String> {
    view.find(id).map(|it| it.text.clone())
}

fn steps(run: &mut Run<'_>) {
    let _ = run.drive().press("icon.overgit");
    let section = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("overgit.section.pullrequests").is_some()
    });
    let view = run.view();
    run.check("Overgit has its Pull Requests section", section, || view.to_string());
    if !view.find("overgit.section.pullrequests").is_some_and(|it| it.is("open")) {
        let _ = run.drive().press("overgit.section.pullrequests");
    }
    let listed = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("overgit.pull.7").is_some()
    });
    let view = run.view();
    run.check("it lists the repository's pull request", listed, || view.to_string());
    let _ = run.drive().press("overgit.pull.7");
    let shown = run.eventually(SOON, |drive: &mut dyn Drive| {
        drive.view().find("pullrequest.newTask").is_some()
    });
    let view = run.view();
    let said = text_of(&view, "pullrequest.shown").unwrap_or_default();
    run.check("the row opens it in the pane, New Task… offered", shown, || view.to_string());
    run.check("the pane says which", said == "#7 Faster prices", || said.clone());
    let _ = run.drive().press("pullrequest.newTask");
    let filled = run.eventually(SOON, |drive: &mut dyn Drive| {
        text_of(&drive.view(), "task.branch").as_deref() == Some("feature")
    });
    let view = run.view();
    run.check("New Task's sheet opens on its branch", filled, || view.to_string());
    let base = text_of(&view, "task.base").unwrap_or_default();
    // The repository has the branch: it is checked out as it is, nothing begun from origin's.
    let as_it_is = !base.starts_with("origin/");
    run.check("the repository has it: nothing fetched", as_it_is, || base.clone());
    let text = text_of(&view, "task.text").unwrap_or_default();
    let told = text.starts_with("Pull request #7: Faster prices");
    run.check("the agent is told which pull request", told, || text.clone());
    let asked = run.fake::<StandIn>().map(|it| it.0.join("asked"));
    let asked = asked.and_then(|it| std::fs::read_to_string(it).ok()).unwrap_or_default();
    let by_stand_in = asked.lines().any(|it| it.starts_with("pr view 7 --json"));
    run.check("gh was the run's stand-in", by_stand_in, || asked.clone());
}
