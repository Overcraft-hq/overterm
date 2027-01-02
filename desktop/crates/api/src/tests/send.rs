//! Send, the response and the session's history, against a stand-in server on
//! 127.0.0.1: never a real service, the person's keychain or their files.

use gpui::TestAppContext;
use overterm_api::secrets::EnvironmentSecrets;
use overterm_platform::secrets::SecretStore;

use super::Stage;
use super::server::Server;
use crate::response::{ResponseTab, Showing};

/// The test's collection, its environments pointing at the server.
fn stage(server: &Server, cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::new(cx);
    let base = format!("http://127.0.0.1:{}", server.port);
    std::fs::write(
        stage.path("api/environments/Local.bru"),
        format!("vars {{\n  baseUrl: {base}\n}}\n"),
    )
    .unwrap();
    std::fs::write(
        stage.path("api/environments/Staging.bru"),
        format!("vars {{\n  baseUrl: {base}\n}}\nvars:secret [\n  token\n]\n"),
    )
    .unwrap();
    stage.shown();
    stage
}

fn pick(stage: &mut Stage, name: &str) {
    let root = stage.path("api");
    let name = name.to_owned();
    stage.cx.update(|_, cx| stage.hub.update(cx, |it, cx| it.pick(&root, Some(name), cx)));
}

fn status(stage: &mut Stage, request: &gpui::Entity<crate::request::RequestView>) -> Option<u16> {
    stage.cx.update(|_, cx| {
        let path = request.read(cx).path.clone();
        stage
            .hub
            .read(cx)
            .results
            .get(&path)
            .and_then(|it| it.response.as_ref())
            .map(|it| it.status)
    })
}

#[gpui::test]
fn send_goes_to_the_environments_server(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Local");
    let request = stage.open("api/users/list.bru");
    assert!(
        stage.cx.update(|_, cx| request.read(cx).undefined.is_empty()),
        "Local defines baseUrl"
    );
    // An assertion, as typed in the text: it is the editor's text that is sent.
    let text =
        stage.text(&request).replace("docs {", "assert {\n  res.status: eq 200\n}\n\ndocs {");
    let editor = stage.cx.update(|_, cx| request.read(cx).editor.clone());
    stage.cx.update(|window, cx| editor.update(cx, |it, cx| it.set_text(text, window, cx)));
    stage.cx.run_until_parked();
    stage.press("send");
    stage.until("answered", |it| status(it, &request).is_some());
    assert_eq!(status(&mut stage, &request), Some(200));
    let asked = server.asked();
    assert_eq!(asked[0].line, "GET /users HTTP/1.1");
    assert_eq!(asked[0].header("x-team"), Some("shop"), "the folder's header goes too");
    let (tests, shown) = stage.cx.update(|_, cx| {
        let it = request.read(cx);
        let path = it.path.clone();
        let result = stage.hub.read(cx).results.get(&path).cloned().unwrap();
        let shown = it.response.as_ref().map(|it| it.read(cx).text().to_string());
        (result.tests, shown)
    });
    assert_eq!(tests.len(), 1);
    assert!(tests[0].passed, "{tests:?}");
    assert_eq!(shown.as_deref(), Some("{\n  \"path\": \"/users\",\n  \"ok\": true\n}"));
    assert!(!stage.file_text("api/users/list.bru").contains("assert"), "sent before it was saved");
    stage.cx.update(|_, cx| request.update(cx, |it, _| it.response_tab = ResponseTab::Headers));
    stage.cx.run_until_parked();
}

