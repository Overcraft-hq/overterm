//! Each engine's own settings against Swift's answers (`Tests/Answers/docker`,
//! written by `DockerEnginesAnswerTests`): its class, what each write asks
//! there, whether agents may change it, its card's label.

use overterm_answers::{load, text};
use overterm_docker::endpoint::Endpoint;
use overterm_docker::engine::ContainerAction;
use overterm_docker::engines::{EngineGuard, EngineSettings, Gate, Write};
use overterm_docker::runtime::Runtime;
use serde_json::{Value, json};

const WRITES: [(&str, Write); 8] = [
    ("remove", Write::Remove),
    ("down", Write::Down),
    ("prune", Write::Prune),
    ("exec", Write::Exec),
    ("stop", Write::Stop),
    ("restart", Write::Restart),
    ("change", Write::Change),
    ("other", Write::Other),
];

fn runtime(raw: &str) -> Runtime {
    match raw {
        "dockerDesktop" => Runtime::DockerDesktop,
        "orbStack" => Runtime::OrbStack,
        "colima" => Runtime::Colima,
        "rancherDesktop" => Runtime::RancherDesktop,
        "podman" => Runtime::Podman,
        _ => Runtime::Engine,
    }
}

fn said(gate: Gate) -> Value {
    match gate {
        Gate::None => json!("none"),
        Gate::Plain => json!("plain"),
        Gate::Typed(name) => json!({"typed": name}),
        Gate::Refused(why) => json!({"refused": why}),
    }
}

#[test]
fn what_each_engine_asks() {
    load("docker", "engines-guard").check(|input| {
        let host = text(input, "host");
        let context = input["context"].as_str().map(str::to_owned);
        let endpoint = Endpoint { address: Endpoint::address_of(host), context, source: "test".into() };
        let all = EngineSettings::all(Some(&input["entries"]));
        let engine = EngineGuard::new(&endpoint, runtime(text(input, "runtime")), &all);
        let gates: serde_json::Map<String, Value> =
            WRITES.iter().map(|(name, write)| ((*name).to_owned(), said(engine.gate(*write)))).collect();
        json!({
            "class": engine.class.raw(), "writable": engine.writable, "agentWritesSet": engine.agent_writes_set,
            "name": engine.name, "scope": engine.scope, "questionScope": engine.question_scope(),
            "label": engine.label(), "readOnly": engine.read_only_reason(), "gates": gates,
            "agentRefusal": {"on": engine.agent_refusal(true), "off": engine.agent_refusal(false)},
        })
    });
}

#[test]
fn what_a_verb_writes() {
    load("docker", "engines-write-of").check(|input| {
        let action = ContainerAction::from_word(input.as_str().unwrap()).unwrap();
        let write = Write::of(action);
        json!(WRITES.iter().find(|it| it.1 == write).map(|it| it.0))
    });
}
