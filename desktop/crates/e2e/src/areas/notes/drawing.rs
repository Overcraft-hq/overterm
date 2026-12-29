//! Swift's `drawing`: a drawing of the vault in the tree and in a tab, and the note an
//! agent may add. Excalidraw's own page is asked by `overterm-notes-view`'s
//! `tests/page.rs`, which has a real one (docs/scenarios/180-notes.md).

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::Duration;

use overterm_platform::Folder;
use serde_json::{Value, json};

use crate::{Node, Run, Scenario, System, View};

const DRAWING: &str = "Sketches/Plan.excalidraw.md";
const DRAWN: &str = "---\nexcalidraw-plugin: parsed\n---\n\n# Excalidraw Data\n\n## Text Elements\n%%\n## Drawing\n```json\n{\"elements\": []}\n```\n%%";
const SECRET: &str = "sk-e2e-secret-123456";
const LONG: Duration = Duration::from_secs(15);

pub fn scenario() -> Scenario {
    Scenario::new("a drawing in the tree and a tab, and a note an agent asks to add", steps)
}

fn steps(run: &mut Run<'_>) {
    let support = run.drive().platform().folders().path(Folder::Support).to_owned();
    let vault = support.join("vault");
    for (name, text) in [(DRAWING, DRAWN), ("Idea.md", "one\n")] {
        let file = vault.join(name);
        std::fs::create_dir_all(file.parent().expect("a folder")).expect("a folder");
        std::fs::write(file, text).expect("a file");
    }
    press(run, "icon.notes");
    let none = rows(&run.view()).is_empty();
    run.check("an isolated run looks for no vault", none, String::new);
    set(run, &vault, None);
    let is_there = soon(run, |it| it.find("note.Sketches").is_some());
    let view = run.view().to_string();
    run.check("an isolated run has a vault of its own", is_there, || view);

    // Its folder is opened, then the drawing.
    press(run, "note.Sketches");
    let id = format!("note.{DRAWING}");
    let is_there = soon(run, |it| it.find(&id).is_some_and(|it| it.is("drawing")));
    let view = run.view().to_string();
    run.check("a drawing shows as one in the tree", is_there, || view);
    press(run, &id);
    let is_open = soon(run, |it| {
        it.all("pane").iter().any(|it| it.is("file") && it.is("front"))
            && it.find(&id).is_some_and(|it| it.is("current"))
    });
    let view = run.view().to_string();
    run.check("it opens in a tab, and the tree says which it is", is_open, || view);
    let text = std::fs::read_to_string(vault.join(DRAWING)).unwrap_or_default();
    run.check("to look at it writes nothing", text == DRAWN, || text);

    // An agent is known by what its pane's shell was given, and this reads it by `env`.
    if System::here() != System::Windows {
        an_agents_note(run, &vault);
    }
}

