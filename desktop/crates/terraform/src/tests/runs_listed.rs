//! The list of what was run.

use std::time::SystemTime;

use gpui::TestAppContext;
use overterm_terraform::command::command;
use overterm_terraform::marked::Marked;
use overterm_terraform_run::{By, Old, Went, What, Wrote};

use super::jobs::MOCKED;
use super::runs::{asked, planned, ready};
use super::support::{SECRET, Stage};
use crate::jobs::Job;
use crate::plan::Shows;

#[track_caller]
fn listed(stage: &mut Stage, all: usize) {
    stage.until("all are listed, and over", |it| {
        it.plans(|it, _, _| it.runs.len() == all && it.runs.iter().all(|it| it.end.is_some()))
    });
}

#[gpui::test]
fn what_was_run_is_listed_and_opens_again(cx: &mut TestAppContext) {
    let tests = |desk: &super::support::Desk| {
        desk.has("envs/dev/tests/net.tftest.hcl", MOCKED);
        desk.says("test.stdout", super::jobs::TESTED);
        desk.says("test.exit", "1");
    };
    let Some(mut stage) = ready(cx, Marked::default(), tests) else { return };
    stage.click("plan");
    planned(&mut stage);
    let first = stage.plans(|it, _, _| match &it.shows {
        Shows::Plan(run, _) => run.id().to_owned(),
        _ => unreachable!(),
    });
    stage.roots(|_, _| ());
    let roots = stage.roots.clone();
    stage.cx.update(|w, cx| roots.update(cx, |it, cx| it.run(Job::Test(None), w, cx)));
    stage.until("it is tested", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Test(run, _) if run.is_over()))
    });
    stage.click("runs");
    listed(&mut stage, 2);
    let lines = stage.plans(|it, _, _| it.runs.clone());
    assert_eq!(lines[0].what, What::Test(None), "the last comes first");
    assert!(matches!(&lines[0].end, Some((Went::Badly, _))));
    assert_eq!((lines[1].by, &*lines[1].place.root), (By::Person, "envs/dev"));
    let (went, words) = lines[1].end.clone().unwrap();
    assert_eq!((went, &*words), (Went::Well, "+3 ~1 -0 ±1"));
    assert!(!format!("{lines:?}").contains(SECRET));

    // One that is kept opens, with what it was asked for.
    let press = |number: usize| -> &'static str { format!("run {number}").leak() };
    stage.click(press(lines[0].number()));
    stage.until("the tests are there", |it| {
        it.plans(|it, _, _| matches!(it.shows, Shows::Test(..)))
    });
    stage.click("runs");
    listed(&mut stage, 2);
    stage.click(press(lines[1].number()));
    planned(&mut stage);
    let is_it = stage.plans(|it, _, _| match &it.shows {
        Shows::Plan(run, _) => run.id() == first,
        _ => false,
    });
    assert!(is_it);
    // And back is to what was there before.
    stage.click("runs");
    stage.click("back");
    assert!(stage.is_drawn("apply"));
}

/// Of a root the last few are kept, and every line is.
#[gpui::test]
fn a_plan_that_has_gone_leaves_its_line(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    for _ in 0..4 {
        stage.click("plan");
        planned(&mut stage);
    }
    stage.click("apply");
    asked(&mut stage);
    stage.click("say yes");
    stage.until("it has ended", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Apply(run) if run.is_over()))
    });
    stage.click("done");
    stage.click("runs");
    listed(&mut stage, 5);
    let kept = stage.plans(|it, _, cx| {
        let session = it.session(cx);
        it.runs.iter().map(|it| session.opened(it).is_some()).collect::<Vec<_>>()
    });
    assert_eq!(kept, [false, true, true, true, false], "the apply's end was seen");
    let gone = stage.plans(|it, _, _| (it.runs[0].clone(), it.runs[4].number()));
    assert_eq!(gone.0.what, What::Apply);
    assert_eq!(gone.0.end.unwrap().1, "0 added, 1 changed, 0 destroyed");
    stage.click(format!("run {}", gone.1).leak());
    assert!(stage.plans(|it, _, _| matches!(it.shows, Shows::Runs(_))), "nothing opens");
}

/// Whichever state it was: the plan says that it is old, and the list why.
#[gpui::test]
fn a_write_in_a_terminal_makes_a_plan_old_and_is_listed(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    let (session, top) = stage.plans(|it, _, cx| match &it.shows {
        Shows::Plan(run, _) => (it.session(cx), run.place().checkout.clone()),
        _ => unreachable!(),
    });
    let apply = command("terraform apply").unwrap();
    let typed = session.typed(&apply, Wrote::Checkout(top), SystemTime::now());
    stage.until("the plan is old", |it| it.plans(|it, _, _| matches!(it.old, Some(Old::State))));
    typed.ends(None);
    stage.click("runs");
    listed(&mut stage, 2);
    let line = stage.plans(|it, _, _| it.runs[0].clone());
    assert_eq!(line.by, By::Terminal);
    stage.click(format!("run {}", line.number()).leak());
    assert!(stage.plans(|it, _, _| matches!(it.shows, Shows::Runs(_))), "there is no more of it");
}
