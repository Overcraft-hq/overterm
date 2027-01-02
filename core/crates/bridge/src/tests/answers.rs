//! The same answers as Swift's (`Tests/Answers/bridge`).

use std::cell::RefCell;

use http::request::Parts;
use overterm_answers::{load, text};

use super::*;
use crate::approvals::{declined, unanswered};
use crate::feature::{Registry, Whom};
use crate::panes::Panes;
use crate::route::{Route, route};
use crate::stop::Stop;
use crate::{Trial, aliases, asker, config, gate, protocol};

/// Every tool that the Swift app has can be a feature's here, with what it says
/// of itself. Its feature's own test holds the feature's to these lines.
#[test]
fn every_tool_can_be_registered_as_it_is() {
    let features = RefCell::new(Vec::new());
    load("bridge", "tools").check(|input| {
        let name: &'static str = text(input, "tool").to_owned().leak();
        let swift = answer_of("tools", input);
        let description: &'static str = swift["description"].as_str().unwrap().to_owned().leak();
        let schema = swift["inputSchema"].clone();
        let hint = |name: &str| swift["annotations"][name].as_bool().unwrap();
        let hints = (hint("readOnlyHint"), hint("destructiveHint"), hint("openWorldHint"));
        let plan = |_: &crate::Call| Ok(Plan::only_reads(|_| Ok(Answer::text(""))));
        let run = |_: &crate::Call| Ok(Answer::text(""));
        let tool = match hints {
            (true, false, false) => Tool::reads(name, description, schema, run),
            (true, false, true) => Tool::reads_outside(name, description, schema, run),
            (false, false, false) => Tool::changes(name, description, schema, plan),
            (false, true, false) => Tool::destroys(name, description, schema, plan),
            (false, true, true) => Tool::acts_outside(name, description, schema, plan),
            other => panic!("{name}: {other:?}"),
        };
        let described = tool.described();
        let feature = Feature::new("Each", || true, "")
            .guarded_by("terraform.roots", || true)
            .guarded_by("kubernetes.contexts", || true);
        features.borrow_mut().push(feature.tool(tool));
        described
    });
    let features = features.into_inner();
    let count = features.len();
    let registry = Registry::new(features).unwrap();
    let whom = Whom { pane: "one", in_container: false };
    assert_eq!(registry.list(whom).len(), count);
}

/// What Swift said to `input`.
fn answer_of(name: &str, input: &Value) -> Value {
    let answers = load("bridge", name);
    answers.cases().iter().find(|case| case.input == *input).unwrap().answer.clone()
}

/// What the server says of itself, for every switch: whose tools it has, in the
/// order they are given, and the names of arguments that mean the same.
#[test]
fn the_server_names_what_it_carries() {
    let groups: [(&str, &str, &str); 14] = [
        ("Browser", "browser.agentControl", ""),
        ("iOS Simulator", "browser.simulatorAgentAccess", ""),
        ("API client", "api.agentControl", ""),
        ("Notes", "notes.agentAccess", ""),
        ("Database", "database.agentAccess", ""),
        ("Docker", "docker.agentAccess", ""),
        ("Kubernetes", "kubernetes.agentAccess", ""),
        ("Activity", "activity.agentAccess", "Activity's tools are the port_ and proc_ ones."),
        ("Terraform", "terraform.agentAccess", ""),
        ("Disk", "disk.agentAccess", "Disk's are the disk_ ones."),
        ("Git and GitHub", "agents.gitAccess", ""),
        ("Status and questions", "agents.coordination", ""),
        ("Opening files and reviews for you", "agents.openInFront", ""),
        ("Proposing a task", "agents.startTasks", ""),
    ];
    for case in load("bridge", "offered").cases() {
        let on: Vec<_> = case.input["on"].as_array().unwrap().iter().collect();
        let features = groups.map(|(title, switch, also)| {
            let is_on = on.iter().any(|on| *on == switch);
            Feature::new(title, move || is_on, "").introduced(also)
        });
        let registry = Registry::new(features.into()).unwrap();
        let said = registry.instructions(Whom { pane: "one", in_container: false });
        let swift = case.answer["instructions"].as_str().unwrap();
        if swift.is_empty() {
            assert_eq!(said, "", "{on:?}");
            continue;
        }
        let introduction = said.strip_suffix(aliases::SAID).unwrap();
        assert!(swift.starts_with(introduction), "{on:?}\n{introduction}\n{swift}");
        assert!(swift.ends_with(aliases::SAID), "{on:?}: {swift}");
        assert_eq!(case.answer["serves"], registry.is_any_on(), "{on:?}");
    }
}

#[test]
fn an_argument_goes_by_any_of_its_names() {
    load("bridge", "aliases").check(|input| {
        let takes =
            |name: &str| input["properties"].as_array().unwrap().iter().any(|it| it == name);
        aliases::read(input["arguments"].as_object().unwrap().clone(), takes).into()
    });
}

