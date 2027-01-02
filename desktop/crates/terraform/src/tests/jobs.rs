//! An init, a validate and tests, from the press to what is shown of them.

use gpui::TestAppContext;
use overterm_platform::Folder;
use overterm_terraform::marked::{Marked, Set};
use overterm_terraform::opens::Opens;
use overterm_terraform_run::session::How;

use super::runs::{asked, asks, is_marked, planned, ready};
use super::support::{Desk, SECRET, Stage, production};
use crate::jobs::Job;
use crate::plan::Shows;

pub const MOCKED: &str = "mock_provider \"acme\" {}\nrun \"plans\" {\n  command = plan\n}\n";
const REAL: &str = "run \"makes\" {}\n";
pub const TESTED: &str = r#"{"type":"test_abstract","test_abstract":{"tests/net.tftest.hcl":["plans"]}}
{"type":"test_run","test_run":{"path":"tests/net.tftest.hcl","run":"plans","status":"fail"},"@testfile":"tests/net.tftest.hcl","@testrun":"plans"}
{"type":"diagnostic","diagnostic":{"severity":"error","summary":"Test assertion failed","detail":"too small","range":{"filename":"tests/net.tftest.hcl","start":{"line":2,"column":3},"end":{"line":2,"column":9}}},"@testfile":"tests/net.tftest.hcl","@testrun":"plans"}
{"type":"test_summary","test_summary":{"status":"fail","passed":0,"failed":1,"errored":0,"skipped":0}}
"#;

fn press(stage: &mut Stage, job: Job) {
    let roots = stage.roots.clone();
    stage.cx.update(|window, cx| roots.update(cx, |it, cx| it.run(job, window, cx)));
    stage.cx.run_until_parked();
}

/// How often terraform was started as `command`, and with what the last time.
pub fn calls(stage: &Stage, command: &str) -> (usize, String) {
    let calls = (0..).map_while(|at| {
        std::fs::read_to_string(stage.desk.bin.join("calls").join(at.to_string())).ok()
    });
    let first = format!("argument {command}");
    let ours = |it: &String| it.lines().find(|it| it.starts_with("argument")) == Some(&first);
    let calls: Vec<String> = calls.filter(ours).collect();
    (calls.len(), calls.last().cloned().unwrap_or_default())
}

#[track_caller]
fn is_over(stage: &mut Stage) -> How {
    stage.until("it is over", |it| {
        it.plans(|it, _, _| match &it.shows {
            Shows::Init(run, _) => run.is_over(),
            Shows::Test(run, _) => run.is_over(),
            _ => false,
        })
    });
    stage.plans(|it, _, _| match &it.shows {
        Shows::Init(run, _) => run.now().end.unwrap().how,
        Shows::Test(run, _) => run.now().end.unwrap().how,
        _ => unreachable!(),
    })
}

/// The person's own, where terraform looks for it when no variable names one. It holds a
/// token.
fn has_settings(desk: &Desk, places: &str) {
    let (folder, name) = match cfg!(windows) {
        true => (Folder::Settings, "terraform.rc"),
        false => (Folder::Home, ".terraformrc"),
    };
    let token = format!("credentials \"app.terraform.io\" {{ token = \"{SECRET}\" }}\n");
    let file = desk.platform.folders().make(folder).unwrap().join(name);
    std::fs::write(file, format!("{token}provider_installation {{ {places} }}\n")).unwrap();
}

