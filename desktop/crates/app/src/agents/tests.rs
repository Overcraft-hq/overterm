//! An agent in a pane of an app without a screen: it finds the bridge by what its
//! shell was started with, and speaks to it over HTTP.

use std::io::{Read as _, Write as _};
use std::net::TcpStream;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use overterm_layout::{Mark, TabId};
use overterm_window::commands::{NewTab, ReopenTab};
use serde_json::{Value, json};

use super::*;
use crate::editing::Editing;
use crate::host::{First, workspace};

mod again;
mod given;
mod isolated;
mod pinned;
mod prompting;
mod starting;
mod together;

/// What the agent of a pane has: its address and its key.
#[derive(Clone)]
struct Agent {
    address: String,
    key: String,
}

impl Agent {
    /// As the pane's own shell has them in its environment.
    fn of(environment: &Path) -> Self {
        let all = std::fs::read_to_string(environment).unwrap();
        let named = |name: &str| {
            let line = all.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('='));
            line.unwrap_or_else(|| panic!("no {name}")).to_owned()
        };
        Self { address: named("OVERTERM_MCP_URL"), key: named("OVERTERM_MCP_TOKEN") }
    }

    /// The status, and what came with it.
    fn asks(&self, method: &str, params: Value) -> (u16, Value) {
        let (host, path) = self.address["http://".len()..].split_once('/').unwrap();
        let body = json!({"jsonrpc": "2.0", "id": 1, "method": method, "params": params});
        let body = body.to_string();
        let mut stream = TcpStream::connect(host).unwrap();
        stream.set_read_timeout(Some(Duration::from_secs(60))).unwrap();
        let head = format!(
            "POST /{path} HTTP/1.1\r\nHost: {host}\r\nAuthorization: Bearer {}\r\nContent-Length: {}\r\n\r\n",
            self.key,
            body.len()
        );
        stream.write_all((head + &body).as_bytes()).unwrap();
        let mut back = String::new();
        let _ = stream.read_to_string(&mut back);
        let Some((head, body)) = back.split_once("\r\n\r\n") else { return (0, Value::Null) };
        let status = head.split(' ').nth(1).unwrap().parse().unwrap();
        (status, serde_json::from_str(body).unwrap_or_default())
    }

    /// What a tool answers, on a thread of its own: it waits for somebody.
    fn calls(&self, tool: &str, arguments: Value) -> JoinHandle<String> {
        let (agent, tool) = (self.clone(), tool.to_owned());
        std::thread::spawn(move || {
            let said = agent.asks("tools/call", json!({"name": tool, "arguments": arguments})).1;
            said["result"]["content"][0]["text"].as_str().unwrap_or_default().to_owned()
        })
    }

    /// What it is given.
    fn tools(&self) -> Vec<String> {
        let (status, said) = self.asks("tools/list", json!({}));
        assert_eq!(status, 200);
        let tools = said["result"]["tools"].as_array().unwrap().iter();
        tools.map(|tool| tool["name"].as_str().unwrap().to_owned()).collect()
    }

    fn asks_the_person(&self) -> JoinHandle<String> {
        self.calls("ask_user", json!({"question": "Which one?", "choices": ["Staging", "Local"]}))
    }
}

