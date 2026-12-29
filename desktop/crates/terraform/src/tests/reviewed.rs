//! The roots that a review touches, planned where its head is, and what is posted of them.

use std::path::{Path, PathBuf};

use gpui::TestAppContext;
use overterm_git::review::Source;
use overterm_terraform::marked::Marked;

use super::jobs::calls;
use super::runs::{asked, asks, planned};
use super::support::{Desk, REVIEW, SECRET, Stage, production, stage};
use crate::plan::Shows;
use crate::reviewed::{Found, Section};
use crate::{Reviewed, Terraform};

const RUNS: &str = "data \"external\" \"who\" {\n  program = [\"whoami\"]\n}\n";

/// `main`, and a branch `fix` in a worktree of its own that changes the module of both
/// roots. Its commit.
fn repository() -> Option<(Desk, PathBuf, String)> {
    let desk = Desk::with_terraform()?;
    desk.git(&["init", "--quiet", "--initial-branch=main"]);
    desk.git(&["add", "--all"]);
    desk.git(&["commit", "--quiet", "--message=one"]);
    // As git takes it, which on Windows isn't with `\\?\`.
    let tree = overterm_platform::real_path(&desk.top).unwrap().with_file_name("shop-fix");
    desk.git(&["worktree", "add", "--quiet", "-b", "fix", tree.to_str().unwrap()]);
    desk.has("../shop-fix/modules/net/who.tf", RUNS);
    let at = tree.to_str().unwrap();
    desk.git(&["-C", at, "add", "--all"]);
    desk.git(&["-C", at, "commit", "--quiet", "--message=who"]);
    let commit = desk.git(&["-C", at, "rev-parse", "HEAD"]);
    Some((desk, tree, commit))
}

pub fn is_pull_request(desk: &Desk, commit: &str, is_a_forks: bool) {
    let said = serde_json::json!({
        "number": 4, "title": "Who", "headRefName": "fix", "headRefOid": commit,
        "isCrossRepository": is_a_forks, "baseRefName": "main", "state": "OPEN",
        "isDraft": false, "url": "https://github.example/acme/shop/pull/4",
    });
    desk.says("pr-view-4.stdout", &said.to_string());
    desk.says("pr-comment-4.stdout", "https://github.example/acme/shop/pull/4#1\n");
}

fn review(stage: &mut Stage, source: Source, changed: &[&str]) {
    let changed = changed.iter().map(|it| (*it).to_owned()).collect();
    let reviewed = Reviewed { root: stage.desk.top.clone(), source, changed };
    let (section, window) = (stage.reviewed.clone(), stage.window.clone());
    stage.cx.update(|w, cx| {
        window.update(cx, |it, cx| it.show_page(REVIEW.id, w, cx));
        section.look(Some(reviewed), cx);
    });
}

const PULL: Source = Source::PullRequest(4);
const CHANGED: [&str; 1] = ["modules/net/who.tf"];

fn section<R>(stage: &mut Stage, read: impl FnOnce(&Section) -> R) -> R {
    let section = stage.reviewed.0.clone();
    stage.cx.update(|_, cx| read(section.read(cx)))
}

#[track_caller]
fn found<R>(stage: &mut Stage, read: impl FnOnce(&Found) -> R) -> R {
    stage.until("the review is read", |it| section(it, |it| it.found.is_some()));
    section(stage, |it| read(it.found.as_ref().unwrap()))
}

fn says(stage: &mut Stage) -> String {
    let is_done =
        |stage: &mut Stage| section(stage, |it| it.posting.is_none() && it.says.is_some());
    stage.until("it says something", is_done);
    section(stage, |it| it.says.clone().unwrap().to_string())
}

fn posted(stage: &Stage) -> Vec<String> {
    let calls = (0..).map_while(|at| {
        std::fs::read_to_string(stage.desk.bin.join("calls").join(at.to_string())).ok()
    });
    calls.filter(|it| it.contains("argument comment")).collect()
}

#[track_caller]
fn plans(stage: &mut Stage, root: &'static str) {
    stage.click(format!("review plan {root}").leak());
    asked(stage);
    stage.click("say yes");
    planned(stage);
}