#[gpui::test]
fn each_response_is_kept_newest_first_and_compared(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Local");
    let request = stage.open("api/health.bru");
    stage.secondary("enter");
    stage.until("answered", |it| status(it, &request) == Some(200));
    stage.request(&request, |it, window, cx| {
        it.edit(|file| crate::form::set_url(file, "{{baseUrl}}/missing"), window, cx)
    });
    stage.request(&request, |it, window, cx| it.send(window, cx));
    stage.until("answered again", |it| status(it, &request) == Some(404));
    let sent = stage.cx.update(|_, cx| request.read(cx).sent(cx));
    assert_eq!(sent.len(), 2);
    assert_eq!((sent[0].status, sent[1].status), (Some(404), Some(200)), "newest first");
    stage.request(&request, |it, window, cx| it.show(Showing::Difference(1), window, cx));
    let difference = stage.cx.update(|_, cx| {
        request.read(cx).response.as_ref().map(|it| it.read(cx).text().to_string()).unwrap()
    });
    assert!(difference.contains("-HTTP 200 OK") || difference.contains("-200"), "{difference}");
    assert!(difference.contains("+  \"error\": \"nothing here\""), "{difference}");
    stage.request(&request, |it, window, cx| it.show(Showing::Earlier(1), window, cx));
    let earlier = stage.cx.update(|_, cx| {
        request.read(cx).response.as_ref().map(|it| it.read(cx).text().to_string()).unwrap()
    });
    assert!(earlier.contains("\"path\": \"/health\""), "{earlier}");
}

#[gpui::test]
fn a_secret_is_filled_in_from_the_store(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Staging");
    let shared: std::sync::Arc<dyn SecretStore> = stage.secrets.clone();
    let secrets = EnvironmentSecrets::open(shared, overterm_platform::App::OVERTERM.id);
    secrets.set(Some("made-up-token"), &stage.path("api"), "Staging", "token");
    let request = stage.open("api/health.bru");
    stage.request(&request, |it, window, cx| {
        it.edit(
            |file| {
                file.set_pairs(
                    "headers",
                    vec![overterm_api::bru::Pair::new("Authorization", "Bearer {{token}}")],
                    false,
                )
            },
            window,
            cx,
        )
    });
    stage.request(&request, |it, window, cx| it.send(window, cx));
    stage.until("answered", |it| status(it, &request).is_some());
    assert_eq!(server.asked()[0].header("authorization"), Some("Bearer made-up-token"));
    let text = std::fs::read_to_string(stage.path("api/environments/Staging.bru")).unwrap();
    assert!(!text.contains("made-up-token"), "never in the file");
}

#[gpui::test]
fn a_variable_nothing_defines_is_named(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    let request = stage.open("api/health.bru");
    let undefined = stage.cx.update(|_, cx| request.read(cx).undefined.clone());
    assert_eq!(undefined, ["baseUrl"], "no environment picked");
    pick(&mut stage, "Local");
    stage.cx.run_until_parked();
    let undefined = stage.cx.update(|_, cx| request.read(cx).undefined.clone());
    assert!(undefined.is_empty(), "{undefined:?}");
    // With nothing to send to, the error is the answer.
    pick(&mut stage, "Gone");
    stage.request(&request, |it, window, cx| it.send(window, cx));
    stage.until("refused", |it| {
        it.cx.update(|_, cx| {
            let path = request.read(cx).path.clone();
            it.hub.read(cx).results.get(&path).is_some_and(|it| it.error.is_some())
        })
    });
    assert!(server.asked().is_empty(), "nothing reached the server");
}

#[gpui::test]
fn copy_as_curl_and_prettify_say_why_not(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Local");
    let request = stage.open("api/users/create.bru");
    let curl = stage.cx.update(|_, cx| request.read(cx).curl(cx)).unwrap();
    let base = format!("http://127.0.0.1:{}/users", server.port);
    assert!(curl.contains(&base) && curl.contains("-X POST"), "{curl}");
    stage.request(&request, |it, window, cx| {
        it.edit(|file| file.set_text("body:json", Some("{\"a\": [1,2]}")), window, cx);
        it.prettify(window, cx);
    });
    assert!(
        stage.text(&request).contains("body:json {\n  {\n    \"a\": [\n"),
        "{}",
        stage.text(&request)
    );
    stage.request(&request, |it, window, cx| {
        it.edit(|file| file.set_text("body:json", Some("{oops")), window, cx);
        it.prettify(window, cx);
    });
    let said = stage.cx.update(|_, cx| request.read(cx).said.clone());
    assert_eq!(said.as_deref(), Some("The body isn't JSON as it is: nothing changed."));
    assert!(stage.text(&request).contains("{oops"), "left as it was");
    assert!(server.asked().is_empty(), "nothing sent");
}

