//! A plan from the press to its rows, and an apply from the press to its end.

use gpui::TestAppContext;
use overterm_terraform::marked::{Marked, Set};
use overterm_terraform_run::ApplyHow;
use overterm_terraform_run::session::PlanNow;
use overterm_window::Confirmation;

use super::support::{Desk, S3, SECRET, Stage, production, stage};
use crate::jobs::Job;
use crate::lines::Line;
use crate::plan::Shows;

/// `envs/dev` with its card open.
pub fn ready(cx: &mut TestAppContext, marked: Marked, change: impl FnOnce(&Desk)) -> Option<Stage> {
    let desk = Desk::with_terraform()?;
    change(&desk);
    let mut stage = stage(cx, desk, Some(marked));
    stage.open("envs/dev");
    Some(stage)
}

#[track_caller]
pub fn planned(stage: &mut Stage) {
    stage.until("it is planned", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Plan(_, Some(_))))
    });
}

/// What the window asks.
pub fn asks(stage: &mut Stage) -> Option<Confirmation> {
    let window = stage.window.clone();
    stage.cx.update(|_, cx| window.read(cx).confirmation(cx).cloned())
}

#[track_caller]
pub fn asked(stage: &mut Stage) -> Confirmation {
    stage.until("it asks", |it| asks(it).is_some());
    asks(stage).unwrap()
}

/// The person marks something else meanwhile.
pub fn is_marked(stage: &mut Stage, marked: Marked) {
    let (known, app) = (stage.desk.known(Some(marked)), stage.app.clone());
    stage.cx.update(|_, cx| app.update(cx, |it, cx| it.set(known, cx)));
}

fn applies(stage: &mut Stage) -> usize {
    stage.plans(|it, _, cx| it.session(cx).applies().len())
}

#[gpui::test]
fn a_press_plans_and_a_row_opens(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    assert!(asks(&mut stage).is_none(), "nothing is marked, and nothing came with it");
    let addresses = |stage: &mut Stage| {
        stage.plans(|it, _, _| {
            let rows = it.lines.iter().filter_map(|it| match it {
                Line::Row { address, count, .. } => Some((address.clone(), *count)),
                _ => None,
            });
            rows.collect::<Vec<_>>()
        })
    };
    let rows = addresses(&mut stage);
    assert_eq!(rows[0].0, "acme_host.web", "what goes comes first: {rows:?}");
    assert!(rows.iter().any(|it| it.1 == 3), "equal ones are one row: {rows:?}");
    let before = stage.plans(|it, _, _| it.lines.len());
    stage.click("change acme_disk.a");
    let said = stage.plans(|it, _, _| format!("{:?}", it.lines));
    assert!(stage.plans(|it, _, _| it.lines.len()) > before);
    assert!(said.contains("size") && !said.contains(SECRET), "{said}");
    // And as it was read.
    let shown = stage.plans(|it, _, cx| {
        it.filter.update(cx, |it, cx| it.set_text("acme_rule", cx));
        it.set_lines(cx);
        it.lines.len()
    });
    assert!(shown < before);
}

#[gpui::test]
fn an_apply_is_asked_about_and_ends(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    stage.click("apply");
    let question = asked(&mut stage);
    assert_eq!(question.title, "Apply this plan to envs/dev?");
    assert_eq!(applies(&mut stage), 0, "a question starts nothing");
    // Something is made anew: Return is a no to that, as Escape is to all.
    assert!(question.is_destructive);
    for key in ["enter", "escape"] {
        stage.cx.simulate_keystrokes(key);
        assert!(asks(&mut stage).is_none());
        assert_eq!(applies(&mut stage), 0, "{key}");
        stage.click("apply");
        asked(&mut stage);
    }
    stage.cx.simulate_keystrokes("escape");
    stage.click("apply");
    asked(&mut stage);
    stage.click("say yes");
    stage.until("it has ended", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Apply(run) if run.is_over()))
    });
    let how = stage.plans(|it, _, _| match &it.shows {
        Shows::Apply(run) => run.now().end.unwrap().how,
        _ => unreachable!(),
    });
    assert_eq!(how, ApplyHow::Applied);
    stage.click("done");
    assert_eq!(applies(&mut stage), 0, "its end was seen");
}

