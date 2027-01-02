//! What a feature can give, and what is refused of it.

use super::*;
use crate::RegistryError;
use crate::feature::Registry;

fn answers(_: &crate::Call) -> Result<Answer, ToolError> {
    Ok(Answer::text(""))
}

fn refused(tools: Vec<Tool>) -> Option<&'static str> {
    let feature = tools
        .into_iter()
        .fold(Feature::new("Test", || true, ""), |feature, tool| feature.tool(tool));
    Registry::new(vec![feature]).err().map(|RegistryError { why, .. }| why)
}

#[test]
fn a_tool_that_changes_something_and_asks_nobody_is_no_tool() {
    let shows = |name| refused(vec![Tool::shows(name, "", schema(&[], &[]), answers)]);
    assert_eq!(shows("docker_remove"), Some("it changes something and asks nobody"));
    for name in crate::UNASKED {
        assert_eq!(shows(name), None, "{name}");
    }
}

#[test]
fn a_tool_is_named_and_described() {
    let reads = |name, schema| refused(vec![Tool::reads(name, "", schema, answers)]);
    let good = || schema(&["a"], &["a"]);
    assert_eq!(reads("docker_get", good()), None);
    let long: &'static str = "x".repeat(65).leak();
    for name in ["", "Docker", "docker ps", "docker-ps", "döcker", long] {
        assert!(reads(name, good()).is_some(), "{name}");
    }
    assert!(reads("a", json!({})).is_some());
    assert!(reads("a", json!({"type": "object"})).is_some());
    assert!(reads("a", json!("object")).is_some());
    assert!(reads("a", schema(&["a"], &["b"])).is_some());
    let twice = ["a", "a"].map(|name| Tool::reads(name, "", good(), answers)).into();
    assert_eq!(refused(twice), Some("another tool has its name"));
}

#[test]
fn a_feature_that_is_off_or_withheld_is_not_spoken_of() {
    let desk = Desk::new();
    let says = |agent: &Agent| {
        let said = agent.ask(1, "initialize", json!({})).json();
        said["result"]["instructions"].as_str().unwrap().to_owned()
    };
    let on = says(&desk.one);
    assert!(on.contains("for this pane: Echo, Browser."), "{on}");
    assert!(on.contains("Echo's tools say things."), "{on}");
    desk.echo.is_off.store(true, Ordering::SeqCst);
    let off = says(&desk.one);
    assert!(!off.contains("Echo"), "{off}");
    assert_eq!(desk.one.tools(), ["browser_click"]);
    assert_eq!(desk.one.text("echo_say", json!({"text": "x"})), "Echo is off.");
    assert_eq!(desk.one.text("no_such_tool", json!({})), "Unknown tool: no_such_tool");

    let tool = Tool::reads("a_tool", "", schema(&[], &[]), answers);
    let feature = Feature::new("Mine", || true, "Not for this pane.")
        .withheld_from(|pane| pane == "trial")
        .explains(|name| (name == "a_guess").then(|| "There is none.".into()))
        .tool(tool);
    let trial = crate::Trial::new(vec![feature], |_| Reply::No).unwrap();
    assert_eq!(trial.call("a_tool", json!({})), Err("Not for this pane.".into()));
    assert_eq!(trial.call("a_guess", json!({})), Err("There is none.".into()));
}

/// Nobody looks for a switch where there is none to turn.
#[test]
fn a_pane_that_something_is_withheld_from_reads_why() {
    let is_on = Arc::new(AtomicBool::new(true));
    let on = is_on.clone();
    let feature = Feature::new("Mine", move || on.load(Ordering::SeqCst), "It is off.")
        .withheld_from(|pane| pane == "trial")
        .withheld_because("Not for you.")
        .tool(Tool::reads("a_tool", "", schema(&[], &[]), answers));
    let trial = crate::Trial::new(vec![feature], |_| Reply::No).unwrap();
    assert_eq!(trial.call("a_tool", json!({})), Err("Not for you.".into()));
    is_on.store(false, Ordering::SeqCst);
    assert_eq!(trial.call("a_tool", json!({})), Err("It is off.".into()));
}

/// What is true of one pane's agent only that one is told, for as long as it is so.
#[test]
fn an_agent_is_told_what_is_so_of_it() {
    let desk = Desk::new();
    let says = |agent: &Agent| {
        let said = agent.ask(1, "initialize", json!({})).json();
        said["result"]["instructions"].as_str().unwrap().to_owned()
    };
    let before = says(&desk.one);
    crate::lock(&desk.window.told).insert("one".into(), "Nothing holds you.".into());
    let told = says(&desk.one);
    assert!(told.starts_with(&before) && told.ends_with("Nothing holds you."), "{told}");
    assert!(!says(&desk.two).contains("Nothing holds you."));
    crate::lock(&desk.window.told).clear();
    assert_eq!(says(&desk.one), before);
}

