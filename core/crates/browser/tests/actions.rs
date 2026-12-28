//! What the Agent tab says of each call an agent made on a page, against
//! what Swift answered (`Tests/Answers/browser`, `BrowserAgentActionsAnswerTests`).

use overterm_answers::load;
use overterm_browser::actions::{self, AgentActions, Outcome, Target};
use serde_json::{Value, json};

#[test]
fn described() {
    load("browser", "agent-action-describe").check(|input| {
        let arguments = input["arguments"].as_object().unwrap();
        let target = input["target"].as_object().map(|it| Target {
            reference: arguments.get("ref").and_then(Value::as_str).unwrap_or_default().to_owned(),
            name: it["name"].as_str().unwrap().to_owned(),
            secret: it["secret"].as_bool().unwrap(),
        });
        json!(actions::describe(input["tool"].as_str().unwrap(), arguments, target.as_ref()))
    });
}

#[test]
fn lines() {
    let mut rows = AgentActions::default();
    rows.append(
        "browser_click",
        "click e3 “Save”",
        "Claude Code in the tab “api”",
        Outcome::Done,
        0.0,
    );
    let refused = Outcome::Refused("The person didn't allow a.test".into());
    rows.append("browser_navigate", "navigate https://a.test/", "Codex", refused, 0.0);
    rows.append("browser_type", "type", "Codex", Outcome::Failed(String::new()), 0.0);
    for _ in 0..500 {
        rows.append("browser_tabs", "list tabs", "Codex", Outcome::Done, 0.0);
    }
    load("browser", "agent-action-lines").check(|input| {
        if input.get("first").is_some() {
            let lines = rows.lines(|_| "TIME".to_owned());
            return json!(lines[..3]);
        }
        json!([rows.rows().len(), rows.dropped()])
    });
}