#[gpui::test]
fn production_is_asked_about_first_and_its_name_is_typed(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, production("envs/dev"), |_| {}) else { return };
    stage.click("plan");
    let question = asked(&mut stage);
    assert_eq!((question.title.as_ref(), question.is_grave), ("Plan envs/dev?", true));
    let scope = question.scope.unwrap();
    assert!(scope.starts_with("PRODUCTION"), "{scope}");
    stage.cx.simulate_keystrokes("escape");
    assert!(stage.plans(|it, _, cx| it.session(cx).all_plans().is_empty()), "a no runs nothing");
    stage.click("plan");
    asked(&mut stage);
    stage.click("say yes");
    planned(&mut stage);

    stage.click("apply");
    assert_eq!(asked(&mut stage).typed.as_deref(), Some("envs/dev"));
    stage.click("say yes");
    assert!(asks(&mut stage).is_some(), "without the name it is none");
    stage.cx.simulate_input("envs/de");
    stage.click("say yes");
    assert_eq!(applies(&mut stage), 0);
    stage.cx.simulate_input("v");
    stage.click("say yes");
    stage.until("it is applied", |it| applies(it) == 1);
}

/// On any root, marked or not: they are programs, and get the person's credentials.
#[gpui::test]
fn providers_that_came_with_the_repository_are_named(cx: &mut TestAppContext) {
    // Its `.git` is no repository, so nobody can say whose these are.
    let brings = |desk: &Desk| desk.has("envs/dev/.terraform/providers/x/provider", "one");
    let Some(mut stage) = ready(cx, Marked::default(), brings) else { return };
    stage.click("plan");
    let question = asked(&mut stage);
    let said = question.lines.join("\n");
    assert!(said.contains("came with the repository") && !question.is_grave, "{said}");
    stage.cx.simulate_keystrokes("escape");
    assert!(stage.plans(|it, _, cx| it.session(cx).all_plans().is_empty()));
    stage.click("plan");
    asked(&mut stage);
    stage.click("say yes");
    planned(&mut stage);
    // One yes is for the same.
    stage.click("plan");
    planned(&mut stage);
    assert!(asks(&mut stage).is_none());
}

/// The line can be long: what came while it waited, nobody has said yes to.
#[gpui::test]
fn what_comes_with_the_repository_while_a_plan_waits_isnt_started(cx: &mut TestAppContext) {
    let twin = |desk: &Desk| desk.has("envs/twin/main.tf", &S3.replace("net", "dev"));
    let Some(mut stage) = ready(cx, Marked::default(), twin) else { return };
    stage.desk.says("plan.then", "");
    stage.click("plan");
    stage.until("it runs", |it| {
        it.plans(|it, _, cx| it.session(cx).all_plans().iter().any(|it| it.stopper().is_some()))
    });
    stage.open("envs/twin");
    stage.click("plan");
    stage.until("it waits", |it| it.plans(|it, _, cx| it.session(cx).all_plans().len() == 2));
    stage.desk.has("envs/twin/.terraform/providers/x/provider", "one");
    stage.desk.says("plan.go", "");
    stage.until("both are over", |it| {
        it.plans(|it, _, cx| it.session(cx).all_plans().iter().all(|it| it.is_over()))
    });
    let both = stage.plans(|it, _, cx| it.session(cx).all_plans());
    let PlanNow::Failed(failure) = both[0].now() else { panic!("{:?}", both[0].now()) };
    assert!(
        failure.why.contains("isn't what was agreed to") && failure.why.ends_with("plan again")
    );
    assert!(matches!(both[1].now(), PlanNow::Planned(_)));
}

#[gpui::test]
fn what_came_with_the_repository_since_the_plan_holds_it_back(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    stage.click("apply");
    asked(&mut stage);
    stage.desk.has("envs/dev/.terraform/providers/x/provider", "one");
    stage.click("say yes");
    stage.until("it is refused", |it| it.plans(|it, _, _| !it.is_applying));
    let said = stage.plans(|it, _, _| it.says.clone().unwrap());
    assert!(said.contains("the repository brings") && said.contains("plan again"), "{said}");
    assert_eq!(applies(&mut stage), 0);
}

#[gpui::test]
fn what_changed_since_the_plan_holds_it_back(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    assert_eq!(stage.plans(|it, _, _| it.held_back()), None);
    stage.desk.has("envs/dev/more.tf", "variable \"more\" {}\n");
    stage.until("it is old", |it| it.plans(|it, _, _| it.old.is_some()));
    // The button says so: it isn't only refused once it is pressed.
    assert!(stage.plans(|it, _, _| it.held_back()).is_some_and(|it| it.contains("plan again")));
    stage.click("apply");
    assert!(asks(&mut stage).is_none());
    assert!(!stage.plans(|it, _, _| it.is_applying));
}

/// All that it goes by is read once more after the yes.
#[gpui::test]
fn what_changed_while_it_was_asked_holds_it_back(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    stage.click("apply");
    asked(&mut stage);
    stage.desk.has("envs/dev/more.tf", "variable \"more\" {}\n");
    stage.click("say yes");
    stage.until("it is refused", |it| it.plans(|it, _, _| !it.is_applying));
    assert_eq!(applies(&mut stage), 0);
    assert!(stage.plans(|it, _, _| it.says.is_some()));
}

