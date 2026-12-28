//! Terraform's panel and an agent at the same roots: what one of them does the other knows of,
//! and both are told the same of what is production.

use std::fs;
use std::path::PathBuf;

use overterm_platform::Folder;
use overterm_platform::process::{Processes, warden::Guard};
use overterm_terraform_run::session::PlanNow;
use overterm_terraform_view::ROOTS;

use super::*;

const STAND_IN: &str = "overterm-terraform-stand-in";
const PLAN: &str = r#"{
    "format_version": "1.2", "terraform_version": "1.17.1", "complete": true,
    "resource_changes": [{
        "address": "acme_disk.a", "mode": "managed", "type": "acme_disk", "name": "a",
        "provider_name": "registry.terraform.io/acme/acme",
        "change": {
            "actions": ["update"], "before": { "size": 1 }, "after": { "size": 2 },
            "after_unknown": {}, "before_sensitive": {}, "after_sensitive": {}
        }
    }]
}"#;
const APPLIED: &str = concat!(
    r#"{"type":"apply_start","hook":{"resource":{"addr":"acme_disk.a"},"action":"update"}}"#,
    "\n",
    r#"{"type":"apply_complete","hook":{"resource":{"addr":"acme_disk.a"},"action":"update","elapsed_seconds":2}}"#,
    "\n",
    r#"{"type":"change_summary","changes":{"add":0,"change":1,"remove":0,"operation":"apply"}}"#,
    "\n",
);

/// A checkout, the panel beside a tab with an agent, and what it takes for terraform.
struct Both {
    stage: Stage,
    bin: PathBuf,
}

/// Where a build of the whole workspace puts it: above a test's own folder.
fn stand_in() -> Option<PathBuf> {
    let name = format!("{STAND_IN}{}", std::env::consts::EXE_SUFFIX);
    let test = std::env::current_exe().unwrap();
    let there = test.ancestors().skip(1).take(6).map(|it| it.join(&name)).find(|it| it.is_file());
    if there.is_none() {
        // `cargo test --workspace` builds it; this crate alone doesn't.
        eprintln!("not run: {STAND_IN} isn't built");
    }
    there
}