#[gpui::test]
fn an_environment_opens_as_its_table_and_keeps_secrets_out_of_its_file(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Local");
    let environment = stage.open("api/environments/Local.bru");
    let (name, tab) =
        stage.cx.update(|_, cx| (environment.read(cx).name(), environment.read(cx).tab));
    assert_eq!((name.as_str(), tab), ("Environment “Local”", crate::form::Tab::Vars));
    // A new variable is in the buffer's text.
    stage.request(&environment, |it, window, cx| it.add_row(0, window, cx));
    stage.types("token");
    let value = stage.cx.update(|_, cx| match &environment.read(cx).shown[0] {
        crate::request::Shown::Rows { rows, .. } => rows[1].value.clone(),
        _ => panic!("rows"),
    });
    stage
        .cx
        .update(|window, cx| window.focus(&gpui::Focusable::focus_handle(value.read(cx), cx), cx));
    stage.cx.run_until_parked();
    stage.types("made-up-s3cret");
    assert!(stage.text(&environment).contains("  token: made-up-s3cret\n"));
    // Marked secret: the file names it, holds its value no more; the store does.
    stage.request(&environment, |it, window, cx| it.make_secret("token", window, cx));
    let text = stage.text(&environment);
    assert!(text.contains("vars:secret [\n  token\n]"), "{text}");
    assert!(!text.contains("made-up-s3cret"), "{text}");
    let shared: std::sync::Arc<dyn SecretStore> = stage.secrets.clone();
    let secrets = EnvironmentSecrets::open(shared, overterm_platform::App::OVERTERM.id);
    let kept = secrets.value(&stage.path("api"), "Local", "token");
    assert_eq!(kept.as_deref(), Some("made-up-s3cret"));
    // ⌘S writes it so, and a send fills it in from the store.
    stage.request(&environment, |it, window, cx| it.save(window, cx));
    stage.until("saved", |it| it.file_text("api/environments/Local.bru").contains("vars:secret"));
    assert!(!stage.file_text("api/environments/Local.bru").contains("made-up-s3cret"));
    let request = stage.open("api/health.bru");
    stage.request(&request, |it, window, cx| {
        let header = vec![overterm_api::bru::Pair::new("X-Token", "{{token}}")];
        it.edit(|file| file.set_pairs("headers", header, false), window, cx);
        it.send(window, cx);
    });
    stage.until("answered", |it| status(it, &request).is_some());
    assert_eq!(server.asked()[0].header("x-token"), Some("made-up-s3cret"));
    // Not Secret brings the value back into the file.
    stage.request(&environment, |it, window, cx| it.make_plain("token", window, cx));
    let text = stage.text(&environment);
    assert!(text.contains("  token: made-up-s3cret\n") && !text.contains("vars:secret"), "{text}");
}

