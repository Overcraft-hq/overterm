//! An init, a validate and tests, from the press to what is shown of them.

use gpui::TestAppContext;
use overterm_platform::Folder;
use overterm_terraform::marked::Marked;
use overterm_terraform_run::session::How;

use super::runs::{asked, asks, planned, ready};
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
fn calls(stage: &Stage, command: &str) -> (usize, String) {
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