impl Both {
    /// `envs/dev` and `envs/twin` have one state, and `envs/lab` its own. None where the
    /// stand-in isn't built.
    fn new(marks: Value, cx: &mut TestAppContext) -> Option<Self> {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let stand_in = stand_in()?;
        let mut launch = crate::isolated();
        // It starts the applies as well, in the place of the app.
        launch.processes = Processes::new(Guard::Program(stand_in.clone())).unwrap();
        let folders = launch.platform.folders().clone();
        let home = folders.make(Folder::Home).unwrap().canonicalize().unwrap();
        let (bin, checkout) = (home.join("bin"), home.join("shop"));
        fs::create_dir_all(&bin).unwrap();
        fs::create_dir_all(checkout.join(".git")).unwrap();
        let program = bin.join(format!("terraform{}", std::env::consts::EXE_SUFFIX));
        // Linux starts no program that is open for writing, and a copy may still be, in
        // a child that another test starts.
        if !(cfg!(target_os = "linux") && fs::hard_link(&stand_in, &program).is_ok()) {
            fs::copy(&stand_in, &program).unwrap();
        }
        for (root, key) in [("dev", "one"), ("twin", "one"), ("lab", "lab")] {
            let folder = checkout.join("envs").join(root);
            fs::create_dir_all(&folder).unwrap();
            let text = format!(
                "terraform {{\n  backend \"s3\" {{\n    bucket = \"acme-state\"\n    key = \
                 \"{key}.tfstate\"\n    region = \"eu-west-1\"\n  }}\n}}\n\nresource \
                 \"acme_disk\" \"a\" {{\n  size = 2\n}}\n"
            );
            fs::write(folder.join("main.tf"), text).unwrap();
        }
        let mut settings = marks;
        settings["terraform.path"] = json!(program);
        let own = folders.make(Folder::Settings).unwrap();
        fs::write(own.join("settings.json"), settings.to_string()).unwrap();
        let editing = cx.update(|cx| Editing::isolated_in(launch, cx));
        let stage = Stage::over(Stage::pane_of(editing, Some(&checkout), cx), cx);
        let both = Self { stage, bin };
        for (file, text) in [
            ("plan.out", "PK\u{3}\u{4}the plan"),
            ("plan.exit", "2"),
            ("show.stdout", PLAN),
            ("version.stdout", r#"{"terraform_version":"1.17.1"}"#),
            ("apply.stdout", APPLIED),
        ] {
            both.has(file, text);
        }
        both.stage.window.update(cx, |it, window, cx| it.show_panel(ROOTS.id, window, cx)).unwrap();
        Some(both)
    }

    fn has(&self, file: &str, text: &str) {
        fs::write(self.bin.join(file), text).unwrap();
    }

    fn is_drawn(&self, selector: &'static str, cx: &mut TestAppContext) -> bool {
        let mut inside = VisualTestContext::from_window(self.stage.window.into(), cx);
        inside.update(|window, _| window.refresh());
        inside.run_until_parked();
        inside.debug_bounds(selector).is_some()
    }

    /// Once it is there.
    fn presses(&self, selector: &'static str, cx: &mut TestAppContext) {
        until(cx, selector, |cx| self.is_drawn(selector, cx));
        self.stage.clicks(selector, cx);
    }

    /// Of what the person is asked over the window.
    fn asked(&self, cx: &mut TestAppContext) -> String {
        let scope = |cx: &mut TestAppContext| {
            let asks = |it: &mut Workspace, _: &mut Window, cx: &mut Context<Workspace>| {
                it.confirmation(cx).and_then(|it| it.scope.clone())
            };
            self.stage.window.update(cx, asks).unwrap()
        };
        until(cx, "it is asked about", |cx| scope(cx).is_some());
        scope(cx).unwrap().to_string()
    }

    /// The person plans the root whose card is open.
    fn plans(&self, cx: &mut TestAppContext) {
        self.presses("plan", cx);
    }

    fn says(&self, tool: &str, root: &str, cx: &mut TestAppContext) -> String {
        answer(self.stage.agent.calls(tool, json!({ "root": root })), cx)
    }

    /// An agent plans, and the person lets it.
    fn agent_plans(&self, root: &str, cx: &mut TestAppContext) -> String {
        let call = self.stage.agent.calls("tf_plan", json!({ "root": root }));
        until(cx, "a card or an answer", |cx| call.is_finished() || self.stage.has_card(cx));
        if !call.is_finished() {
            self.stage.clicks("answer-1", cx);
        }
        let said = answer(call, cx);
        assert!(said.starts_with("Planning"), "{said}");
        said
    }

    /// The plans that were begun, as the panel's session has them: how many are made, and how
    /// many wait for another.
    fn stand(&self, cx: &mut TestAppContext) -> (usize, usize) {
        let plans = self.stage.editing.terraforms.read_with(cx, |it, _| it.session().all_plans());
        let count =
            |is_so: fn(&PlanNow) -> bool| plans.iter().filter(|it| is_so(&it.now())).count();
        (
            count(|it| matches!(it, PlanNow::Planned(_))),
            count(|it| matches!(it, PlanNow::Waiting(Some(_)))),
        )
    }

    /// How often terraform was started to plan.
    fn started(&self) -> usize {
        let place = |number: usize| self.bin.join("calls").join(number.to_string());
        let calls = (0..).map_while(|number| fs::read_to_string(place(number)).ok());
        calls.filter(|it| it.contains("argument plan\n")).count()
    }
}

/// Two roots with one state: whoever is second waits, whichever of the two that is.
#[gpui::test]
fn a_state_never_has_two_runs_at_once(cx: &mut TestAppContext) {
    for is_agent_first in [false, true] {
        let Some(both) = Both::new(json!({}), cx) else { return };
        both.has("plan.then", "\n");
        both.presses("root envs/dev", cx);
        if is_agent_first {
            both.agent_plans("envs/twin", cx);
        } else {
            both.plans(cx);
        }
        until(cx, "the first one runs", |_| both.bin.join("plan.ready").exists());
        if is_agent_first {
            both.plans(cx);
        } else {
            both.agent_plans("envs/twin", cx);
        }
        until(cx, "the second one waits", |cx| both.stand(cx).1 == 1);
        assert_eq!(both.started(), 1, "{is_agent_first}");
        if !is_agent_first {
            let said = both.says("tf_plan_summary", "envs/twin", cx);
            assert!(said.contains("waiting for Overterm's own plan of the same state"), "{said}");
        }
        both.has("plan.go", "");
        until(cx, "both are made", |cx| both.stand(cx) == (2, 0));
        assert_eq!(both.started(), 2);
    }
}

#[gpui::test]
fn an_agents_plan_is_old_once_the_person_has_applied(cx: &mut TestAppContext) {
    let Some(both) = Both::new(json!({}), cx) else { return };
    both.agent_plans("envs/twin", cx);
    both.agent_plans("envs/lab", cx);
    until(cx, "they are planned", |cx| both.stand(cx).0 == 2);
    let said = both.says("tf_plan_summary", "envs/twin", cx);
    assert!(said.contains("acme_disk.a") && !said.contains("Stale"), "{said}");

    both.presses("root envs/dev", cx);
    both.plans(cx);
    until(cx, "it is planned", |cx| both.stand(cx).0 == 3);
    both.presses("apply", cx);
    both.presses("say yes", cx);
    both.presses("done", cx);
    let said = both.says("tf_plan_summary", "envs/twin", cx);
    assert!(said.contains("Stale: its state was written since it was begun"), "{said}");
    let said = both.says("tf_plan_summary", "envs/lab", cx);
    assert!(!said.contains("Stale"), "another state: {said}");
}

#[gpui::test]
fn an_agent_reads_what_the_person_has_planned(cx: &mut TestAppContext) {
    let Some(both) = Both::new(json!({}), cx) else { return };
    let said = both.says("tf_plan_summary", "envs/dev", cx);
    assert!(said.contains("hasn't planned envs/dev this session"), "{said}");
    both.presses("root envs/dev", cx);
    both.plans(cx);
    until(cx, "it is planned", |cx| both.stand(cx).0 == 1);
    let said = both.says("tf_plan_summary", "envs/dev", cx);
    assert!(said.contains(": planned.") && said.contains("acme_disk.a"), "{said}");
    assert_eq!(both.started(), 1, "it is the person's own");
}

/// `envs/twin` isn't marked, but its state is `envs/dev`'s.
#[gpui::test]
fn the_card_the_question_and_an_agent_say_one_class(cx: &mut TestAppContext) {
    let marks = json!({ "terraform.roots": { "envs/dev": { "class": "production" } } });
    let Some(both) = Both::new(marks, cx) else { return };
    both.presses("root envs/twin", cx);
    until(cx, "its badge", |cx| both.is_drawn("badge PRODUCTION", cx));
    both.plans(cx);
    assert_eq!(both.asked(cx), "PRODUCTION · envs/twin · default");
    let said = answer(both.stage.agent.calls("tf_roots", json!({})), cx);
    let line = |root: &str| said.lines().find(|it| it.contains(root)).unwrap_or(&said).to_owned();
    for (root, is_so) in [("envs/dev", true), ("envs/twin", true), ("envs/lab", false)] {
        assert_eq!(line(root).contains("PRODUCTION"), is_so, "{said}");
    }
    let said = both.says("tf_plan", "envs/twin", cx);
    assert!(said.contains("envs/twin is production"), "{said}");
    assert_eq!(both.started(), 0);
}

/// An account of eleven digits: he meant something by it, and nobody can say what.
#[gpui::test]
fn a_mark_that_nobody_understands_is_not_read_for_all_three(cx: &mut TestAppContext) {
    let marks = json!({ "terraform.productionAccounts": ["12345678901"] });
    let Some(both) = Both::new(marks, cx) else { return };
    both.presses("root envs/lab", cx);
    let card = "marks May be production: what you have marked as production isn't read";
    until(cx, "its card", |cx| both.is_drawn(card, cx));
    both.plans(cx);
    assert_eq!(both.asked(cx), "MARKS NOT READ · envs/lab · default");
    assert_eq!(both.started(), 0);
    let said = both.says("tf_plan", "envs/lab", cx);
    let why = "doesn't know what the person marked as production";
    assert!(said.contains(why), "{said}");
    // The person may, once he has said yes.
    both.presses("say yes", cx);
    until(cx, "it is planned", |cx| both.stand(cx).0 == 1);
}

/// The apply goes on without the app and is asked about; the plan is only said to be lost.
#[gpui::test]
fn a_quit_says_what_goes_on_and_what_is_lost(cx: &mut TestAppContext) {
    let Some(both) = Both::new(json!({}), cx) else { return };
    let Editing { terraforms, panes, .. } = &both.stage.editing;
    cx.update(|cx| crate::terraform::asks_before_a_close(terraforms, panes, cx));
    let asks = |cx: &mut TestAppContext| {
        until(cx, "a question", |cx| cx.has_pending_prompt());
        cx.pending_prompt().unwrap()
    };
    let quits = |cx: &mut TestAppContext| {
        cx.update(overterm_window::quit);
        let (title, detail) = asks(cx);
        assert_eq!(title, "Quit Overterm?");
        detail
    };
    both.has("apply.then", "\n");
    both.presses("root envs/dev", cx);
    both.plans(cx);
    both.presses("apply", cx);
    both.presses("say yes", cx);
    until(cx, "it applies", |_| both.bin.join("apply.ready").exists());
    assert!(!quits(cx).contains("is lost with Overterm"));
    cx.simulate_prompt_answer("Quit");
    let (title, detail) = asks(cx);
    assert!(title.starts_with("An apply has been running in envs/dev for"), "{title}");
    assert!(detail.starts_with("It goes on without Overterm"), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    until(cx, "the app stays", |cx| !cx.has_pending_prompt());

    both.has("plan.then", "\n");
    both.agent_plans("envs/lab", cx);
    until(cx, "it plans", |_| both.bin.join("plan.ready").exists());
    let detail = quits(cx);
    assert!(detail.contains("A plan of envs/lab is on its way, and is lost"), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    both.has("plan.go", "");
    both.has("apply.go", "");
    until(cx, "all is over", |cx| {
        both.stage.editing.terraforms.read_with(cx, |it, _| {
            it.session().planning().is_empty() && it.session().going().0.is_empty()
        })
    });
}

/// Whoever asked first. An empty `.git` answers nothing: nobody can say whose they are.
#[gpui::test]
fn one_yes_to_a_repositorys_providers_is_for_both(cx: &mut TestAppContext) {
    const ANY: &str = "they may be any program";
    for is_agent_first in [false, true] {
        let Some(both) = Both::new(json!({}), cx) else { return };
        let init = both.bin.parent().unwrap().join("shop/envs/lab/.terraform");
        fs::create_dir_all(&init).unwrap();
        let agents = |cx: &mut TestAppContext| {
            let call = both.stage.agent.calls("tf_plan", json!({ "root": "envs/lab" }));
            until(cx, "its card", |cx| both.stage.has_card(cx));
            let agents = both.stage.editing.agents.clone();
            let asked = agents.read_with(cx, |it, cx| {
                let shown = it.shown.values().next().unwrap();
                shown.card.read(cx).request().question.detail.clone()
            });
            both.stage.clicks("answer-1", cx);
            assert!(answer(call, cx).starts_with("Planning"));
            asked
        };
        both.presses("root envs/lab", cx);
        if is_agent_first {
            let asked = agents(cx);
            assert!(asked.contains(ANY) && asked.contains("for your own plans too"), "{asked}");
            until(cx, "it is planned", |cx| both.stand(cx).0 == 1);
            both.plans(cx);
            until(cx, "it isn't asked", |cx| both.stand(cx).0 == 2);
        } else {
            both.plans(cx);
            assert_eq!(both.asked(cx), "envs/lab · default");
            both.presses("say yes", cx);
            until(cx, "it is planned", |cx| both.stand(cx).0 == 1);
            // Its own question about a first plan stays.
            let asked = agents(cx);
            assert!(!asked.contains(ANY), "{asked}");
        }
    }
}