#[gpui::test]
fn a_write_to_production_is_asked_with_its_name_typed(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Local");
    let collection = stage.update(|it, _, _| it.collections[0].clone());
    let before = stage.file_text("api/environments/Local.bru");
    assert_eq!(
        stage.cx.update(|_, cx| stage.hub.read(cx).production(&collection)),
        None,
        "nothing marked"
    );
    stage.cx.update(|_, cx| stage.hub.update(cx, |it, cx| it.mark(true, "Local", &collection, cx)));
    assert_eq!(
        stage.file_text("api/environments/Local.bru"),
        before,
        "the collection's files byte for byte"
    );
    assert!(stage.file_text("api/bruno.json").contains("\"Shop\""));
    let request = stage.open("api/users/create.bru");
    let words = stage.cx.update(|_, cx| crate::marks::chip_words(&stage.hub, &collection, cx));
    assert_eq!(words, "Local · Production", "the address bar says so");
    stage.press("send");
    let asked = stage.confirming().expect("asked first");
    assert_eq!(asked.title.as_ref(), "Send POST “Create user” to production?");
    assert_eq!(asked.typed.as_deref(), Some("Local"));
    assert!(server.asked().is_empty(), "nothing sent meanwhile");
    stage.press("say no");
    assert!(server.asked().is_empty(), "Cancel sends nothing");
    stage.press("send");
    stage.types("Local");
    stage.keys("enter");
    stage.until("answered", |it| status(it, &request).is_some());
    assert_eq!(server.asked()[0].line, "POST /users HTTP/1.1");
    // A read goes without a question.
    let health = stage.open("api/health.bru");
    stage.request(&health, |it, window, cx| it.send(window, cx));
    assert!(stage.confirming().is_none());
    stage.until("answered", |it| status(it, &health).is_some());
    // A run of a folder is asked too.
    let node = crate::tree::Node::Folder(stage.path("api/users"));
    stage.update(|it, window, cx| it.ask_run(&node, window, cx));
    let asked = stage.confirming().expect("a run asked");
    assert_eq!(asked.title.as_ref(), "Run “Users” on production?");
    assert!(
        asked.lines[0].contains("2 requests, 1 of which may change something"),
        "{:?}",
        asked.lines
    );
    stage.press("say no");
    // The mark taken off: asked no more.
    stage
        .cx
        .update(|_, cx| stage.hub.update(cx, |it, cx| it.mark(false, "Local", &collection, cx)));
    assert_eq!(stage.cx.update(|_, cx| stage.hub.read(cx).production(&collection)), None);
}

/// The marks can't be read: nobody knows that it isn't production, so it is asked.
#[gpui::test]
fn a_write_is_asked_while_the_marks_cant_be_read(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Local");
    let collection = stage.update(|it, _, _| it.collections[0].clone());
    stage.cx.update(|_, cx| stage.hub.read(cx).start_with_marks("{ \"production\": [\"Sh"));
    let request = stage.open("api/users/create.bru");
    let words = stage.cx.update(|_, cx| crate::marks::chip_words(&stage.hub, &collection, cx));
    assert_eq!(words, "Local · Marks Not Read");
    stage.press("send");
    let asked = stage.confirming().expect("asked first");
    let scope = asked.scope.as_ref().unwrap();
    assert!(scope.starts_with("PRODUCTION?") && scope.contains("can’t be read"), "{scope}");
    assert_eq!(asked.typed.as_deref(), Some("Local"));
    stage.press("say no");
    assert!(server.asked().is_empty());
    let said = stage
        .cx
        .update(|_, cx| stage.hub.update(cx, |it, cx| it.mark(false, "Local", &collection, cx)));
    assert!(said.unwrap().contains("api-environments.unreadable-"));
    stage.press("send");
    stage.until("answered", |it| status(it, &request).is_some());
}

#[gpui::test]
fn an_event_streams_events_show_as_they_come(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Local");
    let request = stage.open("api/users/list.bru");
    let text = stage.text(&request).replace("{{baseUrl}}/users", "{{baseUrl}}/stream");
    let editor = stage.cx.update(|_, cx| request.read(cx).editor.clone());
    stage.cx.update(|window, cx| editor.update(cx, |it, cx| it.set_text(text, window, cx)));
    stage.cx.run_until_parked();
    stage.press("send");
    let live = |stage: &mut Stage| {
        stage.cx.update(|_, cx| {
            let path = request.read(cx).path.clone();
            let hub = stage.hub.read(cx);
            hub.live_events(&path).map(|it| it.iter().map(|it| it.data.clone()).collect::<Vec<_>>())
        })
    };
    // The first event shows while the server holds the second back.
    stage.until("the first event", |it| live(it).is_some());
    assert_eq!(live(&mut stage), Some(vec!["one".to_owned()]));
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("stream live").is_some(), "the streaming line shows");
    assert!(stage.cx.debug_bounds("stream stop").is_some(), "Stop shows");
    assert!(stage.cx.debug_bounds("events").is_some(), "the events list shows");
    server.release.store(true, std::sync::atomic::Ordering::SeqCst);
    stage.until("answered", |it| status(it, &request).is_some());
    assert_eq!(live(&mut stage), None, "the stream ended");
    let response = stage.cx.update(|_, cx| {
        let path = request.read(cx).path.clone();
        stage.hub.read(cx).results.get(&path).and_then(|it| it.response.clone()).unwrap()
    });
    let events = response.events.expect("events");
    assert_eq!(events.iter().map(|it| it.data.as_str()).collect::<Vec<_>>(), ["one", "two"]);
    assert_eq!(events[0].name.as_deref(), Some("hello"));
    stage.press("stream summary");
    assert_eq!(stage.cx.update(|_, cx| request.read(cx).response_tab), ResponseTab::Events);
    assert!(stage.cx.debug_bounds("events").is_some(), "the Events tab lists them");
}