/// An app with a window, and in it a tab with an agent.
struct Stage {
    editing: Editing,
    window: WindowHandle<Workspace>,
    tab: TabId,
    agent: Agent,
    _folder: tempfile::TempDir,
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        Self::with(None, None, cx)
    }

    fn with(settings: Option<&str>, directory: Option<&Path>, cx: &mut TestAppContext) -> Self {
        Self::over(Self::pane(settings, directory, cx), cx)
    }

    fn over(
        (editing, window, folder): (Editing, WindowHandle<Workspace>, tempfile::TempDir),
        cx: &mut TestAppContext,
    ) -> Self {
        let tab = window.update(cx, |it, _, _| it.tabs().selected_id().unwrap()).unwrap();
        let agent = Agent::of(&folder.path().join("made"));
        Self { editing, window, tab, agent, _folder: folder }
    }

    /// A pane whose shell has written down, in `made`, what it was given.
    fn pane(
        settings: Option<&str>,
        directory: Option<&Path>,
        cx: &mut TestAppContext,
    ) -> (Editing, WindowHandle<Workspace>, tempfile::TempDir) {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let editing = cx.update(|cx| Editing::isolated_with(settings, cx));
        Self::pane_of(editing, directory, cx)
    }

    fn pane_of(
        mut editing: Editing,
        directory: Option<&Path>,
        cx: &mut TestAppContext,
    ) -> (Editing, WindowHandle<Workspace>, tempfile::TempDir) {
        editing.launch.shell = Some("/bin/sh".into());
        let first = First::Terminal(directory.map(Path::to_owned));
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        window.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        let folder = tempfile::tempdir().unwrap();
        let (making, made) = (folder.path().join("making"), folder.path().join("made"));
        let line = format!("env > {0}; mv {0} {1}", making.display(), made.display());
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.simulate_input(&line);
        inside.simulate_keystrokes("enter");
        until(cx, "the shell says what it was given", |_| made.exists());
        (editing, window, folder)
    }

    /// Somebody else writes the settings, and the person is asked about it.
    fn is_set(&self, settings: &str, cx: &mut TestAppContext) {
        let file = self.editing.settings.read_with(cx, |it, _| it.file().to_owned());
        std::fs::write(file, settings).unwrap();
        self.editing.settings.update(cx, Settings::reload);
        let window = self.window;
        until(cx, "the person is asked", |cx| {
            window.update(cx, |it, _, _| it.question().is_some()).unwrap()
        });
    }

    /// Keeps what was set outside: each held setting that changed is asked on its own.
    fn keeps(&self, cx: &mut TestAppContext) {
        for _ in 0..4 {
            self.window.update(cx, |it, window, cx| it.answer(Some(0), window, cx)).unwrap();
            cx.run_until_parked();
            if self.window.update(cx, |it, _, _| it.question().is_none()).unwrap() {
                return;
            }
        }
    }

    /// Whether one is drawn.
    fn has_card(&self, cx: &mut TestAppContext) -> bool {
        VisualTestContext::from_window(self.window.into(), cx).debug_bounds("answer-0").is_some()
    }

    /// Of the tab in front or not: whether a question waits there.
    fn is_asked(&self, cx: &mut TestAppContext) -> bool {
        self.editing.agents.read_with(cx, |it, _| !it.shown.is_empty())
    }

    fn card_comes(&self, cx: &mut TestAppContext) {
        until(cx, "a card", |cx| self.has_card(cx));
    }

    fn mark(&self, cx: &mut TestAppContext) -> Mark {
        let tab = self.tab;
        self.window.update(cx, |it, _, _| it.tabs().get(tab).unwrap().activity.mark()).unwrap()
    }

    fn clicks(&self, button: &'static str, cx: &mut TestAppContext) {
        cx.executor().advance_clock(overterm_ask::MOMENT);
        cx.run_until_parked();
        let mut inside = VisualTestContext::from_window(self.window.into(), cx);
        let at = inside.debug_bounds(button).unwrap_or_else(|| panic!("no {button}")).center();
        inside.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    }

    fn says(&self, cx: &mut TestAppContext) -> Says {
        let tab = self.tab;
        let terminal = self
            .window
            .update(cx, |it, _, _| it.terminals().find(|(id, _)| *id == tab).unwrap().1.clone());
        self.editing.agents.read_with(cx, |it, _| it.says_of(&terminal.unwrap()))
    }
}

fn until(cx: &mut TestAppContext, what: &str, mut is_so: impl FnMut(&mut TestAppContext) -> bool) {
    let begun = Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed() < Duration::from_secs(30), "never: {what}");
        std::thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
    }
}

fn answer(call: JoinHandle<String>, cx: &mut TestAppContext) -> String {
    until(cx, "an answer", |_| call.is_finished());
    call.join().unwrap()
}

#[gpui::test]
fn a_question_goes_to_the_person_and_the_answer_back(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    let call = stage.agent.asks_the_person();
    stage.card_comes(cx);
    assert_eq!(stage.mark(cx), Mark::None, "he sees it");
    assert!(!call.is_finished());
    stage.clicks("answer-2", cx);
    assert_eq!(answer(call, cx), "The person chose: “Local”.");
    until(cx, "the card goes", |cx| !stage.has_card(cx) && !stage.is_asked(cx));
    let call = stage.agent.asks_the_person();
    stage.card_comes(cx);
    stage.clicks("answer-0", cx);
    assert!(answer(call, cx).starts_with("The person dismissed the question"));
}

