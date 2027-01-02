//! Swift's `agentChecks` (docs/scenarios/169-docker.md): an agent in a pane
//! of the app reaches Docker's tools through the bridge, against the fake
//! engine — the containers with their ports, an inspect with its secret
//! masked; a write asked over its pane first, nothing done when declined,
//! done when allowed; `docker_update`, `docker_exec` and a kill through the
//! engine; `docker_compose` typing its line into a new tab, not run; a call
//! that isn't JSON answered with the protocol's Parse error;
//! with writes switched off, no write offered nor done. An agent is known
//! by what its pane's shell was given, read by `env`: not on Windows.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::Duration;

use overterm_fakes::docker::{FakeContainer, FakeEngine};
use overterm_platform::Folder;
use serde_json::{Value, json};

use super::engine::{engine, sent, shop};
use crate::{Given, Run, Scenario, System, View};

const LONG: Duration = Duration::from_secs(20);

pub fn scenario() -> Scenario {
    Scenario::new(
        "An agent's pane reads Docker and asks before it changes anything there",
        steps,
    )
    .only(&[System::Mac, System::Linux])
    .given(given)
}

fn containers() -> Vec<FakeContainer> {
    let mut all = shop();
    let cache = all.iter_mut().find(|it| it.id == "r1").expect("the cache");
    cache.env = vec!["REDIS_PASSWORD=hunter2".into()];
    all
}

fn given(given: &mut Given) -> Result<(), String> {
    engine(given, containers())
}

