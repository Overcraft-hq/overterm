//! Where an agent's browser goes without asking, against what Swift
//! answered (`Tests/Answers/browser`, `BrowserAgentHostsAnswerTests`).

use overterm_answers::{load, text, texts};
use overterm_browser::agent_hosts::{self, Gate, Verdict};
use overterm_browser::url::Url;
use serde_json::{Map, Value, json};

#[test]
fn hosts_and_patterns() {
    load("browser", "agent-hosts").check(|input| {
        match input.as_str() {
            Some("defaults") => return json!(agent_hosts::DEFAULTS),
            Some(_) => return json!(agent_hosts::GUARD_TAIL.as_secs()),
            None => {}
        }
        if let Some(text) = input.get("normalized") {
            return json!(agent_hosts::normalized(text.as_str().unwrap()));
        }
        if let Some(address) = input.get("shown") {
            return json!(agent_hosts::shown(&Url::parse(address.as_str().unwrap()).unwrap()));
        }
        if let Some(host) = input.get("declined") {
            return json!(agent_hosts::declined(host.as_str().unwrap()));
        }
        if let Some(host) = input.get("repeatAfterAllowing") {
            return json!(agent_hosts::repeat_after_allowing(
                host.as_str().unwrap(),
                text(input, "method")
            ));
        }
        let host = text(input, "host");
        if input.get("patterns").is_some() {
            let patterns = texts(input, "patterns");
            let matching: Vec<&String> =
                patterns.iter().filter(|it| agent_hosts::matches(host, it)).collect();
            return json!(matching);
        }
        if input.get("defaults").is_some() {
            return json!(agent_hosts::allows(host, &agent_hosts::DEFAULTS));
        }
        match Url::parse(host) {
            Some(url) => json!(agent_hosts::host_of(&url)),
            None => json!("unreadable"),
        }
    });
}

#[test]
fn question() {
    load("browser", "agent-host-question").check(|input| {
        let url = Url::parse(text(input, "url")).unwrap();
        let question = agent_hosts::question(text(input, "host"), &url, text(input, "doing"));
        json!({"title": question.title, "detail": question.detail, "button": question.button, "cancel": question.cancel})
    });
}

/// A run of calls, each answered at once when it asks.
#[test]
fn gate_runs() {
    load("browser", "agent-host-gate").check(|input| {
        let list = texts(input, "list");
        let mut gate = Gate::new();
        let mut steps = Vec::new();
        for call in input["calls"].as_array().unwrap() {
            let url = Url::parse(call[0].as_str().unwrap()).unwrap();
            let answer = call[1].as_bool().unwrap();
            let before = gate.allows(&url, &list);
            let mut asked = Value::Null;
            let outcome = match gate.check(&url, &list, "open a page") {
                Verdict::Go => "ok".to_owned(),
                Verdict::Refused(message) => message,
                Verdict::Ask { host, question } => {
                    asked = json!(question.title);
                    match gate.answered(&host, Some(answer)) {
                        Some(Verdict::Refused(message)) => message,
                        _ => "ok".to_owned(),
                    }
                }
                Verdict::Wait { .. } => "error".to_owned(),
            };
            steps.push(json!({"allowedBefore": before, "asked": asked, "outcome": outcome, "allowedAfter": gate.allows(&url, &list)}));
        }
        let answers: Map<String, Value> = gate.answers().iter().map(|(host, it)| (host.clone(), json!(it))).collect();
        json!({"steps": steps, "answers": answers})
    });
}

/// A second call while the host's question is open waits for its answer;
/// one nobody answered keeps nothing, and the next call asks again.
#[test]
fn one_question_a_host() {
    let mut gate = Gate::new();
    let url = Url::parse("https://admin.example.test/").unwrap();
    let list = agent_hosts::DEFAULTS;
    assert!(matches!(gate.check(&url, &list, "open a page"), Verdict::Ask { .. }));
    assert_eq!(
        gate.check(&url, &list, "click"),
        Verdict::Wait { host: "admin.example.test".into() }
    );
    assert_eq!(gate.answered("admin.example.test", None), None);
    assert!(gate.answers().is_empty());
    assert!(matches!(gate.check(&url, &list, "open a page"), Verdict::Ask { .. }));
    assert_eq!(gate.answered("admin.example.test", Some(true)), Some(Verdict::Go));
    assert_eq!(gate.check(&url, &list, "click"), Verdict::Go);
    gate.reset();
    assert!(!gate.allows(&url, &list));
}
