//! What is done with a plan beside its apply.

use gpui::TestAppContext;
use overterm_terraform::marked::Marked;
use overterm_terraform_run::session::PlanNow;
use overterm_terraform_run::{Patience, Scope};

use super::jobs::calls;
use super::runs::{asked, planned, ready};
use super::support::{SECRET, Stage, production};
use super::unlocking::{has_failed, stopped};
use crate::jobs::Job;
use crate::page::problems;
use crate::plan::Shows;

/// What the menu says, with what can't be done in brackets.
fn menu(stage: &mut Stage) -> Vec<String> {
    let window = stage.window.clone();
    stage.cx.update(|_, cx| window.read(cx).menu_labels(cx)).unwrap_or_default()
}

/// As a person does by the keys.
#[track_caller]
fn choose(stage: &mut Stage, label: &str) {
    let labels = menu(stage);
    let mut there = labels.iter().filter(|it| *it != "-" && !it.starts_with('('));
    let at = there.position(|it| it == label).unwrap_or_else(|| panic!("no {label}: {labels:?}"));
    for _ in 0..=at {
        stage.cx.simulate_keystrokes("down");
    }
    stage.cx.simulate_keystrokes("enter");
    stage.cx.run_until_parked();
}

pub fn copied(stage: &mut Stage) -> String {
    let window = stage.window.clone();
    stage.cx.update(|_, cx| window.read(cx).copied(cx)).unwrap_or_default()
}

fn scope(stage: &mut Stage) -> Scope {
    stage.plans(|it, _, _| match &it.shows {
        Shows::Plan(run, _) => run.scope().clone(),
        _ => panic!("no plan is shown"),
    })
}

#[gpui::test]
fn a_plan_that_a_lock_stopped_waits_for_it(cx: &mut TestAppContext) {
    let Some(mut stage) = stopped(cx, Marked::default()) else { return };
    let said = stage.plans(|it, _, _| match &it.shows {
        Shows::Plan(run, _) => match run.now() {
            PlanNow::Failed(failure) => problems(&failure),
            _ => Vec::new(),
        },
        _ => Vec::new(),
    });
    let words = "Error acquiring the state lock: Error message: operation error S3: PutObject.";
    assert_eq!(said, [(words.to_owned(), true)], "who has it stands below, and once");
    assert!(calls(&stage, "plan").1.contains("argument -lock-timeout=10s\n"));
    let plans = calls(&stage, "plan").0;
    stage.click("wait");
    stage.until("it is planned again", |it| calls(it, "plan").0 > plans && has_failed(it));
    assert!(calls(&stage, "plan").1.contains("argument -lock-timeout=5m\n"));
    let patience = stage.plans(|it, _, _| match &it.shows {
        Shows::Plan(run, _) => run.patience(),
        _ => panic!("no plan is shown"),
    });
    assert_eq!(patience, Patience::Long);
}

#[gpui::test]
fn a_rows_menu_plans_a_part_of_it(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    // Three that are made: there is nothing to replace.
    stage.right_click("change acme_rule.all[\"one\"]");
    let labels = menu(&mut stage);
    assert_eq!(labels[2], "Copy 3 Addresses", "{labels:?}");
    assert!(labels.contains(&"(Open Block)".to_owned()), "it is written nowhere: {labels:?}");
    assert!(labels.contains(&"(Plan Replacing This)".to_owned()), "{labels:?}");
    choose(&mut stage, "Copy 3 Addresses");
    let all = "acme_rule.all[\"one\"]\nacme_rule.all[\"two\"]\nacme_rule.all[\"three\"]";
    assert_eq!(copied(&mut stage), all);

    stage.right_click("change acme_disk.a");
    choose(&mut stage, "Open Block");
    let opened = stage.asked.opened.borrow().clone();
    assert_eq!(opened.len(), 1);
    assert!(opened[0].0.ends_with("envs/dev/main.tf"), "{opened:?}");
    assert_eq!(opened[0].1, 11);

    for (label, is, argument) in [
        ("Plan Only This", Scope::Only(vec!["acme_disk.a".into()]), "-target=acme_disk.a"),
        (
            "Plan Replacing This",
            Scope::Replacing(vec!["acme_disk.a".into()]),
            "-replace=acme_disk.a",
        ),
    ] {
        let plans = calls(&stage, "plan").0;
        stage.right_click("change acme_disk.a");
        choose(&mut stage, label);
        stage.until("it is planned", |it| calls(it, "plan").0 > plans);
        planned(&mut stage);
        assert_eq!(scope(&mut stage), is);
        assert!(calls(&stage, "plan").1.contains(&format!("argument {argument}\n")));
    }
    assert_eq!(calls(&stage, "apply").0, 0);
}