/// The desk's git answers nothing, so nobody can say whose the program is.
#[gpui::test]
fn the_persons_usual_settings_are_looked_at(cx: &mut TestAppContext) {
    let has = |desk: &Desk| {
        desk.has("bin/terraform-provider-acme", "a program");
        has_settings(desk, "direct {}");
    };
    let Some(mut stage) = ready(cx, Marked::default(), has) else { return };
    stage.click("plan");
    planned(&mut stage);
    assert!(asks(&mut stage).is_none(), "they name nothing");

    has_settings(&stage.desk, "dev_overrides { \"acme/acme\" = \"../../bin\" }");
    for button in ["Plan", "Init"] {
        match button {
            "Plan" => stage.click("plan"),
            _ => press(&mut stage, Job::Init),
        }
        let question = asked(&mut stage);
        assert_eq!(question.button, button);
        let said = format!("{question:?}");
        assert!(said.contains("any program") && !said.contains(SECRET), "{said}");
        stage.cx.simulate_keystrokes("escape");
    }
    // One yes, to the init, is for the plan after it, as its question says.
    press(&mut stage, Job::Init);
    assert!(asked(&mut stage).lines.join("\n").contains("Your yes is for your plans too"));
    stage.click("say yes");
    assert_eq!(is_over(&mut stage), How::Passed);
    stage.click("plan");
    planned(&mut stage);
    assert!(asks(&mut stage).is_none());
}

#[gpui::test]
fn an_init_on_its_way_is_known_to_the_session(cx: &mut TestAppContext) {
    let holds = |desk: &Desk| desk.says("init.then", "\n");
    let Some(mut stage) = ready(cx, Marked::default(), holds) else { return };
    let going = |stage: &mut Stage| stage.plans(|it, _, cx| it.session(cx).setting_up());
    assert!(going(&mut stage).is_empty());
    press(&mut stage, Job::Init);
    asked(&mut stage);
    stage.click("say yes");
    stage.until("it goes on", |it| going(it) == ["envs/dev"]);
    stage.desk.says("init.go", "");
    assert_eq!(is_over(&mut stage), How::Passed);
    assert!(going(&mut stage).is_empty());
}

#[gpui::test]
fn an_init_says_first_what_it_gets(cx: &mut TestAppContext) {
    let has = |desk: &Desk| {
        desk.has("envs/dev/dev.tfbackend", &format!("key = \"{SECRET}\"\n"));
        let vpc = "module \"vpc\" {\n  source = \"acme/vpc/acme\"\n}\n";
        desk.has("envs/dev/vpc.tf", vpc);
        desk.says("init.stdout", "{\"@message\":\"Installing acme/acme\",\"type\":\"log\"}\n");
    };
    let Some(mut stage) = ready(cx, Marked::default(), has) else { return };
    stage.roots(|it, cx| it.choose("envs/dev", "dev.tfbackend", cx));
    press(&mut stage, Job::Init);
    let question = asked(&mut stage);
    assert_eq!((question.title.as_ref(), question.button.as_ref()), ("Init envs/dev?", "Init"));
    let said = question.lines.join("\n");
    for part in [
        "settings are from dev.tfbackend",
        "the module acme/vpc/acme — no version",
        "the provider hashicorp/acme",
        "leaves the lock file as it is",
    ] {
        // The lock has acme/acme alone, and the code's is another.
        let there = part != "the provider hashicorp/acme";
        assert_eq!(said.contains(part), there, "{part}: {said}");
    }
    assert!(said.contains("The lock file has no hashicorp/acme") && !said.contains(SECRET));
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(calls(&stage, "init").0, 0, "a no fetches nothing");

    press(&mut stage, Job::Init);
    asked(&mut stage);
    // It is another by the time of the yes, so it is asked again.
    stage.desk.has("envs/dev/dns.tf", "module \"dns\" {\n  source = \"acme/dns/acme\"\n}\n");
    stage.click("say yes");
    stage.until("it asks again", |it| {
        asks(it).is_some_and(|it| it.lines.join("\n").contains("acme/dns/acme"))
    });
    assert_eq!(calls(&stage, "init").0, 0);
    stage.click("say yes");
    assert_eq!(is_over(&mut stage), How::Passed);
    let (count, call) = calls(&stage, "init");
    assert!(count == 1 && call.contains("argument -backend-config=dev.tfbackend\n"), "{call}");
    assert!(call.contains("argument -lockfile=readonly\n"), "{call}");
    // And on from there.
    stage.click("plan");
    planned(&mut stage);
}