fn an_agents_note(run: &mut Run<'_>, vault: &Path) {
    let first = run.view().all("tab").first().map(|it| it.id.clone()).unwrap_or_default();
    press(run, &first);
    let home = run.drive().platform().folders().path(Folder::Home).to_owned();
    run.drive().type_text("env >making; mv making made\r");
    let made = home.join("made");
    let is_there = run.eventually(LONG, |_| made.exists());
    let agent = Agent::of(&std::fs::read_to_string(made).unwrap_or_default());
    run.check("a tab to ask from", is_there && agent.is_some(), String::new);
    let Some(agent) = agent else { return };

    let offered = agent.tools();
    let is_off = offered.iter().any(|it| it == "notes_search")
        && !offered.iter().any(|it| it == "notes_add");
    run.check("notes_add is off by default: not offered", is_off, || offered.join(" "));
    let said = answer(run, agent.adds("Off"));
    let is_refused = said.contains("aren't open to agents to add");
    let is_asked = run.view().find("card").is_some();
    run.check("and refused while off", is_refused && !is_asked, || said);

    // Somebody else than the settings page switches it on: the person keeps that.
    set(run, vault, Some(true));
    let is_asked = soon(run, |it| words(it, "question").contains("Security settings"));
    let still = agent.tools();
    let is_held = is_asked && !still.iter().any(|it| it == "notes_add");
    run.check("switched on in the file, it waits for the person", is_held, || still.join(" "));
    choose(run, "question", "Keep");
    let is_on = run.eventually(LONG, |_| agent.tools().iter().any(|it| it == "notes_add"));
    run.check("on, notes_add is offered", is_on, String::new);

    let file = vault.join("Sketches/Summary.md");
    let adding = agent.adds("Summary");
    let is_asked = soon(run, |it| words(it, "card").contains("add a note"));
    let card = words(&run.view(), "card");
    let is_whole = card.contains("“Summary” in Sketches/")
        && card.contains("Done today.")
        && !card.contains(SECRET);
    let what = "an agent's note waits as a card with its title, folder and first lines";
    run.check(what, is_asked && is_whole, || card);
    run.check("nothing is written before it is answered", !file.exists(), String::new);
    choose(run, "card", "Add Note");
    let said = answer(run, adding);
    let text = std::fs::read_to_string(&file).unwrap_or_default();
    let is_added = said.starts_with("Added Sketches/Summary.md") && text.contains("Done today.");
    run.check("Add Note writes it as a new note", is_added, || format!("{said}\n{text}"));
    let is_listed = soon(run, |it| it.find("note.Sketches/Summary.md").is_some());
    let found = answer(run, agent.calls("notes_search", json!({"query": "Done today"})));
    let is_found = found.contains("Sketches/Summary.md");
    let what = "the tree and the vault's index have it";
    run.check(what, is_listed && is_found, || format!("listed: {is_listed}, {found}"));
}

/// The settings as somebody writes them into their file.
fn set(run: &mut Run<'_>, vault: &Path, writes: Option<bool>) {
    let folder = run.drive().platform().folders().path(Folder::Settings).to_owned();
    let mut all = json!({ "notes.vaultPath": vault });
    if let Some(writes) = writes {
        all["notes.agentWrites"] = writes.into();
    }
    std::fs::create_dir_all(&folder).expect("the settings' folder");
    std::fs::write(folder.join("settings.json"), all.to_string()).expect("the settings");
}

fn soon(run: &mut Run<'_>, holds: impl Fn(&View) -> bool) -> bool {
    run.eventually(LONG, |drive| holds(&drive.view()))
}

fn press(run: &mut Run<'_>, id: &str) {
    if let Err(why) = run.drive().press(id) {
        run.check(&format!("{id} can be pressed"), false, || why);
    }
}

fn rows(view: &View) -> Vec<&Node> {
    view.all("row")
}

/// What the window asks (`question`), or an agent over its pane (`card`).
fn words(view: &View, id: &str) -> String {
    view.find(id).map(|it| it.text.clone()).unwrap_or_default()
}

/// Presses the answer that says this.
fn choose(run: &mut Run<'_>, asked: &str, says: &str) {
    let view = run.view();
    let answer = view.find(asked).and_then(|it| it.children.iter().find(|it| it.text == says));
    match answer {
        Some(answer) => press(run, &answer.id),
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

    /// On a thread of its own: it may wait for the person.
    fn calls(&self, tool: &'static str, arguments: Value) -> JoinHandle<String> {
        let agent = self.clone();
        std::thread::spawn(move || {
            let params = json!({"name": tool, "arguments": arguments});
            let said = agent.asks("tools/call", &params).unwrap_or_default();
            said["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
        })
    }

    fn adds(&self, title: &str) -> JoinHandle<String> {
        let body = format!("Done today.\napi_key={SECRET}\nNext: tests.");
        self.calls("notes_add", json!({"title": title, "body": body, "folder": "Sketches"}))
    }
}
