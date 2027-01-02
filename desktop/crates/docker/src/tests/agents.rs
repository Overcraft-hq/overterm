//! Docker's tools for agents, against the tests' engine: what each says, that
//! a write is asked first and refused where agents only read, and that the
//! tools are described as Swift's are.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc;
use overterm_bridge::{Reply, Request, Trial};
use overterm_docker::endpoint::Endpoint;
use overterm_docker::model::{DockerModel, Options};
use overterm_net::Net;
use serde_json::{Value, json};

use super::{Fake, fake, shop};
use crate::agents::{AgentWishes, Ask, ForAgents, feature};

struct Bench {
    trial: Trial,
    asked: Arc<Mutex<Vec<String>>>,
    typed: Arc<Mutex<Vec<String>>>,
    /// The name each question wanted typed.
    typed_names: Arc<Mutex<Vec<Option<String>>>>,
    _fake: Fake,
}

fn bench(writes: bool, yes: bool) -> Bench {
    bench_on(writes, yes, None)
}

/// `entry`: the tests' engine's own in `docker.engines`.
fn bench_on(writes: bool, yes: bool, entry: Option<Value>) -> Bench {
    let fake = fake(shop());
    let engines = entry.map_or_else(crate::Wishes::default, |it| on_this(&fake, it));
    let host = fake.engine.host();
    let endpoint =
        Endpoint { address: Endpoint::address_of(&host), context: None, source: "test".into() };
    let mut options = Options::new(Net::new().unwrap(), Arc::new(move || Some(endpoint.clone())));
    options.retries = vec![Duration::from_millis(50)];
    options.poll = Duration::from_secs(60);
    let model = DockerModel::new(options);
    let (asks, mut asked) = mpsc::unbounded::<Ask>();
    let typed = Arc::new(Mutex::new(Vec::new()));
    let (shown, typing) = (model.clone(), typed.clone());
    std::thread::spawn(move || {
        futures::executor::block_on(async {
            while let Some(ask) = asked.next().await {
                match ask {
                    Ask::Wake => shown.show(),
                    Ask::Type(line, answer) => {
                        typing.lock().unwrap().push(line.line);
                        let _ = answer.send(true);
                    }
                    Ask::Files(_, answer) => {
                        let _ = answer.send(None);
                    }
                    Ask::Say(_, answer) => {
                        let _ = answer.send("said by the app".into());
                    }
                }
            }
        });
    });
    let docker = ForAgents::over(Arc::new(Mutex::new(Some(model))), asks, engines);
    let wishes = move || AgentWishes { is_on: true, writes };
    let checkout: crate::Checkout = Arc::new(|_| Some("/work/shop".into()));
    let asked = Arc::new(Mutex::new(Vec::new()));
    let typed_names = Arc::new(Mutex::new(Vec::new()));
    let (questions, names) = (asked.clone(), typed_names.clone());
    let person = move |request: &Request| {
        let question = &request.question;
        names.lock().unwrap().push(question.typed_name.clone());
        questions.lock().unwrap().push(format!("{} | {}", question.title, question.detail));
        if yes { Reply::Yes(String::new()) } else { Reply::No }
    };
    let trial = Trial::new(vec![feature(docker, wishes, checkout)], person).unwrap();
    Bench { trial, asked, typed, typed_names, _fake: fake }
}