#[gpui::test]
fn a_validate_says_what_is_wrong_and_asks_nothing(cx: &mut TestAppContext) {
    const WRONG: &str = r#"{"format_version":"1.0","valid":false,"diagnostics":[{"severity":"error","summary":"Unsupported argument","detail":"","range":{"filename":"main.tf","start":{"line":3,"column":1},"end":{"line":3,"column":4}}}]}"#;
    const EMPTY: &str = r#"{"format_version":"1.0","valid":false,"diagnostics":[{"severity":"error","summary":"Missing required provider","detail":""}]}"#;
    let says = |desk: &Desk| {
        desk.says("validate.stdout", WRONG);
        desk.says("validate.exit", "1");
    };
    let Some(mut stage) = ready(cx, production("envs/dev"), says) else { return };
    let checked = |stage: &mut Stage| {
        stage.until("it is checked", |it| {
            it.plans(|it, _, _| matches!(&it.shows, Shows::Checked(..)))
        });
        stage.plans(|it, _, _| match &it.shows {
            Shows::Checked(validation, _) => validation.diagnostics[0].summary.clone(),
            _ => unreachable!(),
        })
    };
    press(&mut stage, Job::Validate);
    assert_eq!(checked(&mut stage), "Unsupported argument");
    assert!(asks(&mut stage).is_none());
    assert!(!calls(&stage, "validate").1.contains("variable AWS_"));
    stage.desk.says("validate.stdout", EMPTY);
    stage.click("again");
    stage.until("again", |it| it.is_drawn("init…"));
    stage.click("init…");
    assert_eq!(asked(&mut stage).title, "Init envs/dev?");
}

/// One yes to them is for the plan as well.
#[gpui::test]
fn a_validate_asks_for_the_repositorys_providers(cx: &mut TestAppContext) {
    let brings = |desk: &Desk| {
        desk.has("envs/dev/.terraform/providers/x/provider", "one");
        desk.says("validate.stdout", r#"{"format_version":"1.0","valid":true,"diagnostics":[]}"#);
    };
    let Some(mut stage) = ready(cx, Marked::default(), brings) else { return };
    press(&mut stage, Job::Validate);
    let said = asked(&mut stage).lines.join("\n");
    assert!(said.contains("came with the repository") && said.contains("for your plans too"));
    assert_eq!(calls(&stage, "validate").0, 0);
    stage.click("say yes");
    stage.until("it is checked", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Checked(it, _) if it.is_valid))
    });
    stage.click("plan");
    planned(&mut stage);
    assert!(asks(&mut stage).is_none());
}

#[gpui::test]
fn mocked_tests_run_at_once_and_say_what_failed(cx: &mut TestAppContext) {
    let has = |desk: &Desk| {
        desk.has("envs/dev/tests/net.tftest.hcl", MOCKED);
        // The one of the desk has its state elsewhere, which no test reads.
        desk.says("test.stdout", TESTED);
        desk.says("test.exit", "1");
    };
    let Some(mut stage) = ready(cx, production("envs/dev"), has) else { return };
    press(&mut stage, Job::Test(Some("tests/net.tftest.hcl".into())));
    let How::Failed(_) = is_over(&mut stage) else { panic!() };
    assert!(asks(&mut stage).is_none(), "nothing real is made");
    assert!(stage.is_drawn("run plans failed"));
    let wrong = stage.plans(|it, _, _| match &it.shows {
        Shows::Test(run, _) => run.now().report.diagnostics[0].clone(),
        _ => unreachable!(),
    });
    assert_eq!((wrong.run.as_deref(), wrong.diagnostic.start.unwrap().line), (Some("plans"), 2));
    let call = calls(&stage, "test").1;
    assert!(call.contains("argument -filter=tests"), "{call}");
}

/// While a manager says which terraform it is, which may take long.
fn meanwhile(stage: &mut Stage, begins: impl FnOnce(&mut Stage), does: impl FnOnce(&mut Stage)) {
    stage.desk.says("which-terraform.then", "\n");
    stage.desk.says("which-terraform.ready", "");
    let before = calls(stage, "which").0;
    begins(stage);
    stage.until("the manager is asked", |it| calls(it, "which").0 > before);
    does(stage);
    stage.desk.says("which-terraform.go", "");
}