/// He looks at another tab: that one says that somebody waits.
#[gpui::test]
fn a_question_in_another_tab_marks_it(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    VisualTestContext::from_window(stage.window.into(), cx).dispatch_action(NewTab);
    cx.run_until_parked();
    let call = stage.agent.asks_the_person();
    until(cx, "a question", |cx| stage.is_asked(cx));
    assert_eq!((stage.mark(cx), stage.has_card(cx)), (Mark::Waiting, false));
    let tab = stage.tab;
    stage.window.update(cx, |it, window, cx| it.go_to(tab, window, cx)).unwrap();
    cx.run_until_parked();
    stage.clicks("answer-1", cx);
    assert_eq!(answer(call, cx), "The person chose: “Staging”.");
}

#[gpui::test]
fn a_question_ends_with_its_pane_and_so_does_the_key(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    VisualTestContext::from_window(stage.window.into(), cx).dispatch_action(NewTab);
    cx.run_until_parked();
    let known = stage.editing.agents.read_with(cx, |it, _| it.known.clone());
    assert_eq!(known.panes().len(), 2);
    let call = stage.agent.asks_the_person();
    until(cx, "a question", |cx| stage.is_asked(cx));
    let tab = stage.tab;
    stage.window.update(cx, |it, window, cx| it.close_tabs(vec![tab], window, cx)).unwrap();
    cx.run_until_parked();
    cx.simulate_prompt_answer("Close Tab");
    assert_ne!(answer(call, cx), "The person chose: “Staging”.");
    let agent = stage.agent.clone();
    until(cx, "the key opens nothing any more", |_| agent.asks("ping", json!({})).0 == 401);
    assert!(!stage.is_asked(cx) && !stage.has_card(cx));
    assert_eq!(known.panes().len(), 1);
}

/// With a program in it a closed tab can come back for a while. Until then there is
/// nowhere to ask.
#[gpui::test]
fn a_tab_on_its_way_out_asks_nothing(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    let mut inside = VisualTestContext::from_window(stage.window.into(), cx);
    inside.simulate_input("echo rea''dy; sleep 60");
    inside.simulate_keystrokes("enter");
    let terminal = stage.window.update(cx, |it, _, _| it.front_terminal().unwrap().clone());
    let terminal = terminal.unwrap();
    until(cx, "it runs", |cx| terminal.read_with(cx, |it, _| it.text().contains("ready")));
    VisualTestContext::from_window(stage.window.into(), cx).dispatch_action(NewTab);
    cx.run_until_parked();
    let call = stage.agent.asks_the_person();
    until(cx, "a question", |cx| stage.is_asked(cx));
    let tab = stage.tab;
    stage.window.update(cx, |it, window, cx| it.close_tabs(vec![tab], window, cx)).unwrap();
    cx.run_until_parked();
    cx.simulate_prompt_answer("Close Tab");
    cx.run_until_parked();
    let closing = |it: &mut Workspace, _: &mut Window, _: &mut Context<Workspace>| {
        it.tabs().closing().iter().any(|it| it.tab.id == tab)
    };
    assert!(stage.window.update(cx, closing).unwrap());
    assert!(answer(call, cx).starts_with("Its tab was closed in Overterm"));
    until(cx, "the card goes", |cx| !stage.is_asked(cx));
    // Back again it can ask.
    VisualTestContext::from_window(stage.window.into(), cx).dispatch_action(ReopenTab);
    cx.run_until_parked();
    let call = stage.agent.asks_the_person();
    stage.card_comes(cx);
    stage.clicks("answer-1", cx);
    assert_eq!(answer(call, cx), "The person chose: “Staging”.");
}

#[gpui::test]
fn what_an_agent_says_it_does_stands_in_the_card_under_its_tab(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    assert_eq!(stage.says(cx), Says::default());
    let sets = |text: &str| stage.agent.calls("set_status", json!({"text": text}));
    assert_eq!(answer(sets("Running the tests"), cx), "Status set: “Running the tests”.");
    let card = stage.says(cx).card.expect("a line");
    assert!(card.starts_with("Its agent says: “Running the tests”"), "{card}");
    assert_eq!(answer(sets(""), cx), "Status cleared.");
    assert_eq!(stage.says(cx), Says::default());
}

