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
    assert_eq!(reads("k8s_get", good()), None);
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

/// Whatever a feature forgot.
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
    let image = says(|_| Ok(Answer::image("aGVsbG8=".into(), "image/png")));
    assert!(image.contains(r#""data":"aGVsbG8=""#), "{image}");
}