#[gpui::test]
fn what_comes_while_terraform_is_looked_for_is_asked_about(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), Desk::is_chosen) else { return };
    let begins = |stage: &mut Stage| press(stage, Job::Validate);
    meanwhile(&mut stage, begins, |stage| {
        stage.desk.has("envs/dev/.terraform/providers/x/provider", "one");
    });
    let question = asked(&mut stage);
    assert_eq!(question.title, "Start the providers of envs/dev?");
    assert_eq!(calls(&stage, "validate").0, 0);
}

/// Each time, and on production its name is typed.
#[gpui::test]
fn real_tests_are_asked_about_each_time(cx: &mut TestAppContext) {
    let has = |desk: &Desk| {
        desk.has("envs/dev/tests/net.tftest.hcl", REAL);
        desk.says(
            "test.stdout",
            "{\"type\":\"test_summary\",\"test_summary\":{\"status\":\"pass\"}}\n",
        );
    };
    let Some(mut stage) = ready(cx, production("envs/dev"), has) else { return };
    press(&mut stage, Job::Test(None));
    for count in 1..=2 {
        let question = asked(&mut stage);
        assert_eq!(question.typed.as_deref(), Some("envs/dev"));
        assert!(question.is_grave && question.is_destructive);
        assert!(question.lines.join("\n").contains("the provider acme isn't mocked"));
        stage.click("say yes");
        assert_eq!(calls(&stage, "test").0, count - 1, "without the name it is none");
        stage.cx.simulate_input("envs/dev");
        stage.click("say yes");
        assert_eq!(is_over(&mut stage), How::Passed);
        assert_eq!(calls(&stage, "test").0, count);
        stage.click("again");
    }
}

/// After the yes as well.
#[gpui::test]
fn a_root_that_is_marked_while_terraform_is_looked_for_is_judged_again(cx: &mut TestAppContext) {
    let only = Set { is_production: false, is_writable: Some(false) };
    let only = Marked::new([("envs/dev".to_owned(), only)], "", [], []);
    for (marks, is_closed) in [(only, true), (production("envs/dev"), false)] {
        let has = |desk: &Desk| {
            desk.has("envs/dev/tests/net.tftest.hcl", REAL);
            desk.is_chosen();
        };
        let Some(mut stage) = ready(cx, Marked::default(), has) else { return };
        press(&mut stage, Job::Test(None));
        assert_eq!(asked(&mut stage).typed, None);
        let begins = |stage: &mut Stage| stage.click("say yes");
        meanwhile(&mut stage, begins, |stage| is_marked(stage, marks));
        if is_closed {
            stage.until("it is refused", |it| {
                it.plans(|it, _, _| match &it.shows {
                    Shows::Refused(_, why) => why.contains("nothing is written in this root"),
                    _ => false,
                })
            });
        } else {
            assert_eq!(asked(&mut stage).typed.as_deref(), Some("envs/dev"));
        }
        assert_eq!(calls(&stage, "test").0, 0);
    }
}

fn menu(stage: &mut Stage) -> Vec<String> {
    let window = stage.window.clone();
    stage.cx.update(|_, cx| window.read(cx).menu_labels(cx)).unwrap_or_default()
}

