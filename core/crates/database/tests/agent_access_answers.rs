//! `overterm_database::agents` against what Swift answered
//! (`Tests/Answers/database/agent-access`, `DatabaseAgentAccessAnswerTests`).

use overterm_database::agents::{self, Gate};
use overterm_database::connection::AgentAccess;
use serde_json::json;

#[test]
fn what_a_connection_lets_agents_do_is_swifts() {
    overterm_answers::load("database", "agent-access").check(|input| {
        if let Some(production) = input["standard"].as_bool() {
            return json!(agents::standard(production).raw());
        }
        if let Some(name) = input["closed"].as_str() {
            return json!(agents::closed(name));
        }
        let access = AgentAccess::from_raw(input["access"].as_str().unwrap()).unwrap();
        let (what, name) = (input["what"].as_str().unwrap(), input["name"].as_str().unwrap());
        let gate = match agents::gate(access, what, name) {
            Gate::Allowed => json!("allowed"),
            Gate::Asked => json!("asked"),
            Gate::Refused(words) => json!({ "refused": words }),
        };
        json!({ "title": agents::title(access), "said": agents::said(access), "gate": gate })
    });
}
