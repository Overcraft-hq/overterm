//! Swift's `apiGRPCScenario`, its kept checks (docs/scenarios/176-api.md):
//! New gRPC Request opens as a draft of Bruno's; the server's methods read
//! by its reflection; a unary call answered by ⌘↩, its reply as JSON and its
//! metadata's variable filled; a refused call's status; a server stream's
//! every reply; a client stream that waits for Finish Sending; a bidi stream
//! answered while it stays open, cancelled by ⌘↩ and opened again; its tab
//! closed, the stream closed; the files byte for byte.

use std::path::PathBuf;
use std::time::Duration;

use overterm_fakes::api::FakeGrpc;
use overterm_platform::Folder;

use super::{opened, shop, text};
use crate::{Drive, Given, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("The API client's gRPC request calls each kind of method", steps).given(given)
}

struct Shop {
    path: PathBuf,
    server: FakeGrpc,
}

/// A gRPC request of the collection's, as Bruno writes one.
fn request(name: &str, seq: u32, method: &str, kind: &str, messages: &[&str]) -> String {
    let mut text = format!(
        "meta {{\n  name: {name}\n  type: grpc\n  seq: {seq}\n}}\n\ngrpc {{\n  url: {{{{grpcHost}}}}\n  method: /test.Echoer/{method}\n  body: grpc\n  auth: none\n  methodType: {kind}\n}}\n\nmetadata {{\n  x-who: {{{{who}}}}\n}}\n"
    );
    for (at, said) in messages.iter().enumerate() {
        text.push_str(&format!(
            "\nbody:grpc {{\n  name: message {}\n  content: '''\n    {{\"text\": \"{said}\"}}\n  '''\n}}\n",
            at + 1
        ));
    }
    text
}

const FILES: [&str; 5] = ["say", "missing", "many", "upload", "chat"];

fn given(given: &mut Given) -> Result<(), String> {
    let server = FakeGrpc::start().map_err(|error| format!("the gRPC server: {error}"))?;
    let path = shop(given.root(), "http://127.0.0.1:9").map_err(|error| format!("the checkout: {error}"))?;
    let files = [
        request("Say", 3, "Say", "unary", &["hello"]),
        request("Missing", 4, "Say", "unary", &["missing"]),
        request("Many", 5, "Many", "server-streaming", &["tick"]),
        request("Upload", 6, "Upload", "client-streaming", &["a", "b"]),
        request("Chat", 7, "Chat", "bidi-streaming", &["hello", "again"]),
    ];
    for (name, text) in FILES.iter().zip(files) {
        let file = format!("api/{name}.bru");
        std::fs::write(path.join(&file), text).map_err(|error| format!("{file}: {error}"))?;
    }
    let local = format!("vars {{\n  baseUrl: http://127.0.0.1:9\n  grpcHost: {}\n  who: ada\n}}\n", server.url());
    std::fs::write(path.join("api/environments/Local.bru"), local)
        .map_err(|error| format!("Local.bru: {error}"))?;
    given.keep(Shop { path, server });
    Ok(())
}

/// The ids' texts of a kind, in order.
fn texts(view: &View, prefix: &str) -> Vec<String> {
    view.nodes().into_iter().filter(|it| it.id.starts_with(prefix)).map(|it| it.text.clone()).collect()
}

/// Opens the request `name` from the tree.
fn open(run: &mut Run<'_>, file: &str, name: &str) -> bool {
    let _ = run.drive().press(&format!("api.row.api/{file}.bru"));
    let name = name.to_owned();
    run.eventually(Duration::from_secs(5), move |drive: &mut dyn Drive| {
        text(&drive.view(), "api.request") == name
    })
}

/// ⌘↩, in the request's address.
fn command_return(run: &mut Run<'_>) {
    let _ = run.drive().press("api.url");
    let _ = run.drive().key("secondary-enter");
}

fn stream(drive: &mut dyn Drive) -> (String, String) {
    let view = drive.view();
    (text(&view, "api.grpc.stream"), text(&view, "api.grpc.counts"))
}

