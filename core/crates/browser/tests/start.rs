//! What was typed, and the status line's words, against what Swift answered
//! (`Tests/Answers/browser`, `BrowserStartAnswerTests`).

use overterm_answers::{load, text};
use overterm_browser::start;
use overterm_browser::status_line::{self, Facts, Mode, Tab};
use serde_json::{Map, Value, json};

#[test]
fn typed_ports_and_addresses() {
    load("browser", "typed-port").check(|input| {
        let ports: Vec<u16> = input["ports"]
            .as_array()
            .unwrap()
            .iter()
            .map(|it| it.as_u64().unwrap() as u16)
            .collect();
        json!(start::server_for_typed(text(input, "typed"), &ports))
    });
    load("browser", "typed-address").check(|input| {
        let typed = input.as_str().unwrap();
        json!({"barePort": start::is_bare_port(typed), "looksLikeAddress": start::looks_like_address(typed)})
    });
}

fn count(input: &Value, field: &str) -> usize {
    input[field].as_u64().unwrap() as usize
}

fn triple(input: &Value) -> (usize, usize, usize) {
    let item = |at: usize| input[at].as_u64().unwrap() as usize;
    (item(0), item(1), item(2))
}

#[test]
fn status_line() {
    load("browser", "status-line").check(|input| {
        if let Some(reach) = input.get("tabs") {
            let tabs = status_line::tabs(reach.as_bool().unwrap());
            return json!(tabs.iter().map(|it| it.name()).collect::<Vec<_>>());
        }
        if let Some(tab) = input.get("tabTitle") {
            return json!(Tab::ALL.into_iter().find(|it| it.name() == tab).unwrap().title());
        }
        if let Some(mode) = input.get("modeLabel") {
            return json!(Mode::ALL.into_iter().find(|it| it.name() == mode).unwrap().label());
        }
        if let Some(numbers) = input.get("console").filter(|it| it.is_array()) {
            let (errors, warnings, logged) = triple(numbers);
            return json!(status_line::console(errors, warnings, logged));
        }
        if let Some(numbers) = input.get("requests").filter(|it| it.is_array()) {
            let (total, failed) = (numbers[0].as_u64().unwrap(), numbers[1].as_u64().unwrap());
            let said = status_line::requests(
                total as usize,
                failed as usize,
                numbers[2].as_bool().unwrap(),
            );
            return json!(said);
        }
        if let Some(numbers) = input.get("actions").filter(|it| it.is_array()) {
            let (actions, refused, failed) = triple(numbers);
            return json!(status_line::actions(actions, refused, failed));
        }
        let facts = Facts {
            errors: count(input, "errors"),
            warnings: count(input, "warnings"),
            logged: count(input, "logged"),
            requests: count(input, "requests"),
            failed: count(input, "failed"),
            network_available: input["networkAvailable"].as_bool().unwrap(),
            actions: count(input, "actions"),
            refused: count(input, "refused"),
            actions_failed: count(input, "actionsFailed"),
            agents_reach: input["agentsReach"].as_bool().unwrap(),
        };
        let mut shows = Map::new();
        for mode in Mode::ALL {
            for open in [false, true] {
                let key = format!("{} {}", mode.name(), if open { "open" } else { "shut" });
                shows.insert(key, json!(status_line::shows(mode, &facts, open)));
            }
        }
        let parts: Vec<Value> = status_line::parts(&facts)
            .iter()
            .map(|it| json!({"tab": it.tab.name(), "text": it.text, "alarming": it.alarming}))
            .collect();
        json!({"parts": parts, "text": status_line::text(&facts), "shows": shows})
    });
}