#[gpui::test]
fn its_roots_are_planned_where_its_head_is(cx: &mut TestAppContext) {
    let Some((desk, tree, commit)) = repository() else { return };
    is_pull_request(&desk, &commit, false);
    let mut stage = stage(cx, desk, Some(production("envs/prod")));
    review(&mut stage, PULL, &CHANGED);
    let roots = found(&mut stage, |it| {
        assert!(it.is_here());
        assert_eq!(it.head.as_ref().unwrap().tree.folder, tree);
        let roots = it.roots.iter().map(|it| (it.path.clone(), it.why.clone()));
        roots.collect::<Vec<_>>()
    });
    let why = "through modules/net".to_owned();
    assert_eq!(roots, [("envs/prod".to_owned(), why.clone()), ("envs/dev".to_owned(), why)]);
    // On a root that nobody has marked too, and with what a module of its runs.
    stage.click("review plan envs/dev");
    let question = asked(&mut stage);
    assert_eq!(question.title, "Plan envs/dev?");
    let lines = question.lines.join("\n");
    let whose = format!("the code of pull request #4 at {}", &commit[..7]);
    assert!(lines.contains(&whose), "{lines}");
    assert!(lines.contains("In modules/net: ") && lines.contains("data.external"), "{lines}");
    assert_eq!(calls(&stage, "plan").0, 0, "a question runs nothing");
    stage.click("say no");
    stage.cx.run_until_parked();
    assert_eq!(calls(&stage, "plan").0, 0);
    plans(&mut stage, "envs/dev");
    let (count, call) = calls(&stage, "plan");
    assert_eq!(count, 1);
    assert!(call.contains("shop-fix"), "{call}");
    // Each time.
    stage.click("review plan envs/dev");
    asked(&mut stage);
}

#[gpui::test]
fn a_yes_is_to_what_was_shown(cx: &mut TestAppContext) {
    let Some((desk, tree, commit)) = repository() else { return };
    is_pull_request(&desk, &commit, false);
    let mut stage = stage(cx, desk, Some(Marked::default()));
    review(&mut stage, PULL, &CHANGED);
    found(&mut stage, |_| {});
    stage.click("review plan envs/dev");
    asked(&mut stage);
    // The person marks it while they are asked.
    let known = stage.desk.known(Some(production("envs/dev")));
    let app: gpui::Entity<Terraform> = stage.app.clone();
    stage.cx.update(|_, cx| app.update(cx, |it, cx| it.set(known, cx)));
    stage.click("say yes");
    let again = asked(&mut stage);
    assert!(again.note.is_some() && again.is_grave, "{again:?}");
    // Somebody commits: it isn't what is reviewed any more.
    let at = tree.to_str().unwrap();
    stage.desk.git(&["-C", at, "commit", "--quiet", "--allow-empty", "--message=more"]);
    stage.click("say yes");
    let refused = |stage: &mut Stage| {
        stage.until("it refuses", |it| it.plans(|it, _, _| matches!(it.shows, Shows::Refused(..))));
        stage.plans(|it, _, _| match &it.shows {
            Shows::Refused(_, why) => why.clone(),
            _ => unreachable!(),
        })
    };
    let why = refused(&mut stage);
    assert!(why.contains("Reload the review"), "{why}");
    // Nor is a file that nobody has committed.
    stage.desk.git(&["-C", at, "reset", "--quiet", "--hard", &commit]);
    stage.desk.has("../shop-fix/envs/dev/extra.tf", RUNS);
    stage.click("review plan envs/dev");
    stage.until("it looks", |it| it.plans(|it, _, _| !matches!(it.shows, Shows::Nothing)));
    let why = refused(&mut stage);
    assert!(why.starts_with("envs/dev/extra.tf isn’t as it was committed"), "{why}");
    assert_eq!(calls(&stage, "plan").0, 0);
}

