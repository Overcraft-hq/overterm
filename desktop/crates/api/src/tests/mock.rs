//! A response saved as an example, then the collection's mock server
//! answering with it on 127.0.0.1: Use Mock pointing the environment's
//! server variable there for the session, Stop Using giving it back, the
//! log, Stop. Against a stand-in server: never a real service.

use gpui::TestAppContext;

use super::Stage;
use super::server::Server;

fn stage(server: &Server, cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::new(cx);
    let base = format!("http://127.0.0.1:{}", server.port);
    std::fs::write(
        stage.path("api/environments/Local.bru"),
        format!("vars {{\n  baseUrl: {base}\n}}\n"),
    )
    .unwrap();
    stage.shown();
    let root = stage.path("api");
    stage
        .cx
        .update(|_, cx| stage.hub.update(cx, |it, cx| it.pick(&root, Some("Local".into()), cx)));
    stage
}

fn status(stage: &mut Stage, path: &std::path::Path) -> Option<u16> {
    stage.cx.update(|_, cx| {
        stage.hub.read(cx).results.get(path).and_then(|it| it.response.as_ref()).map(|it| it.status)
    })
}

#[gpui::test]
fn a_saved_example_is_what_the_mock_answers(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    let request = stage.open("api/users/list.bru");
    let path = stage.path("api/users/list.bru");
    stage.press("send");
    stage.until("answered", |it| status(it, &path).is_some());
    // Save as Example: asked, then added to the editor's text.
    stage.press("save example");
    let asked = stage.confirming().expect("asked");
    assert_eq!(asked.title.as_ref(), "Save the Response as an Example?");
    assert!(asked.lines[0].contains("“200 OK”"), "{:?}", asked.lines);
    stage.press("say yes");
    let text = stage.text(&request);
    assert!(text.contains("example {") && text.contains("name: 200 OK"), "{text}");
    assert!(text.contains("url: {{baseUrl}}/users"), "the variable, never its value: {text}");
    stage.request(&request, |it, window, cx| it.save(window, cx));
    stage.cx.run_until_parked();

    // Start Mock Server: from the saved example.
    let root = stage.path("api");
    stage.update(|page, _, cx| page.start_mock(&root, None, cx));
    stage.until("listening", |it| it.cx.update(|_, cx| it.hub.read(cx).mock(&root).is_some()));
    let (port, summary, variable) = stage.cx.update(|_, cx| {
        let mock = stage.hub.read(cx).mock(&root).unwrap();
        (mock.server.port(), mock.summary(), mock.variable.clone())
    });
    assert_eq!(variable, "baseUrl");
    assert_eq!(summary, "1 of 3 requests answer, from 1 example");
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("mock strip").is_some());

    // Use Mock: Local's baseUrl points at it for the session; the file kept.
    let before = stage.file_text("api/environments/Local.bru");
    stage.cx.update(|_, cx| {
        stage.hub.update(cx, |it, cx| it.use_mock(&root, "baseUrl", Some("Local".into()), cx))
    });
    let asked_before = server.asked().len();
    stage.request(&request, |it, window, cx| it.send(window, cx));
    stage.until("mocked", |it| {
        it.cx.update(|_, cx| it.hub.read(cx).mock(&root).is_some_and(|m| m.log.len() == 1))
    });
    stage.until("answered", |it| {
        it.cx.update(|_, cx| !it.hub.read(cx).is_sending(&path)) && status(it, &path) == Some(200)
    });
    assert_eq!(server.asked().len(), asked_before, "the stand-in wasn't asked");
    let entry = stage.cx.update(|_, cx| stage.hub.read(cx).mock(&root).unwrap().log[0].clone());
    assert_eq!(
        (entry.method.as_str(), entry.target.as_str(), entry.status),
        ("GET", "/users", 200)
    );
    assert_eq!(entry.example.as_deref(), Some("200 OK"));
    assert_eq!(stage.file_text("api/environments/Local.bru"), before);
    let pointed = stage.cx.update(|_, cx| {
        let ask = request.read(cx).ask();
        stage.hub.read(cx).setup(&ask).environment.get("baseUrl").cloned()
    });
    assert_eq!(pointed, Some(format!("http://127.0.0.1:{port}")));

    // Stop: Use Mock given back, the port let go.
    stage.press("mock stop");
    assert!(stage.cx.update(|_, cx| stage.hub.read(cx).mock(&root).is_none()));
    let pointed = stage.cx.update(|_, cx| {
        let ask = request.read(cx).ask();
        stage.hub.read(cx).setup(&ask).environment.get("baseUrl").cloned()
    });
    assert_eq!(pointed, Some(format!("http://127.0.0.1:{}", server.port)));
    assert!(std::net::TcpStream::connect(("127.0.0.1", port)).is_err());
}

#[gpui::test]
fn use_mock_as_a_runtime_variable_is_given_back(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    let root = stage.path("api");
    stage.update(|page, _, cx| page.start_mock(&root, None, cx));
    stage.until("listening", |it| it.cx.update(|_, cx| it.hub.read(cx).mock(&root).is_some()));
    let request = stage.open("api/health.bru");
    let runtime = |stage: &mut Stage| {
        stage.cx.update(|_, cx| {
            let ask = request.read(cx).ask();
            stage.hub.read(cx).setup(&ask).runtime.get("baseUrl").cloned()
        })
    };
    stage.cx.update(|_, cx| stage.hub.update(cx, |it, cx| it.use_mock(&root, "baseUrl", None, cx)));
    assert!(runtime(&mut stage).is_some_and(|it| it.starts_with("http://127.0.0.1:")));
    let summary = stage.cx.update(|_, cx| stage.hub.read(cx).mock(&root).unwrap().summary());
    assert!(
        summary.ends_with(". {{baseUrl}} points here in the runtime variables this session"),
        "{summary}"
    );
    stage.press("mock use");
    assert_eq!(runtime(&mut stage), None, "Stop Using Mock");
    // A document that isn't OpenAPI: said, nothing started.
    stage.update(|page, _, cx| page.hub.update(cx, |it, cx| it.stop_mock(&root, cx)));
    let document = stage.path("notes.json");
    std::fs::write(&document, "{\"a\": 1}").unwrap();
    stage.update(|page, _, cx| page.start_mock(&root, Some(document), cx));
    stage.until("said", |it| it.update(|page, _, _| page.said.is_some()));
    let said = stage.update(|page, _, _| page.said.clone());
    assert_eq!(said.as_deref(), Some("notes.json isn't an OpenAPI document."));
}