impl Bench {
    /// Called until the engine has listed its containers.
    fn call(&self, tool: &str, arguments: Value) -> Result<String, String> {
        let start = Instant::now();
        loop {
            let said = self.trial.call(tool, arguments.clone());
            let early = matches!(&said, Err(why) if why.contains("answering yet") || why.starts_with("No container"));
            if !early || start.elapsed() > Duration::from_secs(10) {
                return said;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

#[test]
fn the_tools_are_described_as_swifts_are() {
    let feature = feature(
        ForAgents::over(Arc::default(), mpsc::unbounded().0, crate::Wishes::default()),
        AgentWishes::default,
        Arc::new(|_| None),
    );
    let swift = overterm_answers::load("bridge", "tools");
    let mut seen = 0;
    for tool in feature.tools() {
        let described = tool.described();
        let name = described["name"].as_str().unwrap();
        let case = swift.cases().iter().find(|it| it.input["tool"] == name).expect(name);
        assert_eq!(described, case.answer, "{name}");
        seen += 1;
    }
    assert_eq!(seen, 12);
}

#[test]
fn an_agent_reads_what_runs_and_whose_it_is() {
    let bench = bench(false, false);
    let listed = bench.call("docker_containers", json!({})).unwrap();
    assert!(listed.contains("- shop-web-1: nginx:1.27"), "{listed}");
    assert!(listed.contains("this checkout's"), "{listed}");
    assert!(listed.contains("- cache: redis:7"), "{listed}");
    let running = bench.call("docker_containers", json!({"all": false})).unwrap();
    assert!(!running.contains("shop-worker-1"), "{running}");
    let projects = bench.call("docker_projects", json!({})).unwrap();
    assert!(projects.starts_with("- shop (2/3 running) in /work/shop"), "{projects}");
    let logs = bench.call("docker_logs", json!({"container": "shop-web-1"})).unwrap();
    assert!(logs.contains("listening on :80"), "{logs}");
    let errors =
        bench.call("docker_logs", json!({"container": "shop-web-1", "level": "error"})).unwrap();
    assert!(!errors.contains("listening"), "{errors}");
    let inspect = bench.call("docker_inspect", json!({"container": "shop-web-1"})).unwrap();
    assert!(inspect.starts_with("shop-web-1: nginx:1.27\nState: "), "{inspect}");
    let stopped = bench.call("docker_stats", json!({"container": "shop-worker-1"})).unwrap();
    assert_eq!(stopped, "shop-worker-1 isn't running.");
    let missing = bench.trial.call("docker_inspect", json!({"container": "nope"})).unwrap_err();
    assert!(missing.starts_with("No container “nope”. There are: "), "{missing}");
    assert!(bench.asked.lock().unwrap().is_empty(), "reading asks nobody");
}

#[test]
fn a_write_is_refused_where_agents_only_read() {
    let bench = bench(false, true);
    let said = bench.call("docker_action", json!({"container": "shop-web-1", "action": "stop"}));
    assert_eq!(
        said.unwrap_err(),
        "Agents only read Docker here. The user can let agents act in Settings ▸ Docker."
    );
    assert!(bench.asked.lock().unwrap().is_empty());
}

#[test]
fn a_write_is_asked_first_and_declined_does_nothing() {
    let bench = bench(true, false);
    let said = bench.call("docker_action", json!({"container": "shop-web-1", "action": "stop"}));
    assert_eq!(said.unwrap_err(), "The user declined.");
    let asked = bench.asked.lock().unwrap().clone();
    assert_eq!(asked, ["An agent wants to stop “shop-web-1” | nginx:1.27 — Up 2 minutes"]);
    assert!(bench._fake.engine.requests().iter().all(|it| !it.path.contains("/stop")));
}

#[test]
fn a_yes_does_it() {
    let bench = bench(true, true);
    let said =
        bench.call("docker_action", json!({"container": "shop-web-1", "action": "stop"})).unwrap();
    assert!(said.starts_with("shop-web-1: stop done — "), "{said}");
    assert!(bench._fake.engine.requests().iter().any(|it| it.path.contains("/containers/w1/stop")));
    let up = bench.call("docker_compose", json!({"project": "shop", "action": "up"})).unwrap();
    assert!(
        up.starts_with("Running in a terminal tab the user sees: docker compose -p shop"),
        "{up}"
    );
    assert_eq!(bench.typed.lock().unwrap().len(), 1);
    let wrong = bench
        .call("docker_compose", json!({"project": "shop", "action": "down", "service": "web"}));
    assert!(wrong.unwrap_err().contains("down takes the whole project"));
}

/// Each engine's own settings for one engine: the tests', by its address.
fn on_this(fake: &Fake, fields: serde_json::Value) -> crate::Wishes {
    let endpoint = Endpoint {
        address: Endpoint::address_of(&fake.engine.host()),
        context: None,
        source: "test".into(),
    };
    let entries = json!({ endpoint.host(): fields });
    crate::Wishes {
        engines: overterm_docker::engines::EngineSettings::all(Some(&entries)),
        ..crate::Wishes::default()
    }
}

#[test]
fn a_production_engine_is_changed_by_agents_only_where_its_entry_says() {
    let refused = bench_on(true, true, Some(json!({"class": "production"})));
    let said = refused.call("docker_action", json!({"container": "shop-web-1", "action": "stop"}));
    let said = said.unwrap_err();
    assert!(said.starts_with("Agents don't change the production engine "), "{said}");
    assert!(refused.asked.lock().unwrap().is_empty());
    let read_only = bench_on(true, true, Some(json!({"writable": false})));
    let said = read_only.call("docker_exec", json!({"container": "shop-web-1", "command": "ls"}));
    assert!(said.unwrap_err().contains("is read-only in Settings ▸ Docker ▸ Engines"));
    // Allowed there: the question says production, and a remove wants the name typed.
    let allowed = bench_on(true, false, Some(json!({"class": "production", "agentWrites": true})));
    let said =
        allowed.call("docker_action", json!({"container": "shop-web-1", "action": "remove"}));
    assert_eq!(said.unwrap_err(), "The user declined.");
    assert_eq!(allowed.asked.lock().unwrap().len(), 1);
    assert_eq!(allowed.typed_names.lock().unwrap().as_slice(), [Some("Docker Engine".to_owned())]);
}

#[test]
fn docker_update_is_checked_asked_and_sent() {
    let reading = bench(false, true);
    let said = reading.call("docker_update", json!({"container": "shop-web-1", "memory": "512m"}));
    assert!(said.unwrap_err().starts_with("Agents only read Docker here."));
    let bench = bench(true, true);
    let wrong =
        bench.call("docker_update", json!({"container": "shop-web-1", "restart": "on-failure:x"}));
    assert!(wrong.is_err(), "a count that isn't one is refused");
    assert!(bench.asked.lock().unwrap().is_empty());
    let said = bench
        .call("docker_update", json!({"container": "shop-web-1", "memory": "512m", "cpus": 1.5}))
        .unwrap();
    assert!(said.starts_with("shop-web-1: "), "{said}");
    assert!(said.contains("Compose puts back what shop's file says"), "{said}");
    let asked = bench.asked.lock().unwrap().clone();
    assert_eq!(asked.len(), 1);
    assert!(
        asked[0].starts_with("An agent wants to change “shop-web-1” | docker update"),
        "{asked:?}"
    );
    let sent = bench._fake.engine.requests();
    assert!(sent.iter().any(|it| it.path.contains("/containers/w1/update")));
    let again = bench
        .call("docker_update", json!({"container": "shop-web-1", "memory": "512m", "cpus": 1.5}))
        .unwrap();
    assert_eq!(again, "shop-web-1 already has those settings.");
}

#[test]
fn what_is_held_in_memory_is_read_never_asked_for() {
    let bench = bench(false, false);
    let models = bench.call("docker_models", json!({})).unwrap();
    assert_eq!(
        models,
        "This engine has no Docker Model Runner. The user can install it (docker model install-runner)."
    );
    let wrong = bench.call("docker_image_updates", json!({"project": "nope"}));
    assert_eq!(wrong.unwrap_err(), "“project” is one of: shop.");
    let updates = bench.call("docker_image_updates", json!({"project": "shop"})).unwrap();
    assert_eq!(updates, "said by the app");
    let missing = bench.call("docker_vulnerabilities", json!({}));
    assert!(missing.unwrap_err().contains("needs “image”"));
    let scan = bench.call("docker_vulnerabilities", json!({"image": "nginx:1.27"})).unwrap();
    assert_eq!(scan, "said by the app");
    assert!(bench._fake.engine.requests().iter().all(|it| !it.path.contains("/models")));
}