/// Who points at a row meant it in the workspace that it was planned in.
#[gpui::test]
fn no_part_is_planned_of_another_workspace(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    let plans = calls(&stage, "plan").0;
    stage.desk.has("envs/dev/.terraform/environment", "live");
    stage.right_click("change acme_disk.a");
    choose(&mut stage, "Plan Only This");
    stage.until("it is refused", |it| it.plans(|it, _, _| matches!(it.shows, Shows::Refused(..))));
    assert_eq!(calls(&stage, "plan").0, plans);
}

#[gpui::test]
fn the_summary_has_nothing_that_is_secret(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    stage.click("summary");
    let text = copied(&mut stage);
    assert!(text.starts_with("Terraform plan · envs/dev · workspace default"), "{text}");
    assert!(text.contains("\n+3 ~1 -0 ±1   "), "{text}");
    assert!(text.contains("± acme_host.web  replace (delete, then create)"), "{text}");
    assert!(!text.contains("acme_disk.a") && !text.contains(SECRET), "{text}");
}

#[gpui::test]
fn an_agent_is_asked_only_once_it_is_chosen(cx: &mut TestAppContext) {
    let Some(mut stage) = stopped(cx, production("envs/dev")) else { return };
    stage.click("why");
    stage.until("whom is asked", |it| !menu(it).is_empty());
    assert!(stage.asked.told.borrow().is_empty());
    let labels = menu(&mut stage);
    assert_eq!(labels, ["Ask in “claude”", "Ask in “codex”", "-", "Copy the Question"]);
    choose(&mut stage, "Ask in “claude”");
    let told = stage.asked.told.borrow().clone();
    assert_eq!(told.len(), 1);
    for word in [
        "can't take the state's lock",
        "Don't run force-unlock, plan or apply",
        "ci@globex-runner-7",
        "Its ID is a-1, of acme/dev.tfstate.",
        "Root envs/dev, workspace default, backend s3.",
        "marked as production: never apply",
        "Terraform 1.17.1.",
        "registry.terraform.io/acme/acme 1.0.0",
    ] {
        assert!(told[0].contains(word), "{word}: {}", told[0]);
    }
    let says = stage.plans(|it, _, _| it.says.clone());
    assert_eq!(says.as_deref(), Some("It was asked. The answer comes in its tab."));

    // One that asks something itself gets nothing, and that is said.
    stage.click("why");
    stage.until("whom is asked", |it| !menu(it).is_empty());
    choose(&mut stage, "Ask in “codex”");
    let says = stage.plans(|it, _, _| it.says.clone());
    assert!(says.is_some_and(|it| it.contains("Nothing was pressed")));
}

#[gpui::test]
fn what_is_wrong_goes_there_masked(cx: &mut TestAppContext) {
    let wrong = serde_json::json!({
        "format_version": "1.0", "valid": false, "error_count": 1, "warning_count": 0,
        "diagnostics": [{
            "severity": "error", "summary": "Unsupported argument",
            "detail": "password = \"acme-hunter2\" isn't expected here.\u{1b}[31m",
            "range": { "filename": "main.tf", "start": { "line": 12, "column": 3, "byte": 0 },
                "end": { "line": 12, "column": 7, "byte": 4 } },
        }],
    });
    let says = |desk: &super::support::Desk| {
        desk.says("validate.stdout", &wrong.to_string());
        desk.says("validate.exit", "1");
    };
    let Some(mut stage) = ready(cx, Marked::default(), says) else { return };
    let roots = stage.roots.clone();
    stage.cx.update(|w, cx| roots.update(cx, |it, cx| it.run(Job::Validate, w, cx)));
    stage
        .until("it is validated", |it| it.plans(|it, _, _| matches!(it.shows, Shows::Checked(..))));
    stage.click("why");
    stage.until("whom is asked", |it| !menu(it).is_empty());
    choose(&mut stage, "Copy the Question");
    let text = copied(&mut stage);
    assert!(text.starts_with("terraform validate fails in envs/dev."), "{text}");
    assert!(text.contains("Error: Unsupported argument (main.tf:12:3)"), "{text}");
    assert!(!text.contains(SECRET) && !text.contains('\u{1b}'), "{text}");
    assert!(!text.contains("production"), "nothing is marked: {text}");
    assert!(stage.asked.told.borrow().is_empty());
}

/// As before any plan.
#[gpui::test]
fn a_part_is_asked_about_where_the_repository_brings_a_provider(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    let plans = calls(&stage, "plan").0;
    stage.desk.has("envs/dev/.terraform/providers/x/provider", "one");
    stage.right_click("change acme_disk.a");
    choose(&mut stage, "Plan Replacing This");
    assert_eq!(asked(&mut stage).title, "Plan envs/dev?");
    assert_eq!(calls(&stage, "plan").0, plans, "a question starts nothing");
    stage.click("say yes");
    planned(&mut stage);
    assert_eq!(scope(&mut stage), Scope::Replacing(vec!["acme_disk.a".into()]));
}