/// Whatever a feature forgot.
/// Whether the app reads what the person marked as production is asked at every call:
/// one that can't read the settings any more takes the tools away again.
#[test]
fn a_feature_that_goes_by_the_persons_marks_is_off_until_the_app_reads_them() {
    let is_read = Arc::new(AtomicBool::new(false));
    let is_on = Arc::new(AtomicBool::new(true));
    let feature = |name| {
        let (is_read, is_on) = (is_read.clone(), is_on.clone());
        Feature::new("Terraform", move || is_on.load(Ordering::SeqCst), "Terraform is off.")
            .guarded_by("terraform.roots", move || is_read.load(Ordering::SeqCst))
            .tool(Tool::reads(name, "", schema(&[], &[]), |_| Ok(Answer::text("planned"))))
    };
    let trial = crate::Trial::new(vec![feature("tf_plan")], |_| Reply::No).unwrap();
    let call = || trial.call("tf_plan", json!({})).map(|it| format!("{it:?}"));
    let why = call().unwrap_err();
    assert!(why.contains("doesn't know what the person marked as production"), "{why}");
    assert!(why.contains("terraform.roots"), "{why}");
    is_read.store(true, Ordering::SeqCst);
    assert!(call().unwrap().contains("planned"));
    is_on.store(false, Ordering::SeqCst);
    assert_eq!(call(), Err("Terraform is off.".into()));

    // Off, it is no reason to listen at all, nor is it in a list.
    is_on.store(true, Ordering::SeqCst);
    is_read.store(false, Ordering::SeqCst);
    let registry = Registry::new(vec![feature("tf_plan")]).unwrap();
    let whom = crate::feature::Whom { pane: "one", in_container: false };
    assert!(!registry.is_any_on() && registry.list(whom).is_empty());
    assert_eq!(registry.instructions(whom), "");
}

/// Forgotten, the guard would be missed by nobody until it was too late.
#[test]
fn what_reaches_production_and_names_no_guard_is_no_feature() {
    let feature = |name| {
        Feature::new("Test", || true, "").tool(Tool::reads(name, "", schema(&[], &[]), answers))
    };
    let why = |feature| Registry::new(vec![feature]).err().map(|it| it.why);
    let bare = Some("it doesn't say that it goes by the person's marks");
    assert_eq!(why(feature("tf_plan")), bare);
    assert_eq!(why(feature("k8s_get")), bare);
    // Another's guard is none.
    assert_eq!(why(feature("k8s_get").guarded_by("terraform.roots", || true)), bare);
    assert_eq!(why(feature("k8s_get").guarded_by("kubernetes.contexts", || true)), None);
    assert_eq!(why(feature("docker_logs")), None);
}

#[test]
fn no_secret_leaves_by_an_answer() {
    let secret = "ghp_0123456789abcdefghijklmnopqrstuvwxyz";
    type Says = fn(&str) -> Result<Answer, ToolError>;
    let says = |answer: Says| {
        let tool = Tool::reads("a_tool", "", schema(&["text"], &[]), move |call| {
            answer(call.text("text").unwrap_or_default())
        });
        let feature = Feature::new("Test", || true, "").tool(tool);
        let trial = crate::Trial::new(vec![feature], |_| Reply::No).unwrap();
        trial.answer("a_tool", json!({"text": secret})).to_string()
    };
    let all: [Says; 4] = [
        |it| Ok(Answer::text(format!("{it} https://me:made-up-pw@h.example/")).and_text(it)),
        |it| Ok(Answer::error(format!("no: {it}"))),
        |it| Err(ToolError::refused(format!("no: {it}"))),
        |it| Err(ToolError::arguments(format!("what is {it}?"))),
    ];
    for answer in all {
        let said = says(answer);
        assert!(!said.contains(secret) && !said.contains("made-up-pw"), "{said}");
        assert!(said.contains(overterm_masking::MASK), "{said}");
    }
    let address = |given: &str, expected: &str| assert_eq!(crate::mask(given), expected);
    let mask = overterm_masking::MASK;
    address("postgres://app@db.example/shop", "postgres://app@db.example/shop");
    address("ssh://git@h.example/x and a@b.example", "ssh://git@h.example/x and a@b.example");
    address("redis://:made-up@h.example", &format!("redis://:{mask}@h.example"));
    address("https://me:p@ss@h.example/x@y", &format!("https://me:{mask}@h.example/x@y"));
    address("at https://made-up@h.example/", &format!("at https://{mask}@h.example/"));
    address("http://localhost:3000/a@b", "http://localhost:3000/a@b");
    let image = says(|_| Ok(Answer::image("aGVsbG8=".into(), "image/png")));
    assert!(image.contains(r#""data":"aGVsbG8=""#), "{image}");
}