#[gpui::test]
fn what_is_posted_is_what_was_shown(cx: &mut TestAppContext) {
    let Some((desk, _, commit)) = repository() else { return };
    is_pull_request(&desk, &commit, false);
    let mut stage = stage(cx, desk, Some(Marked::default()));
    review(&mut stage, PULL, &CHANGED);
    found(&mut stage, |_| {});
    stage.click("review post");
    let said = says(&mut stage);
    assert!(said.contains("envs/dev: it isn’t planned."), "{said}");
    assert!(asks(&mut stage).is_none());

    plans(&mut stage, "envs/dev");
    stage.click("review post");
    let question = asked(&mut stage);
    assert_eq!(question.title, "Post to pull request #4?");
    assert!(question.is_destructive, "Return posts nothing");
    let shown: Vec<&str> = question.lines.iter().filter_map(|it| it.strip_prefix("│ ")).collect();
    let shown = shown.join("\n");
    assert!(shown.contains("Terraform plan") && !shown.contains(SECRET), "{shown}");
    assert!(question.lines.iter().any(|it| it.contains("envs/prod: it isn’t planned")));
    stage.cx.simulate_keystrokes("enter");
    assert!(posted(&stage).is_empty(), "nothing without a press");
    stage.click("review post");
    asked(&mut stage);
    stage.click("say yes");
    assert_eq!(says(&mut stage), "The plans were posted.");
    let calls = posted(&stage);
    assert_eq!(calls.len(), 1);
    let last = calls[0].lines().find_map(|it| it.strip_prefix("input ")).unwrap();
    assert_eq!(last, format!("{shown:?}"), "to the letter");
}

#[gpui::test]
fn a_pull_request_that_moved_isnt_posted_to(cx: &mut TestAppContext) {
    let Some((desk, tree, commit)) = repository() else { return };
    is_pull_request(&desk, &commit, false);
    let mut stage = stage(cx, desk, Some(Marked::default()));
    review(&mut stage, PULL, &CHANGED);
    found(&mut stage, |_| {});
    plans(&mut stage, "envs/dev");
    // A file of it is another since.
    let file = tree.join("envs/dev/main.tf");
    let text = std::fs::read_to_string(&file).unwrap();
    std::fs::write(&file, format!("{text}\n# more\n")).unwrap();
    stage.click("review post");
    let said = says(&mut stage);
    assert!(said.contains("envs/dev: it was planned with files that aren’t"), "{said}");
    std::fs::write(&file, text).unwrap();
    // While the person reads the question.
    stage.click("review post");
    asked(&mut stage);
    is_pull_request(&stage.desk, &"7".repeat(40), false);
    stage.click("say yes");
    let said = says(&mut stage);
    assert!(said.contains("is at 7777777 by now"), "{said}");
    assert!(posted(&stage).is_empty());
}

#[gpui::test]
fn a_head_that_isnt_here_is_said(cx: &mut TestAppContext) {
    let Some((desk, _, _)) = repository() else { return };
    // A fork's `fix` isn't this one.
    is_pull_request(&desk, &"7".repeat(40), true);
    let mut stage = stage(cx, desk, Some(Marked::default()));
    review(&mut stage, PULL, &CHANGED);
    assert!(found(&mut stage, |it| it.head.is_none() && it.roots.len() == 2));
    assert!(!stage.is_drawn("review plan envs/dev") && !stage.is_drawn("review post"));
    // Its own, and further than what is here.
    is_pull_request(&stage.desk, &"7".repeat(40), false);
    let look = |stage: &mut Stage| {
        let section = stage.reviewed.clone();
        stage.cx.update(|_, cx| section.look(None, cx));
        assert!(!stage.is_drawn("review terraform"));
        review(stage, PULL, &CHANGED);
    };
    look(&mut stage);
    assert!(found(&mut stage, |it| it.head.as_ref().unwrap().behind.is_some()));
    assert!(!stage.is_drawn("review plan envs/dev"));
    // gh is asked nothing where nothing of Terraform's has changed.
    let asked = calls(&stage, "pr").0;
    review(&mut stage, PULL, &["README.md"]);
    stage.cx.run_until_parked();
    std::thread::sleep(std::time::Duration::from_millis(300));
    stage.cx.run_until_parked();
    assert_eq!(calls(&stage, "pr").0, asked);
}

/// What is there is what is reviewed: a branch with what isn't committed.
#[gpui::test]
fn a_branch_is_planned_as_it_is(cx: &mut TestAppContext) {
    let Some((desk, _, _)) = repository() else { return };
    desk.has("envs/dev/more.tf", RUNS);
    let mut stage = stage(cx, desk, Some(Marked::default()));
    let source = Source::Uncommitted { branch: Some("main".to_owned()) };
    review(&mut stage, source, &["envs/dev/more.tf"]);
    assert_eq!(found(&mut stage, |it| it.roots[0].why.clone()), "envs/dev/more.tf");
    assert!(!stage.is_drawn("review post"));
    plans(&mut stage, "envs/dev");
    let (_, call) = calls(&stage, "plan");
    assert!(Path::new(call.lines().nth(1).unwrap()).ends_with("shop/envs/dev"), "{call}");
}