/// The yes was to a root that wasn't production: neither its plan nor that yes counts.
#[gpui::test]
fn a_root_that_is_marked_while_it_was_asked_is_planned_again(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    stage.click("apply");
    let first = asked(&mut stage);
    assert_eq!((first.typed, first.is_grave, first.note), (None, false, None));
    is_marked(&mut stage, production("envs/dev"));
    stage.click("say yes");
    stage.until("it is refused", |it| it.plans(|it, _, _| !it.is_applying));
    let said = stage.plans(|it, _, _| it.says.clone().unwrap());
    assert!(said.contains("counts as production") && said.contains("plan it again"), "{said}");
    assert_eq!(applies(&mut stage), 0);
}

/// Another mark is nothing that can be read: that takes nothing from this one.
#[gpui::test]
fn a_closed_root_isnt_written_while_the_marks_arent_read(cx: &mut TestAppContext) {
    let only = Set { is_production: false, is_writable: Some(false) };
    let only = Marked::new([("envs/dev".to_owned(), only)], "prod(?!uct)", [], []);
    let has = |desk: &Desk| desk.has("envs/dev/net.tftest.hcl", "run \"makes\" {}\n");
    let Some(mut stage) = ready(cx, only, has) else { return };
    let app = stage.app.clone();
    stage.cx.update(|_, cx| assert!(app.read(cx).judge().marked().is_none()));
    stage.click("plan");
    asked(&mut stage);
    stage.click("say yes");
    planned(&mut stage);
    stage.plans(|it, window, cx| it.apply(window, cx));
    stage.until("it is refused", |it| it.plans(|it, _, _| it.says.is_some()));
    let said = stage.plans(|it, _, _| it.says.clone().unwrap());
    assert!(said.contains("only planned"), "{said}");

    let (roots, job) = (stage.roots.clone(), Job::Test(None));
    stage.cx.update(|window, cx| roots.update(cx, |it, cx| it.run(job, window, cx)));
    stage.until("it is refused", |it| {
        it.plans(|it, _, _| match &it.shows {
            Shows::Refused(_, why) => why.contains("nothing is written in this root"),
            _ => false,
        })
    });
}

/// By another mark now: the question is another, and wants the name anew.
#[gpui::test]
fn what_is_asked_again_wants_the_name_again(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, production("envs/dev"), |_| {}) else { return };
    stage.click("plan");
    asked(&mut stage);
    stage.click("say yes");
    planned(&mut stage);
    stage.click("apply");
    assert_eq!(asked(&mut stage).note, None);
    is_marked(&mut stage, Marked::new([], "dev", [], []));
    stage.cx.simulate_input("envs/dev");
    stage.cx.simulate_keystrokes("enter");
    stage.until("it asks again", |it| asks(it).is_some_and(|it| it.note.is_some()));
    let again = asks(&mut stage).unwrap();
    assert!(again.note.unwrap().contains("changed since you were asked"));
    assert_eq!((again.typed.as_deref(), again.is_grave), (Some("envs/dev"), true));
    stage.click("say yes");
    assert_eq!(applies(&mut stage), 0, "the first yes isn't one to this");
    stage.cx.simulate_input("envs/dev");
    stage.cx.simulate_keystrokes("enter");
    stage.until("it is applied", |it| applies(it) == 1);
}

/// It is the window's: it stands there whatever goes on in the place.
#[gpui::test]
fn a_question_outlives_its_place(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    stage.click("apply");
    asked(&mut stage);
    stage.plans(|it, w, cx| it.close(w, cx));
    assert!(asks(&mut stage).is_some());
    stage.cx.simulate_keystrokes("escape");
    assert!(!stage.plans(|it, _, _| it.is_applying), "it can be asked again");
    assert_eq!(applies(&mut stage), 0);
}

#[gpui::test]
fn a_plan_that_failed_says_why(cx: &mut TestAppContext) {
    let fails = |desk: &Desk| {
        desk.says("plan.exit", "1");
        desk.says(
            "plan.stdout",
            r#"{"type":"diagnostic","diagnostic":{"severity":"error","summary":"No such bucket","detail":""}}"#,
        );
    };
    let Some(mut stage) = ready(cx, Marked::default(), fails) else { return };
    stage.click("plan");
    stage.until("it has failed", |it| {
        it.plans(|it, _, _| match &it.shows {
            Shows::Plan(run, _) => run.is_over(),
            _ => false,
        })
    });
    assert!(stage.plans(|it, _, _| it.held_back().is_some()));
    assert!(!stage.is_drawn("apply"));
}