/// The backend is asked only when the person wants others than are here.
#[gpui::test]
fn another_workspace_is_chosen(cx: &mut TestAppContext) {
    let has = |desk: &Desk| {
        desk.says("workspace-list.stdout", "* default\n  live\n");
        desk.says("workspace-select-live.then", "\n");
    };
    let Some(mut stage) = ready(cx, Marked::default(), has) else { return };
    stage.click("workspace");
    let there = menu(&mut stage);
    assert!(there.iter().any(|it| it.contains("Ask the Backend")), "{there:?}");
    assert!(!there.iter().any(|it| it.contains("live")), "{there:?}");
    assert_eq!(calls(&stage, "workspace").0, 0);
    // As the menu does.
    let at = gpui::point(gpui::px(100.0), gpui::px(100.0));
    let roots = stage.roots.clone();
    stage.cx.update(|w, cx| roots.update(cx, |it, cx| it.look_for_workspaces(at, w, cx)));
    stage.until("they are there", |it| menu(it).iter().any(|it| it.contains("live")));
    assert!(!menu(&mut stage).iter().any(|it| it.contains("Ask the Backend")));

    stage.roots(|it, cx| it.select("live".into(), cx));
    stage.until("terraform is asked", |it| calls(it, "workspace").0 == 2);
    let call = calls(&stage, "workspace").1;
    assert!(call.contains("argument select\nargument live\n"), "{call}");
    stage.desk.has("envs/dev/.terraform/environment", "live");
    stage.desk.says("workspace-select-live.go", "");
    stage.until("the card says so", |it| {
        it.roots(|it, _| {
            it.card.as_ref().is_some_and(|it| it.card.workspace.as_deref() == Some("live"))
        })
    });
    // And where it isn't gone to, why.
    stage.desk.says("workspace-select-gone.stderr", "Workspace \"gone\" doesn't exist.\n");
    stage.desk.says("workspace-select-gone.exit", "1");
    stage.roots(|it, cx| it.select("gone".into(), cx));
    stage.until("it says why", |it| {
        it.roots(|it, _| it.says.as_ref().is_some_and(|it| it.contains("doesn't exist")))
    });
}

const STATE: &str = r#"{"format_version":"1.0","values":{
    "outputs":{"cluster":{"sensitive":false,"type":"string",
            "value":"arn:aws:eks:eu-west-1:000000000000:cluster/acme-dev"},
        "db_endpoint":{"sensitive":false,"type":"string","value":"shop.acme.test:5432"},
        "hook":{"sensitive":true,"type":"string","value":"https://acme.test/acme-hunter2"},
        "password":{"sensitive":true,"type":"string","value":"acme-hunter2"},
        "url":{"sensitive":false,"type":"string","value":"https://acme.test"}},
    "root_module":{"resources":[{"address":"acme_disk.a","mode":"managed","type":"acme_disk",
        "name":"a","provider_name":"acme","sensitive_values":{"key":true},"tainted":true,
        "values":{"key":"acme-hunter2","note":"is acme-hunter2","size":10}}]}}}"#;

pub fn has_state(desk: &Desk) {
    desk.says("state-list.stdout", "acme_disk.a\nmodule.net.acme_disk.b[0]\n");
    desk.says("show.stdout", STATE);
}

#[track_caller]
fn state(stage: &mut Stage) -> String {
    stage.until("it is read", |it| it.plans(|it, _, _| matches!(it.shows, Shows::State(..))));
    stage.plans(|it, _, _| format!("{:?}", it.state_lines))
}

#[gpui::test]
fn a_state_is_shown_without_its_secrets(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, production("envs/dev"), has_state) else { return };
    press(&mut stage, Job::State);
    let said = state(&mut stage);
    assert!(asks(&mut stage).is_none(), "to read is no change");
    for part in ["https://acme.test", "\"module.net\"", "Root module", "tainted", "is_masked: true"]
    {
        assert!(said.contains(part), "{part}: {said}");
    }
    assert!(!said.contains("size"), "it is closed");
    stage.click("object acme_disk.a");
    let said = state(&mut stage);
    assert!(said.contains("size: 10") && said.contains("note: "), "{said}");
    assert!(!said.contains(SECRET), "{said}");
    let found = stage.plans(|it, _, cx| {
        it.find.update(cx, |it, cx| it.set_text("module.net", cx));
        it.set_lines(cx);
        format!("{:?}", it.state_lines)
    });
    assert!(found.contains("acme_disk.b[0]") && !found.contains("acme_disk.a"), "{found}");

    // An agent may be answered from it, until the state is another.
    let place = stage.plans(|it, _, cx| {
        let session = it.session(cx);
        let Shows::State(read, _) = &it.shows else { unreachable!() };
        assert!(session.state(read.place(), std::time::Duration::from_secs(60)).is_some());
        session.state_was_written(read.place(), None);
        read.place().clone()
    });
    assert_eq!(place.root, "envs/dev");
    stage.until("it says so", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::State(read, _) if read.is_old()))
    });
}