fn head(path: &str, authorization: &str) -> Option<Parts> {
    let mut request = http::Request::builder().uri(path).header("Host", "127.0.0.1:4711");
    if !authorization.is_empty() {
        request = request.header("Authorization", authorization);
    }
    Some(request.body(()).ok()?.into_parts().0)
}

#[test]
fn a_request_reaches_the_same_pane() {
    let panes = Panes::default();
    let own = panes.enter("pane-a", Vec::new(), false).unwrap();
    let other = panes.enter("pane-b", Vec::new(), false).unwrap();
    let reached = |input: &Value| {
        let authorization = text(input, "authorization");
        let authorization = authorization.replace("own", own.told()).replace("other", other.told());
        // No request at all is what the server refuses before.
        let Some(head) = head(text(input, "path"), &authorization) else {
            return json!({"refused": 400});
        };
        match route(&head, 4711, &panes) {
            Ok(Route::Tools(pane)) => json!({"tools": pane}),
            Ok(Route::Hook(pane)) => json!({"hook": pane}),
            Err(status) => json!({"refused": status.as_u16()}),
        }
    };
    let answers = load("bridge", "route");
    answers.check(reached);
    answers.survives("path", 64, |path| drop(reached(&json!({"path": path, "authorization": ""}))));
}

#[test]
fn a_pane_has_the_same_addresses() {
    load("bridge", "addresses").check(|input| {
        let host = format!("127.0.0.1:{}", input["port"]);
        let pane = || text(input, "pane");
        match text(input, "ask") {
            "tools" => config::address(&host, pane()).into(),
            "hook" => config::hook_address(&host, pane()).into(),
            "file" => config::config(&config::address(&host, pane())),
            _ => json!([config::CONFIG, config::KEY, config::ADDRESS, config::HOOKS]),
        }
    });
}

/// The server as Swift's test has it: a tool that says what it is told, and
/// Docker's switched off.
fn echo() -> Trial {
    let say =
        Tool::reads("echo_say", "Says it.", schema(&["text", "contains"], &["text"]), |call| {
            match call.needs_text("text")? {
                "refuse" => Err(ToolError::refused("The user declined.")),
                text => {
                    Ok(Answer::text(text.to_owned() + call.text("contains").unwrap_or_default()))
                }
            }
        });
    let logs = Tool::reads("docker_logs", "", schema(&[], &[]), |_| Ok(Answer::text("")));
    let off = "Docker isn't available to agents — Settings ▸ Docker.";
    let features = vec![
        Feature::new("Echo", || true, "Echo is off.").tool(say),
        Feature::new("Docker", || false, off).tool(logs),
    ];
    Trial::new(features, |_| Reply::No).unwrap()
}

fn told(trial: &Trial, body: &str) -> Value {
    match protocol::read(body.as_bytes()) {
        Ok(message) => {
            trial.core().answer("trial", None, message, &Stop::default()).body.unwrap_or_default()
        }
        Err(refused) => refused,
    }
}

#[test]
fn a_message_is_answered_the_same() {
    let trial = echo();
    let answers = load("bridge", "protocol");
    answers.check(|input| told(&trial, text(input, "message")));
    answers.survives("message", 64, |message| drop(told(&trial, message)));
}

#[test]
fn the_server_introduces_itself_the_same() {
    let trial = Trial::new(Vec::new(), |_| Reply::No).unwrap();
    load("bridge", "initialize").check(|input| {
        let params = json!({"protocolVersion": input["protocolVersion"]});
        let asks = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": params});
        let mut result = told(&trial, &asks.to_string())["result"].take();
        result["serverInfo"].as_object_mut().unwrap().remove("version");
        result
    });
    let event = load("bridge", "event");
    event.check(|input| protocol::event(&input["message"]).into());
    assert_eq!(event.cases()[0].input["message"], protocol::list_changed());
}

#[test]
fn a_question_says_the_same() {
    load("bridge", "asker").check(|input| {
        let given = |name: &str| input[name].as_str().map(str::to_owned);
        let who =
            given("tab").map(|tab| Who { tab, checkout: given("checkout"), agent: given("agent") });
        asker::line(who.as_ref(), input["command"] == true).into()
    });
    load("bridge", "acting-question").check(|input| {
        let act = Act {
            doing: text(input, "doing").to_owned(),
            what: text(input, "what").to_owned(),
            place: input["place"].as_str().map(str::to_owned),
        };
        let question = gate::question(text(input, "tool"), &act);
        json!({
            "title": question.title, "detail": question.detail, "button": question.button,
            "cancel": question.cancel, "choices": question.choices,
        })
    });
    load("bridge", "no-yes").check(|input| match text(input, "ended") {
        "unanswered" => unanswered(Bridge::WAITS).into(),
        "closed" => crate::approvals::CLOSED.into(),
        _ => declined(text(input, "tool")).into(),
    });
}
