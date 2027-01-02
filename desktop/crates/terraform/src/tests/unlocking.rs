//! A lock that stopped a plan, from the press to its end.

use futures::executor::block_on;
use gpui::TestAppContext;
use overterm_terraform::command::of_process;
use overterm_terraform::marked::{Mark, Marked, Set};
use overterm_terraform::running::{Process, Running, Selects};
use overterm_terraform_run::Ask;

use super::jobs::calls;
use super::runs::{asked, asks, ready};
use super::support::{Desk, SECRET, Stage, production};
use crate::plan::Shows;
use crate::reading::Overview;
use crate::unlocking::Unlocking;

const INFO: &str = "Error message: operation error S3: PutObject\nLock Info:\n  ID:        ID-OF-IT\n  \
                    Path:      acme/dev.tfstate\n  Operation: OperationTypeApply\n  Who:       \
                    ci@globex-runner-7\n  Version:   1.17.1\n\n";

/// What `terraform state rm` says while the lock `id` holds the state.
fn held(id: &str) -> String {
    format!("\nError: Error acquiring the state lock\n\n{}", INFO.replace("ID-OF-IT", id))
}

/// Somebody's lock `a-1` is in the way of every plan.
pub fn is_locked(desk: &Desk) {
    let diagnostic = serde_json::json!({ "type": "diagnostic", "diagnostic": {
        "severity": "error", "summary": "Error acquiring the state lock",
        "detail": INFO.replace("ID-OF-IT", "a-1"),
    } });
    desk.says("plan.exit", "1");
    desk.says("plan.stdout", &diagnostic.to_string());
    desk.says("state-rm.stderr", &held("a-1"));
    desk.says("state-rm.exit", "1");
}

/// A plan that a lock has stopped.
pub fn stopped(cx: &mut TestAppContext, marked: Marked) -> Option<Stage> {
    let mut stage = ready(cx, marked, is_locked)?;
    stage.click("plan");
    // Of production it is asked about first.
    stage.until("it is asked about, or planned", |it| asks(it).is_some() || has_failed(it));
    if asks(&mut stage).is_some() {
        stage.click("say yes");
        stage.until("it has failed", has_failed);
    }
    Some(stage)
}

pub fn has_failed(stage: &mut Stage) -> bool {
    stage.plans(|it, _, _| matches!(&it.shows, Shows::Plan(run, _) if run.is_over()))
}

/// Why it stays, or that it is gone.
#[track_caller]
fn end(stage: &mut Stage) -> Result<String, String> {
    let how = |it: &mut Stage| {
        it.plans(|it, _, _| match it.unlocks.values().next() {
            Some(Unlocking::Gone(words)) => Some(Ok(words.clone())),
            Some(Unlocking::Not(why)) => Some(Err(why.clone())),
            Some(Unlocking::Goes(_)) | None => None,
        })
    };
    stage.until("it has an end", |it| how(it).is_some());
    how(stage).unwrap()
}

/// So many probes and so many unlocks were run.
fn ran(stage: &Stage) -> (usize, usize) {
    (calls(stage, "state").0, calls(stage, "force-unlock").0)
}

/// On every root: no mark has to say that a lock is nobody's to take away by one press.
#[gpui::test]
fn it_goes_once_the_name_is_typed(cx: &mut TestAppContext) {
    for marked in [Marked::default(), production("envs/dev")] {
        let is_production = !marked.is_nothing();
        let Some(mut stage) = stopped(cx, marked) else { return };
        assert_eq!(ran(&stage), (0, 0), "nothing is looked at by itself");
        stage.click("unlock");
        let question = asked(&mut stage);
        assert_eq!(question.title, "Force the state of envs/dev unlocked?");
        assert_eq!(question.typed.as_deref(), Some("envs/dev"));
        assert_eq!((question.is_grave, question.is_destructive), (is_production, true));
        assert!(question.lines.join("\n").contains("ci@globex-runner-7"));
        assert_eq!(ran(&stage), (1, 0));
        stage.click("say yes");
        stage.cx.simulate_input("envs/de");
        stage.click("say yes");
        assert!(asks(&mut stage).is_some(), "without the name it is none");
        assert_eq!(ran(&stage), (1, 0));
        stage.cx.simulate_input("v");
        stage.click("say yes");
        let gone = end(&mut stage).unwrap();
        assert!(gone.contains("the lock a-1, ci@globex-runner-7’s, is gone"), "{gone}");
        assert_eq!(ran(&stage), (2, 1), "it was looked at once more");
        assert!(calls(&stage, "force-unlock").1.contains("argument a-1\n"));
        assert!(!stage.is_drawn("unlock"));
    }
}

#[gpui::test]
fn a_no_leaves_it_there(cx: &mut TestAppContext) {
    let Some(mut stage) = stopped(cx, Marked::default()) else { return };
    stage.click("unlock");
    asked(&mut stage);
    // One press is one question.
    stage.click("unlock");
    stage.cx.simulate_keystrokes("escape");
    assert!(asks(&mut stage).is_none());
    assert!(stage.plans(|it, _, _| it.unlocks.is_empty()));
    assert_eq!(ran(&stage), (1, 0));
    stage.click("unlock");
    asked(&mut stage);
}