fn steps(run: &mut Run<'_>) {
    let Some(engine) = run.fake::<FakeEngine>() else {
        return run.check("its engine is there", false, String::new);
    };
    let home = run.drive().platform().folders().path(Folder::Home).to_owned();
    run.drive().type_text("env >making; mv making made\r");
    let made = home.join("made");
    let is_there = run.eventually(LONG, |_| made.exists());
    let agent = Agent::of(&std::fs::read_to_string(&made).unwrap_or_default());
    run.check("a tab to ask from", is_there && agent.is_some(), String::new);
    let Some(agent) = agent else { return };

    // A call that isn't JSON: the protocol's own error, nothing done.
    let said = agent.raw("{\"jsonrpc\": \"2.0\", \"id\": 1, \"method\": ").unwrap_or_default();
    let parse = said["error"]["code"] == json!(-32700);
    run.check("a call that isn't JSON is answered -32700, Parse error", parse, || said.to_string());

    let offered = agent.tools();
    let tools = ["docker_containers", "docker_inspect", "docker_action", "docker_update", "docker_exec"];
    let all = tools.iter().all(|name| offered.iter().any(|it| it == name));
    run.check("agents are offered Docker's tools", all, || offered.join(" "));

    let listed = answer(run, agent.calls("docker_containers", json!({})));
    let ports = listed.contains("- shop-web-1: nginx:1.27") && listed.contains("8080");
    run.check("docker_containers lists them with their ports", ports, || listed.clone());
    let inspected = answer(run, agent.calls("docker_inspect", json!({"container": "cache"})));
    let masked = inspected.contains("REDIS_PASSWORD") && !inspected.contains("hunter2");
    run.check("docker_inspect masks a secret", masked, || inspected.clone());

    // A write declined.
    let stopping = agent.calls("docker_action", json!({"container": "cache", "action": "stop"}));
    let asked = soon(run, |it| words(it, "card").contains("cache"));
    let card = words(&run.view(), "card");
    let view = run.view();
    run.check("a write is asked over the pane first, naming the container", asked, || {
        view.to_string()
    });
    let unsent = !sent(engine, "POST", "/containers/r1/stop");
    run.check("nothing is done before it is answered", unsent, || card.clone());
    choose(run, false);
    let said = answer(run, stopping);
    let declined = said.contains("declined") && !sent(engine, "POST", "/containers/r1/stop");
    run.check("a write the user declines doesn't happen", declined, || said.clone());

    // One allowed.
    let restarting =
        agent.calls("docker_action", json!({"container": "shop-web-1", "action": "restart"}));
    if soon(run, |it| words(it, "card").contains("shop-web-1")) {
        choose(run, true);
    }
    let said = answer(run, restarting);
    let done = said.starts_with("shop-web-1: restart done")
        && sent(engine, "POST", "/containers/w1/restart");
    run.check("one allowed does, through the engine", done, || said.clone());

    // docker_update, asked first.
    let updating = agent.calls("docker_update", json!({"container": "cache", "memory": "512m"}));
    let asked = soon(run, |it| words(it, "card").contains("cache"));
    let view = run.view();
    run.check("docker_update is asked first", asked, || view.to_string());
    if asked {
        choose(run, true);
    }
    let said = answer(run, updating);
    let updated = sent(engine, "POST", "/containers/r1/update");
    run.check("and changes its limits through the engine", updated, || said.clone());

    // docker_exec, the exit code said.
    let running = agent.calls("docker_exec", json!({"container": "cache", "command": "true"}));
    if soon(run, |it| words(it, "card").contains("cache")) {
        choose(run, true);
    }
    let said = answer(run, running);
    let exec = said.contains("exit") && sent(engine, "POST", "/containers/r1/exec");
    run.check("docker_exec runs in the container and says the exit code", exec, || said.clone());

    // docker_action's kill, asked first, sent to the engine.
    let killing = agent.calls("docker_action", json!({"container": "cache", "action": "kill"}));
    let asked = soon(run, |it| words(it, "card").contains("cache"));
    let unsent = !sent(engine, "POST", "/containers/r1/kill");
    let card = words(&run.view(), "card");
    run.check("an agent's kill is asked first", asked && unsent, || card.clone());
    if asked {
        choose(run, true);
    }
    let said = answer(run, killing);
    let killed = sent(engine, "POST", "/containers/r1/kill");
    run.check("and, allowed, sent through the engine", killed, || said.clone());

    // docker_compose's up: typed into a new tab for the person, not run.
    let tabs = |view: &View| view.all("tab").len();
    let before = tabs(&run.view());
    let first = run.view().all("tab").first().map(|it| it.id.clone());
    let composing = agent.calls("docker_compose", json!({"project": "shop", "action": "up"}));
    let asked = soon(run, |it| words(it, "card").contains("shop"));
    let view = run.view();
    run.check("docker_compose is asked first", asked, || view.to_string());
    if asked {
        choose(run, true);
    }
    let said = answer(run, composing);
    let typed = run.eventually(LONG, |drive| {
        tabs(&drive.view()) > before
            && drive.screen().is_some_and(|it| unwrapped(&it).ends_with("up-d"))
    });
    let screen = run.drive().screen().unwrap_or_default();
    let told = said.contains("in a terminal tab") && said.contains("compose");
    run.check("and types its line into a new tab, not run", typed && told, || {
        format!("{said}\n{screen}")
    });
    // Back to the agent's tab, over whose pane it is asked.
    if let Some(first) = first {
        let _ = run.drive().press(&first);
    }

    // Writes switched off where the person switches things.
    set(run, false);
    let held = soon(run, |it| words(it, "question").contains("Security settings"));
    if held {
        choose_answer(run, "question", "Keep");
    }
    let off = run.eventually(LONG, |_| !agent.tools().iter().any(|it| it == "docker_action"));
    let still = agent.tools();
    run.check("with writes off, no write is offered", off, || still.join(" "));
    let posts = |engine: &FakeEngine| engine.requests().iter().filter(|it| it.method == "POST").count();
    let before = posts(engine);
    let said = answer(run, agent.calls("docker_action", json!({"container": "cache", "action": "stop"})));
    let asked = run.view().find("card").is_some();
    let nothing = !asked && posts(engine) == before;
    run.check("nor done", nothing, || said.clone());
}

/// The screen's text without its spaces and line ends: a long prompt wraps
/// the line typed at it, where a row ends is no space of its own.
fn unwrapped(screen: &str) -> String {
    screen.chars().filter(|it| !it.is_whitespace()).collect()
}

/// The settings as somebody writes them into their file.
fn set(run: &mut Run<'_>, writes: bool) {
    let folder = run.drive().platform().folders().path(Folder::Settings).to_owned();
    let all = json!({ "docker.agentWrites": writes });
    write(&folder, &all.to_string());
}