/// A person would wonder why the agent has none.
#[gpui::test]
fn a_pane_without_the_bridge_starts_and_says_so(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    let agents = stage.editing.agents.clone();
    let another = |cx: &mut TestAppContext| {
        VisualTestContext::from_window(stage.window.into(), cx).dispatch_action(NewTab);
        cx.run_until_parked();
        let terminal = stage.window.update(cx, |it, _, _| it.front_terminal().unwrap().clone());
        let says = agents.read_with(cx, |it, _| it.says_of(&terminal.unwrap()));
        let [said] = says.bar.as_slice() else { panic!("{says:?}") };
        assert_eq!((said.word.as_ref(), said.is), ("No tools", WordIs::Quiet));
        said.says.clone()
    };
    // Its config can't be written.
    let folder = agents.read_with(cx, |it, _| it.folder.clone().unwrap());
    std::fs::remove_dir_all(folder).unwrap();
    let why = another(cx);
    assert!(why.contains("none of Overterm's tools: the pane's config"), "{why}");
    // There is no server at all.
    agents.update(cx, |it, _| it.bridge = None);
    let why = another(cx);
    assert!(why.contains("didn't start"), "{why}");
    assert_eq!(stage.says(cx).bar, [], "the first has them");
}

/// Terraform's go by what the person marked as production. Here that is nothing, and it is
/// known to be nothing.
#[gpui::test]
fn agents_have_tools_of_their_own_and_terraforms(cx: &mut TestAppContext) {
    let tools = Stage::new(cx).agent.tools();
    assert_eq!(tools[..2], ["set_status", "ask_user"]);
    assert!(tools.iter().any(|it| it.starts_with("tf_")), "{tools:?}");
    // The browser's, only where a page can be laid in the window.
    let has_browser = tools.contains(&"browser_navigate".to_owned());
    assert_eq!(has_browser, overterm_browser_column::can_lay_pages(), "{tools:?}");
}

/// He meant something by it, so any root may be production: an agent has none of the tools,
/// and reads why.
#[gpui::test]
fn terraforms_tools_are_off_while_nobody_knows_what_is_marked(cx: &mut TestAppContext) {
    // What can be read beside it opens nothing.
    let odd = r#"{
        "terraform.productionAccounts": ["12345678901"],
        "terraform.roots": { "envs/dev": { "writable": true }, "envs/lab": { "writable": false } }
    }"#;
    let (_editing, _window, folder) = Stage::pane(Some(odd), None, cx);
    let agent = Agent::of(&folder.path().join("made"));
    let tools = agent.tools();
    assert_eq!(tools[..2], ["set_status", "ask_user"]);
    assert!(!tools.iter().any(|it| it.starts_with("tf_")), "{tools:?}");
    let said = answer(agent.calls("tf_roots", json!({})), cx);
    let why = "doesn't know what the person marked as production (terraform.roots)";
    assert!(said.contains(why), "{said}");
}

/// The checkout is the pane's, and the marks are the person's.
#[gpui::test]
fn terraforms_tools_go_by_the_marks_of_the_panes_checkout(cx: &mut TestAppContext) {
    let checkout = tempfile::tempdir().unwrap();
    std::fs::create_dir(checkout.path().join(".git")).unwrap();
    for root in ["live", "dev"] {
        let folder = checkout.path().join("envs").join(root);
        std::fs::create_dir_all(&folder).unwrap();
        let text = "terraform {\n  backend \"local\" {}\n}\n";
        std::fs::write(folder.join("main.tf"), text).unwrap();
    }
    let marked = r#"{ "terraform.roots": { "envs/live": { "class": "production" } } }"#;
    let stage = Stage::with(Some(marked), Some(checkout.path()), cx);
    let said = answer(stage.agent.calls("tf_roots", json!({})), cx);
    let line = |root: &str| said.lines().find(|it| it.contains(root)).unwrap_or(&said).to_owned();
    assert!(line("envs/live").contains("PRODUCTION"), "{said}");
    assert!(!line("envs/dev").contains("PRODUCTION"), "{said}");

    // Production isn't even asked about, and of another root the person says no.
    let said = answer(stage.agent.calls("tf_plan", json!({"root": "envs/live"})), cx);
    assert!(said.contains("envs/live is production: an agent doesn't plan it"), "{said}");
    assert!(!stage.is_asked(cx));
    let call = stage.agent.calls("tf_plan", json!({"root": "envs/dev"}));
    stage.card_comes(cx);
    assert!(!call.is_finished());
    stage.clicks("answer-0", cx);
    let said = answer(call, cx);
    assert!(
        said.starts_with("The person declined tf_plan in Overterm: nothing was done."),
        "{said}"
    );
}