#[gpui::test]
fn another_by_then_stays(cx: &mut TestAppContext) {
    let Some(mut stage) = stopped(cx, Marked::default()) else { return };
    stage.click("unlock");
    asked(&mut stage);
    stage.desk.says("state-rm.stderr", &held("a-2"));
    stage.cx.simulate_input("envs/dev");
    stage.click("say yes");
    let why = end(&mut stage).unwrap_err();
    assert!(why.contains("changed hands") && why.contains("a-2"), "{why}");
    assert_eq!(ran(&stage), (2, 0));
    // And what terraform says otherwise is said without its secrets.
    stage.desk.says("state-rm.stderr", &format!("Error: No credentials\n\n  key = \"{SECRET}\"\n"));
    stage.click("unlock");
    let is_other = |it: &mut Stage| {
        it.plans(|it, _, _| match it.unlocks.values().next() {
            Some(Unlocking::Not(now)) => *now != why,
            _ => false,
        })
    };
    stage.until("it is looked at again", is_other);
    let why = end(&mut stage).unwrap_err();
    assert!(why.contains("No credentials") && !why.contains(SECRET), "{why}");
    assert_eq!(ran(&stage), (3, 0));
}

/// Before the question, and once it was asked.
#[gpui::test]
fn it_stays_while_a_terraform_here_may_have_it(cx: &mut TestAppContext) {
    let Some(mut stage) = stopped(cx, Marked::default()) else { return };
    let apply = Process {
        number: 4242,
        command: of_process(&["terraform".to_owned(), "apply".to_owned()]).unwrap(),
        folder: Some(stage.desk.top.join("envs/dev")),
        selects: Some(Selects::default()),
    };
    let running = Some(Running { own: vec![apply], ..Running::default() });
    let runs = |stage: &Stage, it: &Option<Running>| {
        *stage.desk.running.lock().unwrap() = it.clone();
    };
    for (now, says) in [(&running, "process 4242"), (&None, "can’t be told")] {
        runs(&stage, now);
        stage.click("unlock");
        let why = end(&mut stage).unwrap_err().replace('\'', "’");
        assert!(why.contains(says), "{why}");
        assert!(asks(&mut stage).is_none());
        stage.plans(|it, _, _| it.unlocks.clear());
    }
    assert_eq!(ran(&stage), (0, 0));
    runs(&stage, &Some(Running::default()));
    stage.click("unlock");
    asked(&mut stage);
    runs(&stage, &running);
    stage.cx.simulate_input("envs/dev");
    stage.click("say yes");
    let why = end(&mut stage).unwrap_err();
    assert!(why.contains("process 4242"), "{why}");
    assert_eq!(ran(&stage), (1, 0));
}

#[gpui::test]
fn it_stays_where_the_root_is_only_planned_or_is_another(cx: &mut TestAppContext) {
    let only = Set { is_production: false, is_writable: Some(false) };
    let only = Marked::new([("envs/dev".to_owned(), only)], "", [], []);
    let Some(mut stage) = stopped(cx, only) else { return };
    stage.click("unlock");
    let why = end(&mut stage).unwrap_err();
    assert!(why.contains("only planned"), "{why}");
    let Some(mut stage) = stopped(cx, Marked::default()) else { return };
    stage.click("unlock");
    asked(&mut stage);
    stage.desk.has("envs/dev/.terraform/environment", "eu");
    stage.cx.simulate_input("envs/dev");
    stage.click("say yes");
    let why = end(&mut stage).unwrap_err();
    assert!(why.contains("another backend or workspace"), "{why}");
    assert_eq!(ran(&stage), (1, 0));
}

/// Of an agent's plan, or of another window's: whoever began that has seen what it is about.
#[gpui::test]
fn it_is_offered_only_where_the_plan_was_begun(cx: &mut TestAppContext) {
    let Some(mut stage) = stopped(cx, Marked::default()) else { return };
    assert!(stage.is_drawn("unlock"));
    let shared = stage.cx.update(|_, cx| stage.app.read(cx).shared.clone());
    let overview = Overview::read(&shared, &stage.desk.top).unwrap();
    let root = overview.checkout.root("envs/dev").unwrap();
    let place = overview.place("envs/dev", &root);
    let run = block_on(async {
        let program = shared.program(&overview.folder("envs/dev"), false).await.unwrap();
        let ask = Ask::default();
        shared
            .session
            .plan(&program, &root, place, Mark::default(), &ask, Box::new(|| Ok(None)))
            .await
            .unwrap()
    });
    stage.plans(|it, _, cx| it.show(Shows::Plan(run, None), cx));
    stage.until("it has failed", has_failed);
    assert!(!stage.is_drawn("unlock"));
    stage.plans(|it, window, cx| it.unlock(window, cx));
    assert!(stage.plans(|it, _, _| it.unlocks.is_empty()));
    assert_eq!(ran(&stage), (0, 0));
}
