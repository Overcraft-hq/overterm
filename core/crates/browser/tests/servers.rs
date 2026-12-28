//! A tab's servers named, and an agent driving a page, against what Swift
//! answered (`Tests/Answers/browser`, `BrowserServersAnswerTests`).

use overterm_answers::{load, text};
use overterm_browser::driving::{self, Position, State};
use overterm_browser::servers::{self, Listener};
use serde_json::{Value, json};

#[test]
fn agent_listeners() {
    load("browser", "agent-listener").check(|input| {
        let name = input.as_str().unwrap();
        json!({"agent": servers::is_agent_listener(name), "version": servers::looks_like_version(name)})
    });
}

#[test]
fn servers_named() {
    load("browser", "server-named").check(|input| {
        let named = servers::name(Listener {
            process: text(input, "process"),
            endpoint: text(input, "endpoint"),
            port: input["port"].as_u64().unwrap() as u16,
            container: input["container"].as_str(),
            is_forward: input["forward"].as_bool().unwrap(),
        });
        json!({"name": named.name, "place": named.place, "via": named.via})
    });
}

#[test]
fn driving() {
    load("browser", "driving").check(|input| {
        if let Value::String(name) = input {
            return match name.as_str() {
                "takenOverRefusal" => json!(driving::TAKEN_OVER_REFUSAL),
                "stoppedByPerson" => json!(driving::STOPPED_BY_PERSON),
                "takenOverInFlight" => json!(driving::TAKEN_OVER_IN_FLIGHT),
                _ => json!(driving::LINGER.as_secs()),
            };
        }
        if let Some(tool) = input.get("allowsWhileTakenOver") {
            return json!(driving::allows_while_taken_over(tool.as_str().unwrap()));
        }
        if let Some(numbers) = input.get("summary") {
            let item = |at: usize| numbers[at].as_u64().unwrap() as usize;
            return json!(driving::summary(item(0), item(1), item(2)));
        }
        if let Some(position) = input.get("position") {
            return json!(
                Position::ALL.into_iter().find(|it| it.name() == position).unwrap().label()
            );
        }
        let taken_over = input["takenOver"].as_bool().unwrap();
        let state = input["state"].as_object().map(|it| State {
            asker: it["asker"].as_str().unwrap().to_owned(),
            last_action: it["lastAction"].as_str().map(str::to_owned),
            running: it["running"].as_bool().unwrap(),
        });
        json!({
            "words": state.as_ref().map(|it| driving::words(it, taken_over)),
            "shows": driving::shows(state.as_ref(), taken_over),
        })
    });
}