#[gpui::test]
fn an_output_leads_to_what_it_names(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, production("envs/dev"), has_state) else { return };
    press(&mut stage, Job::State);
    let said = state(&mut stage);
    assert_eq!(said.matches("Web(").count(), 1, "of a sensitive one nothing: {said}");
    assert!(!said.contains(SECRET), "{said}");
    stage.click("Open url");
    stage.click("Database db_endpoint");
    stage.click("Kubernetes cluster");
    let led = stage.asked.led.borrow().clone();
    let [Opens::Web(address), Opens::Database(database), Opens::Cluster(cluster)] = &led[..] else {
        panic!("{led:?}")
    };
    assert_eq!(address, "https://acme.test");
    assert_eq!((&*database.host, database.port), ("shop.acme.test", Some(5432)));
    assert_eq!(cluster.name.as_deref(), Some("acme-dev"));
}

/// Its addresses need none of them.
#[gpui::test]
fn a_state_starts_the_repositorys_providers_after_a_yes(cx: &mut TestAppContext) {
    let brings = |desk: &Desk| {
        has_state(desk);
        desk.has("envs/dev/.terraform/providers/x/provider", "one");
    };
    let Some(mut stage) = ready(cx, Marked::default(), brings) else { return };
    press(&mut stage, Job::State);
    let said = state(&mut stage);
    assert!(said.contains("acme_disk.a") && !said.contains("https://"), "{said}");
    assert_eq!((calls(&stage, "state").0, calls(&stage, "show").0), (1, 0));
    stage.click("read values…");
    let question = asked(&mut stage);
    assert!(question.lines.join("\n").contains("came with the repository"));
    stage.click("say yes");
    stage.until("its values are read", |it| {
        it.plans(|it, _, _| format!("{:?}", it.state_lines).contains("https://"))
    });
    assert_eq!(calls(&stage, "show").0, 1);
}

/// It is a plan that only looks, and to accept it writes the state alone.
#[gpui::test]
fn drift_is_checked_and_accepted(cx: &mut TestAppContext) {
    let has = |desk: &Desk| {
        let mut plan: serde_json::Value = serde_json::from_str(&super::support::plan()).unwrap();
        let mut all = plan["resource_changes"].take();
        plan["resource_changes"] = serde_json::json!([]);
        plan["resource_drift"] = serde_json::json!([all[0].take()]);
        desk.says("show.stdout", &plan.to_string());
    };
    let Some(mut stage) = ready(cx, Marked::default(), has) else { return };
    let roots = stage.roots.clone();
    let drift = overterm_terraform_run::Scope::Drift;
    stage.cx.update(|w, cx| roots.update(cx, |it, cx| it.plan(drift, w, cx)));
    planned(&mut stage);
    assert!(calls(&stage, "plan").1.contains("argument -refresh-only\n"));
    assert!(stage.is_drawn("sum 1 object changed outside Terraform."));
    stage.click("apply");
    let question = asked(&mut stage);
    assert_eq!(question.title, "Accept what changed into the state of envs/dev?");
    assert_eq!(question.button, "Accept");
    stage.click("say yes");
    stage.until("it has ended", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Apply(run) if run.is_over()))
    });
}

#[gpui::test]
fn without_drift_there_is_nothing_to_accept(cx: &mut TestAppContext) {
    let has = |desk: &Desk| {
        let mut plan: serde_json::Value = serde_json::from_str(&super::support::plan()).unwrap();
        plan["resource_changes"] = serde_json::json!([]);
        plan["applyable"] = false.into();
        desk.says("show.stdout", &plan.to_string());
        desk.says("plan.exit", "0");
    };
    let Some(mut stage) = ready(cx, Marked::default(), has) else { return };
    let roots = stage.roots.clone();
    let drift = overterm_terraform_run::Scope::Drift;
    stage.cx.update(|w, cx| roots.update(cx, |it, cx| it.plan(drift, w, cx)));
    planned(&mut stage);
    assert!(stage.is_drawn("sum No drift."));
    let why = stage.plans(|it, _, _| it.held_back());
    assert_eq!(why.as_deref(), Some("There is nothing to accept"));
}