fn steps(run: &mut Run<'_>) {
    let Some(shop) = run.fake::<Shop>() else {
        return run.check("its checkout is there", false, String::new);
    };
    let read = opened(run, &shop.path);
    let view = run.view();
    run.check("the API client reads the checkout's collection", read, || view.to_string());
    let _ = run.drive().press("api.environment.Local");
    let before: Vec<Vec<u8>> =
        FILES.iter().map(|it| std::fs::read(shop.path.join(format!("api/{it}.bru"))).unwrap_or_default()).collect();

    // A draft from the collection's menu.
    let _ = run.drive().press("api.menu.api");
    let _ = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| drive.view().find("menu").is_some());
    let _ = run.drive().press("menu.New gRPC Request");
    let drafted = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "api.request") == "New gRPC Request" && text(&view, "api.kind") == "grpc"
    });
    let view = run.view();
    run.check("New gRPC Request opens as a request", drafted, || view.to_string());
    let drafts = run.drive().platform().folders().path(Folder::Support).join("api-drafts");
    let draft = std::fs::read_to_string(drafts.join("New gRPC Request.bru")).unwrap_or_default();
    run.check(
        "…a draft of Bruno's, in Overterm's folder",
        draft.contains("grpc {\n  url: ") && draft.contains("  methodType: unary\n") && draft.contains("body:grpc {"),
        || draft.clone(),
    );

    // Unary, by ⌘↩: its methods first, by reflection.
    let opened = open(run, "say", "Say");
    let view = run.view();
    run.check("the gRPC request opens", opened, || view.to_string());
    // The menu says "Reading the methods…" while they are read: opened
    // again, it lists them.
    let listed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let _ = drive.key("escape");
        let _ = drive.press("api.grpc.method");
        drive.settle(Duration::from_millis(200));
        let view = drive.view();
        ["Say  ·  unary", "Many  ·  server-streaming", "Upload  ·  client-streaming", "Chat  ·  bidi-streaming"]
            .iter()
            .all(|it| view.find(&format!("menu.test.Echoer/{it}")).is_some())
    });
    let view = run.view();
    run.check("its methods are read by the server's reflection", listed, || view.to_string());
    let _ = run.drive().key("escape");
    command_return(run);
    let answered = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.grpc.status") == "OK"
    });
    let view = run.view();
    run.check("a unary call is answered", answered, || view.to_string());
    let replies = texts(&view, "api.grpc.reply.");
    run.check(
        "its reply read as JSON",
        replies == ["{\n  \"text\" : \"said hello from ada\"\n}"],
        || format!("{replies:?}"),
    );
    run.check(
        "…its metadata's variable filled in",
        shop.server.calls().iter().any(|it| it.path == "/test.Echoer/Say" && it.who.as_deref() == Some("ada")),
        || format!("{:?}", shop.server.calls()),
    );

    // Refused: its status, as gRPC names it.
    open(run, "missing", "Missing");
    let _ = run.drive().press("api.send");
    let refused = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        text(&drive.view(), "api.grpc.status") == "NOT_FOUND no such text"
    });
    let view = run.view();
    run.check("a refused call shows its status", refused, || view.to_string());

    // A server stream: every reply as it came.
    open(run, "many", "Many");
    let _ = run.drive().press("api.send");
    let streamed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        stream(drive) == ("OK".into(), "1 sent · 3 received".into())
    });
    let view = run.view();
    run.check("a server stream's every message, as it came", streamed, || view.to_string());
    let lines: Vec<String> = texts(&view, "api.grpc.line.").into_iter().filter(|it| it.starts_with("↓ ")).collect();
    run.check(
        "…in order",
        lines.len() == 3 && ["tick 1", "tick 2", "tick 3"].iter().zip(&lines).all(|(said, line)| line.contains(said)),
        || format!("{lines:?}"),
    );

    // A client stream: each message the person's, then Finish Sending.
    open(run, "upload", "Upload");
    let _ = run.drive().press("api.send");
    let waiting = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("api.grpc.finish").is_some() && stream(drive).1 == "0 sent · 0 received"
    });
    let view = run.view();
    run.check("a client stream opens and waits for its messages", waiting, || view.to_string());
    let _ = run.drive().press("api.grpc.send.0");
    let _ = run.drive().press("api.grpc.send.1");
    let sent = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| stream(drive).1 == "2 sent · 0 received");
    run.drive().settle(Duration::from_millis(300));
    let (_, counts) = stream(run.drive());
    run.check("…nothing answered before Finish Sending", sent && counts == "2 sent · 0 received", || counts.clone());
    let _ = run.drive().press("api.grpc.finish");
    let summed = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        text(&view, "api.grpc.stream") == "OK" && texts(&view, "api.grpc.line.").iter().any(|it| it.contains("2 came: a,b"))
    });
    let view = run.view();
    run.check("…then the server's one answer", summed, || view.to_string());

    // Both ways: answered while it stays open.
    open(run, "chat", "Chat");
    let _ = run.drive().press("api.send");
    let open_now = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| drive.view().find("api.grpc.finish").is_some());
    let view = run.view();
    run.check("a bidi stream opens", open_now, || view.to_string());
    let _ = run.drive().press("api.grpc.send.0");
    let first = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        let view = drive.view();
        view.find("api.grpc.finish").is_some() && texts(&view, "api.grpc.line.").iter().any(|it| it.contains("re: hello"))
    });
    let view = run.view();
    run.check("…its first message answered while it stays open", first, || view.to_string());
    let _ = run.drive().press("api.grpc.send.1");
    let next = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| stream(drive).1 == "2 sent · 2 received");
    let view = run.view();
    run.check("…and the next", next, || view.to_string());
    command_return(run);
    let cancelled = run.eventually(Duration::from_secs(5), |drive: &mut dyn Drive| stream(drive).0 == "Cancelled");
    let view = run.view();
    run.check("⌘↩ on an open stream cancels it", cancelled, || view.to_string());
    command_return(run);
    let again = run.eventually(Duration::from_secs(10), |drive: &mut dyn Drive| {
        drive.view().find("api.grpc.finish").is_some() && stream(drive).1 == "0 sent · 0 received"
    });
    let view = run.view();
    run.check("calling again opens a new one", again, || view.to_string());
    let chats = |shop: &Shop| shop.server.calls().iter().filter(|it| it.path == "/test.Echoer/Chat").count();
    let ended = chats(shop);
    let tab = view.nodes().into_iter().find(|it| it.id.starts_with("api.open.") && it.text == "Chat").map(|it| it.id.clone());
    if let Some(tab) = tab {
        let _ = run.drive().press(&format!("{tab}.close"));
    }
    let closed = run.eventually(Duration::from_secs(10), |_| chats(shop) > ended);
    let view = run.view();
    run.check(
        "its tab closed, the stream is closed",
        closed && !view.nodes().iter().any(|it| it.id.starts_with("api.open.") && it.text == "Chat"),
        || format!("{:?} {view}", shop.server.calls()),
    );
    let now: Vec<Vec<u8>> =
        FILES.iter().map(|it| std::fs::read(shop.path.join(format!("api/{it}.bru"))).unwrap_or_default()).collect();
    run.check("the files are Bruno's, byte for byte: calling writes nothing", now == before, String::new);
}