/// One of the plan's is done, one fails, and a provisioner says what is sensitive in the plan.
pub fn applies_badly(desk: &super::support::Desk) {
    let line = |value: serde_json::Value| format!("{value}\n");
    let hook = |kind: &str, address: &str, action: &str| {
        line(serde_json::json!({ "type": kind, "hook": {
            "resource": { "addr": address }, "action": action, "elapsed_seconds": 1 } }))
    };
    let said = [
        hook("apply_start", "acme_disk.a", "update"),
        hook("apply_complete", "acme_disk.a", "update"),
        hook("apply_start", "acme_host.web", "delete"),
        hook("apply_errored", "acme_host.web", "delete"),
        format!("the disk opens with {SECRET}\n"),
        line(serde_json::json!({ "type": "diagnostic", "diagnostic": { "severity": "error",
            "summary": "deleting the host: it is in use", "detail": format!("key {SECRET}"),
            "address": "acme_host.web" } })),
    ];
    desk.says("apply.stdout", &said.concat());
    desk.says("apply.exit", "1");
}

/// What an agent would be told of an apply that ended so.
fn told_of_an_apply(cx: &mut TestAppContext, change: fn(&super::support::Desk)) -> Option<String> {
    let mut stage = ready(cx, Marked::default(), change)?;
    stage.click("plan");
    super::runs::planned(&mut stage);
    stage.click("apply");
    super::runs::asked(&mut stage);
    stage.click("say yes");
    stage.until("it has ended", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Apply(run) if run.is_over()))
    });
    stage.click("why");
    stage.until("whom is asked", |it| !menu(it).is_empty());
    choose(&mut stage, "Copy the Question");
    let text = copied(&mut stage);
    assert!(!text.contains(SECRET), "{text}");
    Some(text)
}

#[gpui::test]
fn of_an_apply_that_failed_an_agent_only_explains(cx: &mut TestAppContext) {
    let Some(text) = told_of_an_apply(cx, applies_badly) else { return };
    for words in [
        "terraform apply has failed in envs/dev. A part of it may have been applied.",
        "don't apply anything again",
        "Failed: acme_host.web.",
        "Done: acme_disk.a.",
        "deleting the host: it is in use",
        "The last lines it wrote:",
        "the disk opens with",
    ] {
        assert!(text.contains(words), "{words}: {text}");
    }
    assert!(!text.contains("You may edit"), "{text}");
}

#[gpui::test]
fn an_end_that_nobody_knows_is_said_to_be_that(cx: &mut TestAppContext) {
    let crashes = |desk: &super::support::Desk| {
        desk.says("apply.stdout", "");
        desk.says("apply.exit", "7");
    };
    let Some(text) = told_of_an_apply(cx, crashes) else { return };
    assert!(text.starts_with("How a terraform apply in envs/dev ended isn't known"), "{text}");
    assert!(text.contains("Not begun: ") && !text.contains("failed"), "{text}");
}

#[gpui::test]
fn an_apply_that_went_well_has_nobody_to_ask(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    super::runs::planned(&mut stage);
    stage.click("apply");
    super::runs::asked(&mut stage);
    stage.click("say yes");
    stage.until("it has ended", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Apply(run) if run.is_over()))
    });
    assert!(stage.is_drawn("done") && !stage.is_drawn("why"));
}

#[gpui::test]
fn tests_that_failed_go_there_with_their_runs(cx: &mut TestAppContext) {
    let fails = |desk: &super::support::Desk| {
        desk.has("envs/dev/tests/net.tftest.hcl", super::jobs::MOCKED);
        desk.says("test.stdout", super::jobs::TESTED);
        desk.says("test.exit", "1");
    };
    let Some(mut stage) = ready(cx, Marked::default(), fails) else { return };
    let roots = stage.roots.clone();
    stage.cx.update(|w, cx| roots.update(cx, |it, cx| it.run(Job::Test(None), w, cx)));
    stage.until("it is tested", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Test(run, _) if run.is_over()))
    });
    stage.click("why");
    stage.until("whom is asked", |it| !menu(it).is_empty());
    choose(&mut stage, "Copy the Question");
    let text = copied(&mut stage);
    assert!(text.starts_with("terraform test fails in envs/dev."), "{text}");
    assert!(text.contains("Runs that failed: plans in tests/net.tftest.hcl."), "{text}");
    assert!(text.contains("Error: Test assertion failed (tests/net.tftest.hcl:2:3)"), "{text}");
}