fn write(folder: &Path, text: &str) {
    let _ = std::fs::create_dir_all(folder);
    let _ = std::fs::write(folder.join("settings.json"), text);
}

fn soon(run: &mut Run<'_>, holds: impl Fn(&View) -> bool) -> bool {
    run.eventually(LONG, |drive| holds(&drive.view()))
}

fn words(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

/// The card's yes or its no.
fn choose(run: &mut Run<'_>, yes: bool) {
    let view = run.view();
    let answers = view.find("card").map(|it| it.children.clone()).unwrap_or_default();
    let no = |text: &str| {
        let text = text.to_lowercase();
        text.starts_with("don") || text.starts_with("deny") || text == "decline" || text == "cancel"
    };
    let picked = answers.iter().find(|it| no(&it.text) != yes);
    match picked {
        Some(answer) => {
            let id = answer.id.clone();
            if let Err(why) = run.drive().press(&id) {
                run.check(&format!("{id} can be pressed"), false, || why);
            }
        }
        None => run.check("the card has its answer", false, || view.to_string()),
    }
}

fn choose_answer(run: &mut Run<'_>, asked: &str, says: &str) {
    let view = run.view();
    let answer = view.find(asked).and_then(|it| it.children.iter().find(|it| it.text == says));
    match answer.map(|it| it.id.clone()) {
        Some(id) => {
            let _ = run.drive().press(&id);
        }
        None => run.check(&format!("{says} is an answer"), false, || view.to_string()),
    }
}

/// What a tool said, the app let run meanwhile.
fn answer(run: &mut Run<'_>, call: JoinHandle<String>) -> String {
    if run.eventually(LONG, |_| call.is_finished()) {
        call.join().unwrap_or_default()
    } else {
        "no answer".into()
    }
}

/// An agent as the bridge knows it: by its pane's address and key.
#[derive(Clone)]
struct Agent {
    address: String,
    key: String,
}

impl Agent {
    fn of(environment: &str) -> Option<Self> {
        let named = |name: &str| {
            let mut lines = environment.lines();
            lines.find_map(|it| it.strip_prefix(name)?.strip_prefix('=')).map(str::to_owned)
        };
        Some(Self { address: named("OVERTERM_MCP_URL")?, key: named("OVERTERM_MCP_TOKEN")? })
    }

    fn asks(&self, method: &str, params: &Value) -> Option<Value> {
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        self.raw(&body.to_string())
    }

    /// `body` posted as it is, JSON or not; the answer read as JSON.
    fn raw(&self, body: &str) -> Option<Value> {
        let (host, path) = self.address.strip_prefix("http://")?.split_once('/')?;
        let mut stream = TcpStream::connect(host).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(60))).ok()?;
        let (key, length) = (&self.key, body.len());
        write!(
            stream,
            "POST /{path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {key}\r\nContent-Length: {length}\r\n\r\n{body}"
        )
        .ok()?;
        let mut back = String::new();
        let _ = stream.read_to_string(&mut back);
        serde_json::from_str(back.split_once("\r\n\r\n")?.1).ok()
    }

    fn tools(&self) -> Vec<String> {
        let said = self.asks("tools/list", &json!({})).unwrap_or_default();
        let tools = said["result"]["tools"].as_array().cloned().unwrap_or_default();
        tools.iter().filter_map(|it| it["name"].as_str().map(str::to_owned)).collect()
    }

    /// Its text — or the error it said —, on a thread of its own.
    fn calls(&self, tool: &'static str, arguments: Value) -> JoinHandle<String> {
        let agent = self.clone();
        std::thread::spawn(move || {
            let params = json!({"name": tool, "arguments": arguments});
            let said = agent.asks("tools/call", &params).unwrap_or_default();
            if let Some(error) = said["error"]["message"].as_str() {
                return error.to_owned();
            }
            let parts = said["result"]["content"].as_array().cloned().unwrap_or_default();
            parts.iter().filter_map(|it| it["text"].as_str()).collect()
        })
    }
}