#[gpui::test]
fn stop_ends_a_stream_with_what_came(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Local");
    let request = stage.open("api/users/list.bru");
    let text = stage.text(&request).replace("{{baseUrl}}/users", "{{baseUrl}}/stream");
    let editor = stage.cx.update(|_, cx| request.read(cx).editor.clone());
    stage.cx.update(|window, cx| editor.update(cx, |it, cx| it.set_text(text, window, cx)));
    stage.cx.run_until_parked();
    stage.press("send");
    stage.until("the first event", |it| {
        it.cx.update(|_, cx| {
            let path = request.read(cx).path.clone();
            it.hub.read(cx).live_events(&path).is_some()
        })
    });
    stage.press("stream stop");
    stage.until("ended", |it| status(it, &request).is_some());
    let response = stage.cx.update(|_, cx| {
        let path = request.read(cx).path.clone();
        stage.hub.read(cx).results.get(&path).and_then(|it| it.response.clone()).unwrap()
    });
    assert_eq!(response.events.map(|it| it.len()), Some(1));
    assert_eq!(response.stream_end.as_deref(), Some("Stopped"));
    server.release.store(true, std::sync::atomic::Ordering::SeqCst);
}

#[test]
fn a_streams_line_says_its_count_first_event_and_end() {
    use crate::response::stream_summary;
    assert_eq!(stream_summary(0, None, None), "0 events");
    assert_eq!(stream_summary(1, Some(12.0), None), "1 event · first after 12 ms");
    assert_eq!(
        stream_summary(3, Some(1500.0), Some("Stopped")),
        "3 events · first after 1.50 s · Stopped"
    );
}

#[gpui::test]
fn save_body_as_writes_the_bytes_as_they_came(cx: &mut TestAppContext) {
    let server = Server::start();
    let mut stage = stage(&server, cx);
    pick(&mut stage, "Local");
    let request = stage.open("api/users/list.bru");
    stage.press("send");
    stage.until("answered", |it| status(it, &request) == Some(200));
    let (kind, name) = stage
        .cx
        .update(|_, cx| (request.read(cx).body_kind(cx), request.read(cx).body_file_name(cx)));
    assert_eq!(kind, Some(overterm_api::response::BodyKind::Text));
    assert_eq!(name.as_deref(), Some("response.json"), "the server's JSON gets a .json name");
    assert!(stage.cx.debug_bounds("save body").is_some(), "Save Body As… shows");
    let target = stage.path("echo-body.json");
    stage.cx.update(|_, cx| request.read(cx).save_body_to(&target, cx)).unwrap();
    let shown = stage.cx.update(|_, cx| {
        request.read(cx).response.as_ref().map(|it| it.read(cx).text().to_string()).unwrap()
    });
    let written = std::fs::read_to_string(&target).unwrap();
    assert_eq!(written, "{\"path\":\"/users\",\"ok\":true}", "the bytes as they came");
    assert_ne!(written, shown, "not the indented text the pane shows");
}
