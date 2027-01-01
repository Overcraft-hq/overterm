//! Swift's `agentShowScenario`, its review (MCP-G13, docs/scenarios/163-git-changes.md): an
//! agent's `ui_open_review` is offered as a card over its pane in Overterm's words, nothing
//! opened before the person's Open, and Open brings the review of the pane's own checkout.
//! The agent is a pane's shell, known by the address and key its environment was given.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::thread::JoinHandle;
use std::time::Duration;

use overterm_platform::Folder;
use serde_json::{Value, json};

use crate::areas::overgit::repository::Repository;
use crate::{Drive, Given, Run, Scenario, System, View};

const SOON: Duration = Duration::from_secs(15);

pub fn scenario() -> Scenario {
    Scenario::new("An agent offers a review, and Open brings it", steps)
        .given(given)
        .only(&[System::Mac, System::Linux])
}

/// `main` with a commit, and `fix` off it with one more.
fn given(given: &mut Given) -> Result<(), String> {
    let repository = Repository::new(given, &["Start"])?;
    repository.git(&["checkout", "--quiet", "-b", "fix"])?;
    repository.commit("Fix the total")?;
    given.keep(repository);
    Ok(())
}

fn words(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

fn steps(run: &mut Run<'_>) {
    let home = run.drive().platform().folders().path(Folder::Home).to_owned();
    run.drive().type_text("env >making; mv making made\r");
    let made = home.join("made");
    let is_there = run.eventually(SOON, |_| made.exists());
    let agent = Agent::of(&std::fs::read_to_string(made).unwrap_or_default());
    run.check("a tab to ask from", is_there && agent.is_some(), String::new);
    let Some(agent) = agent else { return };
    let offered = agent.tools();
    let listed = offered.iter().any(|it| it == "ui_open_review");
    run.check("ui_open_review is offered", listed, || offered.join(" "));

    let wrong = answer(run, agent.calls("ui_open_review", json!({"kind": "range", "base": "nowhere"})));
    run.check("a ref that is no commit is refused", wrong.contains("names no commit"), || wrong);

    let said = answer(run, agent.calls("ui_open_review", json!({})));
    run.check("the agent hears it was offered", said.contains("as a card over your pane"), || {
        said.clone()
    });
    let carded = run.eventually(SOON, |drive: &mut dyn Drive| {
        let card = words(&drive.view(), "card");
        card.contains("An agent wants to show you a review") && card.contains("fix")
    });
    let view = run.view();
    run.check("a card over the pane says what, in Overterm's words", carded, || view.to_string());
    let unopened = view.find("page.review").is_none();
    run.check("nothing is opened before the person says so", unopened, || view.to_string());

    let open = view
        .find("card")
        .and_then(|it| it.children.iter().find(|it| it.text == "Open Review"))
        .map(|it| it.id.clone());
    let _ = run.drive().press(&open.unwrap_or_default());
    let opened = run.eventually(SOON, |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("page.review").is_some() && view.find("review.file.Fix-the-total.txt").is_some()
    });
    let view = run.view();
    run.check("Open brings the review of the pane's checkout", opened, || view.to_string());
}

/// What a tool said, the app let run meanwhile.
fn answer(run: &mut Run<'_>, call: JoinHandle<String>) -> String {
    if run.eventually(SOON, |_| call.is_finished()) {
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
        let (host, path) = self.address.strip_prefix("http://")?.split_once('/')?;
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let body = body.to_string();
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

    /// On a thread of its own: it may wait.
    fn calls(&self, tool: &'static str, arguments: Value) -> JoinHandle<String> {
        let agent = self.clone();
        std::thread::spawn(move || {
            let params = json!({"name": tool, "arguments": arguments});
            let said = agent.asks("tools/call", &params).unwrap_or_default();
            said["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
        })
    }
}
