//! Swift's `apiWebSocketScenario`, its kept checks (docs/scenarios/176-api.md):
//! New WebSocket Request opens as a draft of Bruno's, in Overterm's folder;
//! ⌘↩ connects with the request's headers, variables filled; ⌘↩ again sends
//! the message shown, its echo indented in the transcript; the server's
//! close is said; the file stays byte for byte; it connects again, and
//! closing its tab closes the socket.

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::FakeWebSocket;
use overterm_platform::Folder;

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("The API client's WebSocket request connects, sends and closes", steps)
        .given(given)
}

struct Chat {
    path: PathBuf,
    server: FakeWebSocket,
}

const CHAT: &str = "meta {\n  name: Chat\n  type: ws\n  seq: 3\n}\n\nws {\n  url: {{wsBase}}/chat\n  body: ws\n  auth: inherit\n}\n\nheaders {\n  X-Who: {{who}}\n}\n\nbody:ws {\n  name: message 1\n  type: json\n  selected: true\n  content: '''\n    {\"hello\": \"{{who}}\"}\n  '''\n}\n\nbody:ws {\n  name: message 2\n  type: text\n  content: '''\n    close\n  '''\n}\n";

fn given(given: &mut Given) -> Result<(), String> {
    let server = FakeWebSocket::start().map_err(|error| format!("the WebSocket server: {error}"))?;
    let path = shop(given.root(), "http://127.0.0.1:9").map_err(|error| format!("the checkout: {error}"))?;
    let write = |file: &str, text: &str| {
        std::fs::write(path.join(file), text).map_err(|error| format!("{file}: {error}"))
    };
    write("api/chat.bru", CHAT)?;
    let local = format!(
        "vars {{\n  baseUrl: http://127.0.0.1:9\n  wsBase: {}\n  who: ada\n}}\n",
        server.url()
    );
    write("api/environments/Local.bru", &local)?;
    given.keep(Chat { path, server });
    Ok(())
}

/// The transcript's lines, in order.
fn transcript(view: &View) -> Vec<String> {
    let lines = view.nodes().into_iter().filter(|it| it.id.starts_with("api.ws.line."));
    lines.map(|it| it.text.clone()).collect()
}

fn state(drive: &mut dyn Drive) -> String {
    text(&drive.view(), "api.ws.state")
}

fn steps(run: &mut Run<'_>) {
    let Some(chat) = run.fake::<Chat>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &chat.path);
    let view = run.view();
    run.check("the API client reads the checkout's collection", read, || view.to_string());
    let _ = run.drive().press("api.environment.Local");

    // A draft from the collection's menu.
    let _ = run.drive().press("api.menu.api");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let _ = run.drive().press("menu.New WebSocket Request");
    let drafted = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "api.request") == "New WebSocket Request" && text(&view, "api.kind") == "ws"
    });
    let view = run.view();
    run.check("New WebSocket Request opens as a request", drafted, || view.to_string());
    let drafts = run.drive().platform().folders().path(Folder::Support).join("api-drafts");
    let draft = std::fs::read_to_string(drafts.join("New WebSocket Request.bru")).unwrap_or_default();
    run.check(
        "…a draft of Bruno's, in Overterm's folder",
        draft.contains("  type: ws\n") && draft.contains("ws {\n  url: ") && draft.contains("  body: ws\n"),
        || draft.clone(),
    );
    let before = std::fs::read(chat.path.join("api/chat.bru")).unwrap_or_default();

    // The request: ⌘↩ connects, then sends.
    let _ = run.drive().press("api.row.api/chat.bru");
    let open = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.request") == "Chat"
    });
    let view = run.view();
    run.check("the WebSocket request opens", open, || view.to_string());
    let _ = run.drive().press("api.url");
    let _ = run.drive().key("secondary-enter");
    let connected = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        state(drive).starts_with("Connected to ")
    });
    let view = run.view();
    run.check("⌘↩ connects", connected, || view.to_string());
    let who = chat.server.handshakes().last().and_then(|it| {
        it.iter().find(|(name, _)| name == "x-who").map(|(_, value)| value.clone())
    });
    run.check(
        "the handshake carries the request's headers, variables filled",
        who.as_deref() == Some("ada"),
        || format!("{:?}", chat.server.handshakes()),
    );
    let _ = run.drive().key("secondary-enter");
    let echoed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        transcript(&drive.view()).iter().any(|it| it.starts_with("↓ "))
    });
    let lines = transcript(&run.view());
    run.check("⌘↩ again sends the message shown", echoed, || format!("{lines:?}"));
    run.check(
        "the server got it filled in",
        chat.server.messages() == ["{\"hello\": \"ada\"}"],
        || format!("{:?}", chat.server.messages()),
    );
    let view = run.view();
    let lines = transcript(&view);
    run.check(
        "its echo is in the transcript, indented",
        lines.iter().any(|it| it == "↓ {\n  \"hello\": \"ada\"\n}"),
        || format!("{lines:?}"),
    );

    // The server closes when it is told to.
    let _ = run.drive().press("api.ws.message");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let _ = run.drive().press("menu.message 2");
    let picked = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.ws.message") == "message 2"
    });
    let view = run.view();
    run.check("another message is picked from the composer's menu", picked, || view.to_string());
    let _ = run.drive().press("api.ws.send");
    let closed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        state(drive) == "Closed · 4000 bye"
    });
    let view = run.view();
    run.check("the server's close is said", closed, || view.to_string());

    // Picking another message is an edit of the buffer, not of the file:
    // nothing is written until ⌘S.
    let now = std::fs::read(chat.path.join("api/chat.bru")).unwrap_or_default();
    run.check(
        "the file is Bruno's, as it was: connecting and sending write nothing",
        now == before,
        || String::from_utf8_lossy(&now).into_owned(),
    );

    // Again, then its tab closes, the socket with it.
    let _ = run.drive().press("api.ws.connect");
    let again = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        state(drive).starts_with("Connected to ")
    });
    let view = run.view();
    run.check("it connects again", again, || view.to_string());
    let tab = view.nodes().into_iter().find(|it| it.id.starts_with("api.open.") && it.text == "Chat").map(|it| it.id.clone());
    run.check("its tab", tab.is_some(), || view.to_string());
    let Some(tab) = tab else { return };
    let closes = chat.server.closes().len();
    let _ = run.drive().press(&format!("{tab}.close"));
    // Unsaved (another message picked), it asks first.
    if run.eventually(Duration::from_secs(2), |drive: &mut dyn Drive| drive.view().find("confirmation").is_some()) {
        let _ = run.drive().press("confirmation.yes");
    }
    let gone = run.eventually(Duration::from_secs(10), |_| chat.server.closes().len() > closes);
    let view = run.view();
    run.check(
        "closing its tab closes the socket",
        gone && !view.nodes().iter().any(|it| it.id.starts_with("api.open.") && it.text == "Chat"),
        || format!("{:?} {view}", chat.server.closes()),
    );
}