/// All that agents have of the app: their tools, and that it listens to their hooks.
const OFF: &str = r#"{
    "agents.coordination": false, "agents.hooks": false, "terraform.agentAccess": false,
    "browser.agentControl": false, "docker.agentAccess": false,
    "activity.agentAccess": false, "disk.agentAccess": false, "kubernetes.agentAccess": false,
    "notes.agentAccess": false, "database.agentAccess": false, "api.agentControl": false,
    "agents.gitAccess": false, "agents.openInFront": false
}"#;

/// Off is no failure: the pane has none of it, and nothing in its bar.
#[gpui::test]
fn switched_off_no_pane_is_given_a_way_in(cx: &mut TestAppContext) {
    let (editing, window, folder) = Stage::pane(Some(OFF), None, cx);
    let given = std::fs::read_to_string(folder.path().join("made")).unwrap();
    assert!(given.contains("OVERTERM_TAB_ID=") && !given.contains("OVERTERM_MCP"), "{given}");
    assert!(!given.contains("OVERTERM_HOOK_URL"), "{given}");
    let terminal = window.update(cx, |it, _, _| it.front_terminal().unwrap().clone()).unwrap();
    let says = editing.agents.read_with(cx, |it, _| it.says_of(&terminal));
    assert_eq!(says, Says::default());
}

/// An agent can write the settings as well as a person: only his Keep counts.
#[gpui::test]
fn a_switch_holds_until_the_person_has_seen_that_it_is_another(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    let host = stage.agent.address["http://".len()..].split('/').next().unwrap().to_owned();
    let listens = |_: &mut TestAppContext| TcpStream::connect(&host).is_ok();
    stage.is_set(OFF, cx);
    assert!(listens(cx), "nobody has kept it");
    stage.keeps(cx);
    until(cx, "nothing listens any more", |cx| !listens(cx));
    // Back on, the pane that runs finds it where it was, by the key it has.
    stage.is_set(r#"{ "agents.hooks": false }"#, cx);
    assert!(!listens(cx));
    stage.keeps(cx);
    until(cx, "it listens again", listens);
    assert!(stage.agent.tools().contains(&"set_status".to_owned()));
}

#[gpui::test]
fn nothing_is_left_when_the_app_has_gone(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    let folder = stage.editing.agents.read_with(cx, |it, _| it.folder.clone().unwrap());
    assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 1, "the pane's config");
    let call = stage.agent.asks_the_person();
    stage.card_comes(cx);
    stage.editing.agents.update(cx, |it, _| it.quits());
    assert!(!answer(call, cx).contains("chose"));
    assert!(!folder.exists());
}

/// Of a run that has ended; another that runs beside this one keeps its own.
#[test]
fn the_folder_of_a_run_that_ended_goes() {
    let platform = crate::isolated().platform;
    let all = platform.folders().make(Folder::Support).unwrap().join(CONFIGS);
    let own = ProcessId::current().to_string();
    let (pid, rest) = own.split_once('.').unwrap();
    // The same number, started at another time.
    let ended = all.join(format!("{pid}.1.{}", rest.rsplit('.').next().unwrap()));
    let strange = all.join("notes");
    for folder in [&ended, &strange] {
        std::fs::create_dir_all(folder).unwrap();
    }
    let folder = own_folder(&platform).unwrap();
    assert!(folder.ends_with(&own) && folder.is_dir());
    assert!(!ended.exists() && strange.exists());
    assert_eq!(own_folder(&platform).unwrap(), folder, "its own stays");
}
