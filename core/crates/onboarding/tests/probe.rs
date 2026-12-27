//! Where an agent's CLI is and what the setup check finds, as Swift's
//! `AgentFinder` and `SetupProbe.facts` answer them (`Tests/Answers/onboarding`):
//! every path they would look at recorded.

use std::collections::BTreeSet;

use overterm_answers::{load, text};
use overterm_onboarding::Agent;
use overterm_onboarding::probe::{self, Places};
use overterm_onboarding::setup_check::Found;
use serde_json::{Value, json};

const HOME: &str = "/Users/someone";

fn found(found: &Found) -> Value {
    match found {
        Found::Found { path, on_path } => json!({ "path": path, "onPath": on_path }),
        Found::Missing => json!("missing"),
        Found::Unknown => json!("unknown"),
    }
}

fn set(input: &Value, key: &str) -> BTreeSet<String> {
    input[key]
        .as_array()
        .expect("a list")
        .iter()
        .map(|it| it.as_str().expect("a path").to_string())
        .collect()
}

#[test]
fn agent_finder() {
    load("onboarding", "agent-finder").check(|input| {
        let agent = Agent::from_name(text(input, "agent")).expect("an agent");
        let executables = set(input, "executables");
        let mut asked = Vec::new();
        let result =
            probe::find_guarded(agent, input["path"].as_str(), HOME, &mut |candidate: &str| {
                asked.push(candidate.to_string());
                executables.contains(candidate)
            });
        json!({
            "result": found(&result), "asked": asked, "pickerNote": probe::picker_note(&result),
            "notFound": probe::is_not_found(&result),
            "warning": probe::warning(agent, &result).map(|(title, detail)| json!([title, detail])),
        })
    });
    load("onboarding", "known-paths").check(|input| {
        json!(probe::known_paths(
            Agent::from_name(input.as_str().expect("an agent")).expect("an agent"),
            HOME
        ))
    });
    load("onboarding", "is-protected")
        .check(|input| json!(probe::is_protected(input.as_str().expect("a path"), HOME)));
}

#[test]
fn setup_probe() {
    let places = Places {
        home: HOME.into(),
        claude_projects: format!("{HOME}/.claude/projects"),
        codex_sessions: format!("{HOME}/.codex/sessions"),
    };
    load("onboarding", "setup-probe").check(|input| {
        let (exists, executables) = (set(input, "exists"), set(input, "executables"));
        let looked = std::cell::RefCell::new(Vec::new());
        let facts = probe::facts(
            input["path"].as_str(),
            input["gh"].as_str().map(str::to_string),
            &places,
            &mut |path: &str| {
                looked.borrow_mut().push(format!("exists {path}"));
                exists.contains(path)
            },
            &mut |path: &str| {
                looked.borrow_mut().push(format!("executable {path}"));
                executables.contains(path)
            },
            input["geminiVariable"].as_bool().expect("a flag"),
        );
        let agents: serde_json::Map<String, Value> =
            facts.agents.iter().map(|(agent, it)| (agent.name().to_string(), found(it))).collect();
        json!({
            "shellAnswered": facts.shell_answered, "agents": agents,
            "usedBefore": facts.used_before.iter().map(|it| it.name()).collect::<Vec<_>>(),
            "developerTools": facts.developer_tools, "gh": facts.gh, "ghOnPath": facts.gh_on_path,
            "gemini": facts.gemini_system_defaults, "looked": looked.take(),
        })
    });
}
