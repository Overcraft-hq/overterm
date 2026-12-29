//! A WebSocket request against a stand-in server on 127.0.0.1: Connect,
//! messages both ways in the transcript, the composer's edits in the file,
//! Disconnect, production asked, the socket gone with its request.

use gpui::TestAppContext;
use overterm_api::bru::BruFile;

use super::Stage;
use super::server;
use crate::socket::{Kind, State};

fn stage(port: u16, cx: &mut TestAppContext) -> Stage {
    let mut stage = Stage::new(cx);
    let url = format!("ws://127.0.0.1:{port}/chat");
    let mut file = BruFile::new_websocket_request("Chat", &url, 3);
    crate::form::set_text(&mut file, crate::form::MESSAGE, "{\"hello\":\"{{who}}\"}");
    std::fs::write(stage.path("api/chat.bru"), file.text()).unwrap();
    std::fs::write(stage.path("api/environments/Local.bru"), "vars {\n  who: Ada\n}\n").unwrap();
    stage.shown();
    let root = stage.path("api");
    stage.cx.update(|_, cx| {
        stage.hub.update(cx, |it, cx| it.pick(&root, Some("Local".into()), cx));
    });
    stage
}

fn lines(stage: &mut Stage, path: &std::path::Path) -> Vec<(Kind, String)> {
    stage.cx.update(|_, cx| {
        let hub = stage.hub.read(cx);
        let session = hub.sockets.get(path);
        session
            .map(|it| it.transcript.iter().map(|it| (it.kind, it.text.clone())).collect())
            .unwrap_or_default()
    })
}

fn state(stage: &mut Stage, path: &std::path::Path) -> Option<State> {
    stage.cx.update(|_, cx| stage.hub.read(cx).sockets.get(path).map(|it| it.state.clone()))
}

#[gpui::test]
fn connect_send_and_disconnect(cx: &mut TestAppContext) {
    let (port, heard) = server::websocket();
    let mut stage = stage(port, cx);
    let request = stage.open("api/chat.bru");
    let path = stage.path("api/chat.bru");
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("ws transcript").is_some(), "the transcript shows");
    assert!(stage.cx.debug_bounds("ws send").is_some(), "the composer's Send shows");
    stage.press("ws connect");
    stage.until("connected", |it| lines(it, &path).iter().any(|(_, text)| text == "welcome"));
    assert_eq!(state(&mut stage, &path), Some(State::Open));
    // The message shown goes, its variables filled in.
    stage.press("ws send");
    let got = heard.recv_timeout(std::time::Duration::from_secs(5)).expect("a message");
    assert_eq!(got, "{\"hello\":\"Ada\"}");
    stage.until("echoed", |it| {
        lines(it, &path)
            .iter()
            .any(|(kind, text)| *kind == Kind::Received && text.starts_with("echo:"))
    });
    let sent: Vec<String> = lines(&mut stage, &path)
        .into_iter()
        .filter(|(kind, _)| *kind == Kind::Sent)
        .map(|(_, text)| text)
        .collect();
    assert_eq!(sent, ["{\"hello\":\"Ada\"}"]);
    // A second message, added in the composer, is a block of the file.
    stage.press("ws add");
    let text = stage.text(&request);
    assert_eq!(text.matches("body:ws {").count(), 2, "{text}");
    stage.press("ws connect");
    stage.until("closed by the client", |_| heard.try_recv().is_ok_and(|it| it == "close 1000"));
    assert_eq!(state(&mut stage, &path), Some(State::Closed("Disconnected".into())));
    // Its request closed, the transcript goes.
    stage.update(|it, window, cx| it.close_request(0, window, cx));
    if stage.confirming().is_some() {
        stage.press("say yes");
    }
    assert!(stage.cx.update(|_, cx| !stage.hub.read(cx).sockets.contains_key(&path)));
}

#[gpui::test]
fn production_is_asked_before_connecting(cx: &mut TestAppContext) {
    let (port, _heard) = server::websocket();
    let mut stage = stage(port, cx);
    let page = stage.page();
    let collection = stage.cx.update(|_, cx| page.read(cx).collections[0].clone());
    stage.cx.update(|_, cx| {
        stage.hub.update(cx, |it, cx| it.mark(true, "Local", &collection, cx));
    });
    stage.open("api/chat.bru");
    let path = stage.path("api/chat.bru");
    stage.press("ws connect");
    let asked = stage.confirming().expect("asked");
    assert_eq!(asked.title.as_ref(), "Connect “Chat” to production?");
    assert_eq!(asked.typed.as_deref(), Some("Local"));
    stage.press("say no");
    assert_eq!(state(&mut stage, &path), None, "nothing opened");
}
