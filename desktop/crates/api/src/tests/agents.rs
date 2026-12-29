//! The API tools an agent calls, through the bridge's own way (`Trial`),
//! against a stand-in server on 127.0.0.1: the collection described, a GET
//! sent at once and recorded where the person sees it, a POST asked, a
//! production environment refused, a one-off with a secret taken out of
//! what the agent reads, a run asked, a comparison.

use std::sync::{Arc, Mutex};

use gpui::TestAppContext;
use overterm_bridge::{Reply, Request, Trial};
use serde_json::{Value, json};

use super::Stage;
use super::server::Server;
use crate::agents::{AgentWishes, ForAgents, agent_feature};

/// The tools, the person answering as `yes` says.
fn tools(stage: &mut Stage, yes: Arc<Mutex<bool>>, asked: Arc<Mutex<Vec<String>>>) -> Arc<Trial> {
    let top = stage.path("");
    let hub = stage.hub.clone();
    let for_agents = stage.cx.update(|_, cx| ForAgents::new(&hub, cx));
    let feature = agent_feature(
        for_agents,
        || AgentWishes { is_on: true, production: false },
        Arc::new(move |_| Some(top.clone())),
    );
    let answers = move |request: &Request| {
        asked.lock().unwrap().push(request.question.title.clone());
        if *yes.lock().unwrap() { Reply::Yes(String::new()) } else { Reply::No }
    };
    Arc::new(Trial::new(vec![feature], answers).unwrap())
}

/// A call on a thread of its own, the page's thread turning meanwhile.
fn call(
    stage: &mut Stage,
    trial: &Arc<Trial>,
    tool: &str,
    arguments: Value,
) -> Result<String, String> {
    let (trial, tool) = (trial.clone(), tool.to_owned());
    let done = Arc::new(Mutex::new(None));
    let told = done.clone();
    std::thread::spawn(move || {
        let said = trial.call(&tool, arguments);
        *told.lock().unwrap() = Some(said);
    });
    stage.until("answered", |_| done.lock().unwrap().is_some());
    done.lock().unwrap().take().unwrap()
}

#[gpui::test]
fn an_agent_lists_sends_and_is_asked(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = Stage::new(cx);
    let base = format!("http://127.0.0.1:{}", server.port);
    std::fs::write(
        stage.path("api/environments/Local.bru"),
        format!("vars {{\n  baseUrl: {base}\n}}\nvars:secret [\n  token\n]\n"),
    )
    .unwrap();
    std::fs::write(
        stage.path("api/environments/Staging.bru"),
        format!("vars {{\n  baseUrl: {base}\n}}\n"),
    )
    .unwrap();
    stage.shown();
    let root = stage.path("api");
    stage.cx.update(|_, cx| {
        stage.hub.update(cx, |it, cx| {
            it.pick(&root, Some("Local".into()), cx);
            it.secrets.set(Some("s3cr3t-value"), &root, "Local", "token");
        })
    });
    let collection = stage.update(|page, _, _| page.collections[0].clone());
    stage
        .cx
        .update(|_, cx| stage.hub.update(cx, |it, cx| it.mark(true, "Staging", &collection, cx)));
    let (yes, asked) = (Arc::new(Mutex::new(false)), Arc::new(Mutex::new(Vec::new())));
    let trial = tools(&mut stage, yes.clone(), asked.clone());

    let listed = call(&mut stage, &trial, "api_collections", json!({})).unwrap();
    assert!(listed.contains("Collection “Shop”"), "{listed}");
    assert!(listed.contains("Staging (production) — the user picked Local"), "{listed}");
    assert!(listed.contains("GET List users — users/list.bru"), "{listed}");

    // A GET goes at once, recorded where the person sees it.
    let sent = call(&mut stage, &trial, "api_send", json!({"request": "users/list.bru"})).unwrap();
    assert!(sent.contains("200") && sent.contains("/users"), "{sent}");
    assert!(asked.lock().unwrap().is_empty(), "a read isn't asked");
    let path = stage.path("api/users/list.bru");
    assert!(stage.cx.update(|_, cx| stage.hub.read(cx).results.contains_key(&path)));

    // A POST is asked: no, then yes.
    let refused = call(&mut stage, &trial, "api_send", json!({"request": "Create user"}));
    assert_eq!(refused, Err("The user declined: nothing was sent.".into()));
    assert_eq!(asked.lock().unwrap()[0], "An agent wants to send POST “Create user”");
    *yes.lock().unwrap() = true;
    let posted = call(&mut stage, &trial, "api_send", json!({"request": "Create user"})).unwrap();
    assert!(posted.starts_with("POST "), "{posted}");

    // Production is closed; an environment the collection hasn't is said.
    let closed = call(
        &mut stage,
        &trial,
        "api_send",
        json!({"request": "health", "environment": "Staging"}),
    );
    assert!(closed.unwrap_err().starts_with("“Staging” is a production environment"));
    let typo =
        call(&mut stage, &trial, "api_send", json!({"request": "health", "environment": "Stagin"}));
    assert_eq!(typo, Err("“Shop” has no environment “Stagin”. It has: Local, Staging.".into()));
    let outside = call(&mut stage, &trial, "api_send", json!({"request": "../.git/HEAD"}));
    assert!(outside.unwrap_err().starts_with("No request"));

    // A one-off: the secret it filled in never comes back.
    let echoed =
        call(&mut stage, &trial, "api_request", json!({"url": "{{baseUrl}}/echo/{{token}}"}))
            .unwrap();
    assert!(!echoed.contains("s3cr3t-value"), "{echoed}");
    assert!(echoed.contains("‹secret›"), "{echoed}");

    // A run is always asked; then each request's line.
    let ran = call(&mut stage, &trial, "api_run", json!({"folder": "users"})).unwrap();
    assert!(
        asked
            .lock()
            .unwrap()
            .iter()
            .any(|it| it.starts_with("An agent wants to run “Users” (2 requests)"))
    );
    assert!(ran.contains("List users"), "{ran}");

    // Compared with the previous response, then kept as the baseline.
    let compared = call(
        &mut stage,
        &trial,
        "api_compare",
        json!({"request": "users/list.bru", "keep_as_baseline": true}),
    )
    .unwrap();
    assert!(compared.contains("compared with the previous response"), "{compared}");
    assert!(compared.contains("The same status, headers and body."), "{compared}");
    assert!(stage.cx.update(|_, cx| stage.hub.read(cx).baselines.contains_key(&path)));
    let again =
        call(&mut stage, &trial, "api_compare", json!({"request": "users/list.bru"})).unwrap();
    assert!(again.contains("compared with the baseline kept at"), "{again}");
}
